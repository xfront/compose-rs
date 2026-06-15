//! 对齐 `androidx.compose.runtime.produceState` 的同步近似实现。
//!
//! Kotlin 的 producer 是 coroutine，可以用 `awaitDispose` 注册挂起后的清理；
//! 本运行时没有协程与挂起点，因此 producer 在 effect 注册时同步执行一次，
//! keys 变化或 effect 离开组合时通过 `TaskId` 标记为已取消。producer 内部可用
//! `ProduceStateScope::isCancelled` 检查取消，并通过 `setValue` 更新状态。

use crate::effects::{isTaskCancelled, launchedEffect};
use crate::runtime::derived::State;
use crate::runtime::{currentComposer, MutableState, TaskId};
use crate::state::mutableStateOf;

/// `produceState` producer 的可见作用域。
pub struct ProduceStateScope<T> {
    state: MutableState<T>,
    task: TaskId,
}

impl<T> Clone for ProduceStateScope<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for ProduceStateScope<T> {}

impl<T: Clone + 'static> ProduceStateScope<T> {
    pub fn value(&self) -> T {
        self.state.get()
    }

    /// 更新状态；任务已取消时忽略写入。
    pub fn setValue(&self, value: T) {
        if !self.isCancelled() {
            self.state.set(value);
        }
    }

    pub fn isCancelled(&self) -> bool {
        isTaskCancelled(self.task)
    }
}

impl<T: Clone + 'static> State<T> for ProduceStateScope<T> {
    fn value(&self) -> T {
        ProduceStateScope::value(self)
    }
}

/// 创建由 producer 驱动的状态；keys 变化时重新创建状态并重新执行 producer。
///
/// 需要在组合上下文中调用。producer 同步执行一次，不提供 suspend/await 语义。
#[allow(non_snake_case)]
pub fn produceState<T, F>(initialValue: T, keys: &[u64], producer: F) -> MutableState<T>
where
    T: Clone + 'static,
    F: FnOnce(ProduceStateScope<T>) + 'static,
{
    let state = currentComposer().rememberWithKeys(keys, || mutableStateOf(initialValue));
    launchedEffect(keys, move |task| {
        producer(ProduceStateScope { state, task });
    });
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::ComposeContext;
    use crate::state::mutableStateOf;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn produce_state_runs_producer_and_restarts_on_key_change() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let key = mutableStateOf(1_u64);
        let mut latest = None;

        context.recompose(window, |_| {
            let current = key.get();
            latest = Some(produceState(0_i32, &[current], move |scope| {
                scope.setValue(current as i32 * 10);
            }));
        });
        assert_eq!(latest.expect("state").get(), 10);

        key.set(2);
        context.recompose(window, |_| {
            let current = key.get();
            latest = Some(produceState(0_i32, &[current], move |scope| {
                scope.setValue(current as i32 * 10);
            }));
        });
        assert_eq!(latest.expect("state").get(), 20);
    }

    #[test]
    fn cancelled_producer_scope_ignores_later_writes() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let key = mutableStateOf(7_u64);
        let captured: Rc<RefCell<Option<ProduceStateScope<String>>>> = Rc::new(RefCell::new(None));
        let writer = Rc::clone(&captured);

        context.recompose(window, |_| {
            let current = key.get();
            produceState(String::from("init"), &[current], move |producer| {
                producer.setValue(String::from("ready"));
                *writer.borrow_mut() = Some(producer);
            });
        });
        let scope = *captured.borrow().as_ref().expect("scope");
        assert!(!scope.isCancelled());

        key.set(8);
        context.recompose(window, |_| {
            let current = key.get();
            let _ = produceState(String::from("init"), &[current], |_| {});
        });

        assert!(scope.isCancelled());
        scope.setValue(String::from("late"));
        assert_eq!(scope.value(), "ready");
    }
}
