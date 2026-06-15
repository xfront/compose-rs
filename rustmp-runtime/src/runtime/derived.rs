//! 对齐 `androidx.compose.runtime.DerivedState.kt` / `SnapshotState.kt` 的派生状态 API。
//!
//! 派生状态按「依赖状态版本」缓存：首次计算时记录读到的状态 id，后续若所有依赖
//! 版本未变则直接返回缓存值；计算过程中仍走正常 `MutableState::get`，因此组合
//! 依赖登记与定向重组保持不变。

use std::cell::RefCell;
use std::rc::Rc;

use crate::runtime::{extension, remember, state_version, MutableState};
use crate::state::{mutableStateOf, write_state_unregistered};

fn read_recorder() -> Rc<RefCell<Option<Vec<u32>>>> {
    extension::<Option<Vec<u32>>>()
}

/// 由 `state::read_state` 调用，记录本次派生计算读到的状态 id。
pub(crate) fn record_read(raw: u32) {
    if let Some(reads) = read_recorder().borrow_mut().as_mut() {
        reads.push(raw);
    }
}

/// 对齐 Kotlin 的 `State<out T>`。
pub trait State<T: Clone> {
    fn value(&self) -> T;
}

impl<T: Clone + 'static> State<T> for MutableState<T> {
    fn value(&self) -> T {
        self.get()
    }
}

/// 对齐 `SnapshotMutationPolicy`：决定新旧值是否视为等价。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotMutationPolicy {
    /// 按 `PartialEq` 比较（Kotlin 的 `structuralEqualityPolicy`）。
    StructuralEquality,
    /// 按引用地址比较（Kotlin 的 `referentialEqualityPolicy`）。
    ReferentialEquality,
    /// 永不视为相等（Kotlin 的 `neverEqualPolicy`）。
    NeverEqual,
}

impl SnapshotMutationPolicy {
    pub fn equivalent<T: PartialEq + ?Sized>(self, old: &T, new: &T) -> bool {
        match self {
            Self::StructuralEquality => old == new,
            Self::ReferentialEquality => std::ptr::eq(old, new),
            Self::NeverEqual => false,
        }
    }
}

/// 对齐 `DerivedSnapshotState`：按依赖版本缓存计算结果。
pub struct DerivedState<T: Clone + 'static> {
    calculation: Rc<dyn Fn() -> T>,
    cache: RefCell<Option<(Vec<(u32, u64)>, T)>>,
}

impl<T: Clone + 'static> State<T> for DerivedState<T> {
    fn value(&self) -> T {
        DerivedState::value(self)
    }
}

impl<T: Clone + 'static> DerivedState<T> {
    /// 获取当前派生值；依赖未变时返回缓存。
    pub fn value(&self) -> T {
        // 先用上次记录的依赖版本判定缓存；命中时不运行 calculation，避免副作用重复执行。
        if let Some((dependencies, cached_value)) = self.cache.borrow().as_ref() {
            if dependencies
                .iter()
                .all(|(raw, version)| state_version(*raw) == *version)
            {
                return cached_value.clone();
            }
        }

        let recorder = read_recorder();
        let (computed, reads) = {
            *recorder.borrow_mut() = Some(Vec::new());
            let value = (self.calculation)();
            let reads = recorder.borrow_mut().take().unwrap_or_default();
            (value, reads)
        };
        let versions: Vec<(u32, u64)> = reads
            .iter()
            .map(|raw| (*raw, state_version(*raw)))
            .collect();
        *self.cache.borrow_mut() = Some((versions, computed.clone()));
        computed
    }
}

/// 对齐 `derivedStateOf(calculation)`。
#[allow(non_snake_case)]
pub fn derivedStateOf<T: Clone + 'static>(
    calculation: impl Fn() -> T + 'static,
) -> DerivedState<T> {
    DerivedState {
        calculation: Rc::new(calculation),
        cache: RefCell::new(None),
    }
}

/// 对齐 `rememberUpdatedState`：组合期每次重组都更新到最新值，但不标脏读者。
pub struct UpdatedState<T: Clone + 'static> {
    state: MutableState<T>,
}

impl<T: Clone + 'static> UpdatedState<T> {
    pub fn value(&self) -> T {
        self.state.get()
    }
}

impl<T: Clone + 'static> State<T> for UpdatedState<T> {
    fn value(&self) -> T {
        self.state.get()
    }
}

#[allow(non_snake_case)]
pub fn rememberUpdatedState<T: Clone + 'static>(new_value: T) -> UpdatedState<T> {
    let state = remember(|| mutableStateOf(new_value.clone()));
    write_state_unregistered(state.raw, new_value);
    UpdatedState { state }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::ComposeContext;
    use std::cell::Cell;

    #[test]
    fn derived_state_recomputes_only_when_dependency_changes() {
        let _context = ComposeContext::new();
        let source = mutableStateOf(2_i32);
        let calls = Rc::new(Cell::new(0));
        let probe = Rc::clone(&calls);
        let derived = derivedStateOf(move || {
            probe.set(probe.get() + 1);
            source.get() * 10
        });

        assert_eq!(derived.value(), 20);
        assert_eq!(derived.value(), 20);
        assert_eq!(calls.get(), 1);

        source.set(3);
        assert_eq!(derived.value(), 30);
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn mutation_policies() {
        assert!(SnapshotMutationPolicy::StructuralEquality.equivalent(&1, &1));
        assert!(!SnapshotMutationPolicy::StructuralEquality.equivalent(&1, &2));
        assert!(!SnapshotMutationPolicy::NeverEqual.equivalent(&1, &1));
        let value = String::from("same");
        assert!(SnapshotMutationPolicy::ReferentialEquality.equivalent(&value, &value));
    }

    #[test]
    fn remember_updated_state_tracks_latest_value() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let external = mutableStateOf(1_i32);
        let mut latest = None;
        context.recompose(window, |_| {
            let value = external.get();
            latest = Some(rememberUpdatedState(value));
        });
        let state = latest.expect("state created");
        assert_eq!(state.value(), 1);

        external.set(2);
        context.recompose(window, |_| {
            let value = external.get();
            let _ = rememberUpdatedState(value);
        });
        assert_eq!(state.value(), 2);
    }
}
