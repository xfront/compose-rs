//! 对齐 `androidx.compose.foundation.MutatorMutex`。
//!
//! Kotlin 用协程 Job 取消实现抢占；本层没有协程，改为「代次 token + 优先级比较」：
//! 新 mutation 优先级 >= 当前时，旧 guard 的 `isActive()` 立即变为 false（等价于收到取消），
//! 新 mutation 获得执行权；否则新调用直接返回 `MutationInterrupted`，与 Kotlin 的
//! `CancellationException` 分支一致。

use std::cell::Cell;
use std::fmt;
use std::rc::Rc;

/// 对齐 `MutatePriority.kt:34-54`：数值越大优先级越高。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MutatePriority {
    /// 程序化动画/变更，可被任何输入打断。
    Default,
    /// 直接用户输入。
    UserInput,
    /// 用户输入也不能打断。
    PreventUserInput,
}

impl Default for MutatePriority {
    fn default() -> Self {
        Self::Default
    }
}

/// 对齐 Kotlin 的 `MutationInterruptedException` / `CancellationException`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MutationInterrupted;

impl fmt::Display for MutationInterrupted {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("mutation interrupted")
    }
}

impl std::error::Error for MutationInterrupted {}

/// 当前 mutation 的句柄；被更高或相等优先级的新 mutation 抢占后 `isActive()` 为 false。
pub struct MutatorGuard {
    id: u64,
    priority: MutatePriority,
    active: Rc<Cell<Option<(u64, MutatePriority)>>>,
}

impl MutatorGuard {
    pub fn priority(&self) -> MutatePriority {
        self.priority
    }

    pub fn isActive(&self) -> bool {
        self.active.get().map(|(id, _)| id) == Some(self.id)
    }
}

impl Drop for MutatorGuard {
    fn drop(&mut self) {
        if self.isActive() {
            self.active.set(None);
        }
    }
}

/// UI 状态的时间互斥锁：同时只有一个 writer 有效。
#[derive(Clone, Debug)]
pub struct MutatorMutex {
    active: Rc<Cell<Option<(u64, MutatePriority)>>>,
    next_id: Rc<Cell<u64>>,
}

impl Default for MutatorMutex {
    fn default() -> Self {
        Self::new()
    }
}

impl MutatorMutex {
    pub fn new() -> Self {
        Self {
            active: Rc::new(Cell::new(None)),
            next_id: Rc::new(Cell::new(1)),
        }
    }

    fn claim(&self, priority: MutatePriority) -> Result<MutatorGuard, MutationInterrupted> {
        match self.active.get() {
            Some((_, current)) if priority < current => return Err(MutationInterrupted),
            _ => {}
        }
        let id = self.next_id.get();
        self.next_id.set(id.wrapping_add(1));
        self.active.set(Some((id, priority)));
        Ok(MutatorGuard {
            id,
            priority,
            active: Rc::clone(&self.active),
        })
    }

    /// 对齐 `tryMutate`：没有其它活动 writer 时才执行，返回 false 表示未执行。
    pub fn tryMutate<R>(&self, block: impl FnOnce(&MutatorGuard) -> R) -> Option<R> {
        if self.active.get().is_some() {
            return None;
        }
        let guard = self.claim(MutatePriority::Default).expect("no active writer");
        Some(block(&guard))
    }

    /// 对齐 `mutate`：优先级不足时返回 `MutationInterrupted`，否则抢占旧 writer。
    pub fn mutate<R>(
        &self,
        priority: MutatePriority,
        block: impl FnOnce(&MutatorGuard) -> Result<R, MutationInterrupted>,
    ) -> Result<R, MutationInterrupted> {
        let guard = self.claim(priority)?;
        let result = block(&guard);
        if guard.isActive() {
            self.active.set(None);
        }
        result
    }

    /// 对齐 `mutateWith`：以可变 receiver 的形式执行同一抢占逻辑。
    pub fn mutateWith<T, R>(
        &self,
        receiver: &mut T,
        priority: MutatePriority,
        block: impl FnOnce(&mut T, &MutatorGuard) -> Result<R, MutationInterrupted>,
    ) -> Result<R, MutationInterrupted> {
        self.mutate(priority, |guard| block(receiver, guard))
    }

    pub fn isMutating(&self) -> bool {
        self.active.get().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_ordering_matches_kotlin_enum() {
        assert!(MutatePriority::Default < MutatePriority::UserInput);
        assert!(MutatePriority::UserInput < MutatePriority::PreventUserInput);
    }

    #[test]
    fn try_mutate_runs_only_when_idle() {
        let mutex = MutatorMutex::new();
        let outer = mutex.tryMutate(|guard| {
            assert!(guard.isActive());
            assert_eq!(mutex.tryMutate(|_| 42), None);
            7
        });
        assert_eq!(outer, Some(7));
        assert_eq!(mutex.tryMutate(|_| 9), Some(9));
    }

    #[test]
    fn lower_priority_is_rejected_and_higher_preempts() {
        let mutex = MutatorMutex::new();
        let result = mutex.mutate(MutatePriority::PreventUserInput, |outer| {
            assert!(outer.isActive());
            assert_eq!(
                mutex.mutate(MutatePriority::Default, |_| Ok(1)),
                Err(MutationInterrupted)
            );
            assert_eq!(
                mutex.mutate(MutatePriority::UserInput, |_| Ok(2)),
                Err(MutationInterrupted)
            );
            let equal = mutex.mutate(MutatePriority::PreventUserInput, |inner| {
                assert!(!outer.isActive(), "outer guard should be interrupted");
                assert!(inner.isActive());
                Ok(100)
            });
            assert_eq!(equal, Ok(100));
            Ok(200)
        });
        assert_eq!(result, Ok(200));
    }

    #[test]
    fn mutate_with_passes_receiver() {
        let mutex = MutatorMutex::new();
        let mut total = 10_i32;
        let result = mutex.mutateWith(&mut total, MutatePriority::PreventUserInput, |value, _| {
            *value += 5;
            Ok(*value)
        });
        assert_eq!(result, Ok(15));
        assert_eq!(total, 15);
    }
}
