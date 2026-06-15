//! 对齐 `androidx.compose.runtime.snapshots` 的单线程事务语义。
//!
//! 保留 Kotlin 的核心不变量：快照看到一致的历史视图、未 apply 的写入彼此隔离、
//! apply 原子可见、读写观察者可驱动失效。并发冲突合并（三记录 mergeRecords、
//! 128 位 SnapshotIdSet）在本层不需要，留待有真实多线程需求时再补。

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::marker::PhantomData;
use std::rc::Rc;

/// 对齐 Kotlin `SnapshotId`（JVM/Native/WasmJS 上是 Long）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SnapshotId(pub u64);

impl SnapshotId {
    pub const INVALID: Self = Self(u64::MAX);
}

type Observer = Rc<dyn Fn(u64)>;
type ApplyObserver = Rc<dyn Fn()>;

#[derive(Clone)]
struct AnyValue(Rc<dyn Any>);

impl AnyValue {
    fn new<T: Clone + 'static>(value: T) -> Self {
        Self(Rc::new(value))
    }

    fn get<T: Clone + 'static>(&self) -> T {
        self.0
            .downcast_ref::<T>()
            .expect("snapshot state id out of range or wrong type")
            .clone()
    }
}

#[derive(Clone)]
struct SnapshotData {
    parent: Option<SnapshotId>,
    read_only: bool,
    overlay: HashMap<u64, AnyValue>,
    modified: HashSet<u64>,
    applied: bool,
    read_observer: Option<Observer>,
    write_observer: Option<Observer>,
}

impl SnapshotData {
    fn global() -> Self {
        Self {
            parent: None,
            read_only: true,
            overlay: HashMap::new(),
            modified: HashSet::new(),
            applied: true,
            read_observer: None,
            write_observer: None,
        }
    }
}

struct StateRecords {
    records: Vec<(SnapshotId, AnyValue)>,
}

struct SnapshotRuntime {
    next_id: u64,
    next_state: u64,
    current: Vec<SnapshotId>,
    snapshots: HashMap<SnapshotId, SnapshotData>,
    states: HashMap<u64, StateRecords>,
    apply_observers: HashMap<u64, ApplyObserver>,
    next_observer: u64,
}

impl Default for SnapshotRuntime {
    fn default() -> Self {
        let mut snapshots = HashMap::new();
        snapshots.insert(SnapshotId(0), SnapshotData::global());
        Self {
            next_id: 1,
            next_state: 0,
            current: Vec::new(),
            snapshots,
            states: HashMap::new(),
            apply_observers: HashMap::new(),
            next_observer: 1,
        }
    }
}

fn with_snapshots<R>(f: impl FnOnce(&mut SnapshotRuntime) -> R) -> R {
    let runtime = crate::runtime::extension::<SnapshotRuntime>();
    f(&mut runtime.borrow_mut())
}

fn current_id(runtime: &SnapshotRuntime) -> SnapshotId {
    runtime.current.last().copied().unwrap_or(SnapshotId(0))
}

/// 只读快照句柄（对齐 `Snapshot`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Snapshot(pub SnapshotId);

/// 可写快照句柄（对齐 `MutableSnapshot`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MutableSnapshot(pub SnapshotId);

/// 由 `Snapshot::enter` 返回的 RAII 守卫，退出时恢复上一个当前快照。
pub struct SnapshotGuard {
    depth: usize,
}

impl Drop for SnapshotGuard {
    fn drop(&mut self) {
        with_snapshots(|runtime| runtime.current.truncate(self.depth));
    }
}

/// 注册 apply 观察者后返回的句柄；`dispose` 可注销。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObserverHandle(pub u64);

impl ObserverHandle {
    pub fn dispose(self) {
        with_snapshots(|runtime| {
            runtime.apply_observers.remove(&self.0);
        });
    }
}

/// 快照可观察状态句柄，对齐 `SnapshotMutableState`。
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct SnapshotState<T> {
    raw: u64,
    marker: PhantomData<T>,
}

impl<T> Clone for SnapshotState<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for SnapshotState<T> {}

/// 创建快照状态（对齐 `mutableStateOf`，但走快照事务而非组合 runtime）。
pub fn mutableSnapshotStateOf<T: Clone + 'static>(value: T) -> SnapshotState<T> {
    with_snapshots(|runtime| {
        let raw = runtime.next_state;
        runtime.next_state = runtime.next_state.wrapping_add(1);
        runtime.states.insert(
            raw,
            StateRecords {
                records: vec![(SnapshotId(0), AnyValue::new(value))],
            },
        );
        SnapshotState {
            raw,
            marker: PhantomData,
        }
    })
}

impl<T: Clone + 'static> SnapshotState<T> {
    pub fn raw(self) -> u64 {
        self.raw
    }

    pub fn get(self) -> T {
        let (value, observer) = with_snapshots(|runtime| {
            let id = current_id(runtime);
            let observer = runtime
                .snapshots
                .get(&id)
                .and_then(|snapshot| snapshot.read_observer.clone());
            (read_visible(runtime, id, self.raw), observer)
        });
        if let Some(observer) = observer {
            observer(self.raw);
        }
        value.get::<T>()
    }

    pub fn set(self, value: T) {
        let observer = with_snapshots(|runtime| {
            let id = current_id(runtime);
            let boxed = AnyValue::new(value);
            if id == SnapshotId(0) {
                write_global(runtime, self.raw, boxed);
                None
            } else {
                let observer = runtime
                    .snapshots
                    .get(&id)
                    .and_then(|snapshot| snapshot.write_observer.clone());
                if let Some(snapshot) = runtime.snapshots.get_mut(&id) {
                    snapshot.modified.insert(self.raw);
                    snapshot.overlay.insert(self.raw, boxed);
                }
                observer
            }
        });
        if let Some(observer) = observer {
            observer(self.raw);
        }
    }

    pub fn update(self, change: impl FnOnce(&mut T)) {
        let mut value = self.get();
        change(&mut value);
        self.set(value);
    }
}

/// 在给定快照下读取可见记录：先看 overlay 链，再按 id 在全局记录链中取最大未失效值。
fn read_visible(runtime: &SnapshotRuntime, id: SnapshotId, state: u64) -> AnyValue {
    let mut cursor = Some(id);
    while let Some(snapshot_id) = cursor {
        let snapshot = &runtime.snapshots[&snapshot_id];
        if let Some(value) = snapshot.overlay.get(&state) {
            return value.clone();
        }
        cursor = snapshot.parent;
    }
    let records = &runtime.states[&state].records;
    // 全局视图看到最新记录；嵌套快照只看 id 不晚于自身的记录，从而保持历史一致性。
    records
        .iter()
        .filter(|(record_id, _)| id == SnapshotId(0) || *record_id <= id)
        .max_by_key(|(record_id, _)| *record_id)
        .map(|(_, value)| value.clone())
        .expect("snapshot state has no visible record")
}

fn write_global(runtime: &mut SnapshotRuntime, state: u64, value: AnyValue) {
    let new_id = SnapshotId(runtime.next_id);
    runtime.next_id = runtime.next_id.wrapping_add(1);
    runtime
        .states
        .get_mut(&state)
        .expect("snapshot state")
        .records
        .push((new_id, value));
}

impl Snapshot {
    pub fn id(self) -> SnapshotId {
        self.0
    }

    pub fn isReadOnly(self) -> bool {
        with_snapshots(|runtime| {
            runtime
                .snapshots
                .get(&self.0)
                .map(|snapshot| snapshot.read_only)
                .unwrap_or(true)
        })
    }

    /// 进入快照作用域，返回恢复守卫（对齐 `Snapshot.enter`）。
    pub fn enter(self) -> SnapshotGuard {
        with_snapshots(|runtime| {
            let depth = runtime.current.len();
            runtime.current.push(self.0);
            SnapshotGuard { depth }
        })
    }
}

impl MutableSnapshot {
    pub fn id(self) -> SnapshotId {
        self.0
    }

    /// 进入可写快照作用域（等价于 `Snapshot(self.0).enter()`）。
    pub fn enter(self) -> SnapshotGuard {
        Snapshot(self.0).enter()
    }

    pub fn hasPendingChanges(self) -> bool {
        with_snapshots(|runtime| {
            runtime
                .snapshots
                .get(&self.0)
                .map(|snapshot| !snapshot.modified.is_empty())
                .unwrap_or(false)
        })
    }

    /// 把 overlay 中的写入原子提交到全局记录链，并通知 apply 观察者。
    pub fn apply(self) -> bool {
        let (overlay, modified, observers) = with_snapshots(|runtime| {
            let Some(snapshot) = runtime.snapshots.get(&self.0) else {
                return (None, HashSet::new(), Vec::new());
            };
            if snapshot.applied || snapshot.modified.is_empty() {
                return (None, HashSet::new(), Vec::new());
            }
            (
                Some(snapshot.overlay.clone()),
                snapshot.modified.clone(),
                runtime.apply_observers.values().cloned().collect::<Vec<_>>(),
            )
        });
        let Some(overlay) = overlay else {
            return false;
        };
        with_snapshots(|runtime| {
            for (state, value) in overlay {
                write_global(runtime, state, value);
            }
            if let Some(snapshot) = runtime.snapshots.get_mut(&self.0) {
                snapshot.applied = true;
                snapshot.overlay.clear();
                snapshot.modified.clear();
            }
        });
        let _ = modified;
        for observer in observers {
            observer();
        }
        true
    }

    pub fn dispose(self) {
        with_snapshots(|runtime| {
            runtime.snapshots.remove(&self.0);
        });
    }
}

impl Snapshot {
    pub fn dispose(self) {
        with_snapshots(|runtime| {
            runtime.snapshots.remove(&self.0);
        });
    }
}

/// 对齐 `Snapshot.takeNestedSnapshot`：从当前快照派生只读快照。
pub fn takeSnapshot() -> Snapshot {
    with_snapshots(|runtime| {
        let parent_id = current_id(runtime);
        let id = SnapshotId(runtime.next_id);
        runtime.next_id = runtime.next_id.wrapping_add(1);
        let parent = runtime.snapshots[&parent_id].clone();
        runtime.snapshots.insert(
            id,
            SnapshotData {
                parent: Some(parent_id),
                read_only: true,
                overlay: HashMap::new(),
                modified: HashSet::new(),
                applied: false,
                read_observer: parent.read_observer,
                write_observer: None,
            },
        );
        Snapshot(id)
    })
}

/// 对齐 `takeMutableSnapshot`：从当前快照派生可写快照。
pub fn takeMutableSnapshot() -> MutableSnapshot {
    with_snapshots(|runtime| {
        let parent_id = current_id(runtime);
        let id = SnapshotId(runtime.next_id);
        runtime.next_id = runtime.next_id.wrapping_add(1);
        let parent = runtime.snapshots[&parent_id].clone();
        runtime.snapshots.insert(
            id,
            SnapshotData {
                parent: Some(parent_id),
                read_only: false,
                overlay: HashMap::new(),
                modified: HashSet::new(),
                applied: false,
                read_observer: parent.read_observer,
                write_observer: parent.write_observer,
            },
        );
        MutableSnapshot(id)
    })
}

/// 当前生效的快照 id（对齐 `currentSnapshot()`）。
pub fn currentSnapshotId() -> SnapshotId {
    with_snapshots(|runtime| current_id(runtime))
}

/// 临时合并读写观察者执行 block，结束后恢复（对齐 `Snapshot.observe`）。
pub fn observe(
    read: Option<Observer>,
    write: Option<Observer>,
    block: impl FnOnce(),
) {
    let id = currentSnapshotId();
    let (old_read, old_write) = with_snapshots(|runtime| {
        let snapshot = runtime.snapshots.get_mut(&id).expect("current snapshot");
        let old = (snapshot.read_observer.clone(), snapshot.write_observer.clone());
        if read.is_some() || write.is_some() {
            snapshot.read_observer = read.or_else(|| old.0.clone());
            snapshot.write_observer = write.or_else(|| old.1.clone());
        }
        old
    });
    block();
    with_snapshots(|runtime| {
        if let Some(snapshot) = runtime.snapshots.get_mut(&id) {
            snapshot.read_observer = old_read;
            snapshot.write_observer = old_write;
        }
    });
}

/// 在 block 内禁用读观察（对齐 `withoutReadObservation`）。
pub fn withoutReadObservation(block: impl FnOnce()) {
    let id = currentSnapshotId();
    let old = with_snapshots(|runtime| {
        let snapshot = runtime.snapshots.get_mut(&id).expect("current snapshot");
        let old = snapshot.read_observer.take();
        old
    });
    block();
    with_snapshots(|runtime| {
        if let Some(snapshot) = runtime.snapshots.get_mut(&id) {
            snapshot.read_observer = old;
        }
    });
}

/// 注册 apply 观察者（对齐 `registerApplyObserver`）。
pub fn registerApplyObserver(observer: ApplyObserver) -> ObserverHandle {
    with_snapshots(|runtime| {
        let id = runtime.next_observer;
        runtime.next_observer = runtime.next_observer.wrapping_add(1);
        runtime.apply_observers.insert(id, observer);
        ObserverHandle(id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn unapplied_snapshot_writes_are_isolated() {
        let state = mutableSnapshotStateOf(1_i32);
        let snapshot = takeMutableSnapshot();
        {
            let _guard = snapshot.enter();
            state.set(2);
            assert_eq!(state.get(), 2);
        }
        assert_eq!(state.get(), 1);
        assert!(snapshot.hasPendingChanges());
        assert!(snapshot.apply());
        assert_eq!(state.get(), 2);
        assert!(!snapshot.hasPendingChanges());
    }

    #[test]
    fn read_only_snapshot_sees_consistent_view() {
        let state = mutableSnapshotStateOf(10_i32);
        let read_snapshot = takeSnapshot();
        {
            let _guard = read_snapshot.enter();
            assert_eq!(state.get(), 10);
        }
        state.set(20);
        {
            let _guard = read_snapshot.enter();
            assert_eq!(state.get(), 10);
        }
        assert_eq!(state.get(), 20);
    }

    #[test]
    fn observers_are_notified() {
        let state = mutableSnapshotStateOf(0_i32);
        let reads = Rc::new(Cell::new(0));
        let writes = Rc::new(Cell::new(0));
        let applies = Rc::new(Cell::new(0));
        let snapshot = takeMutableSnapshot();
        {
            let _guard = snapshot.enter();
            let r = Rc::clone(&reads);
            let w = Rc::clone(&writes);
            observe(
                Some(Rc::new(move |_| r.set(r.get() + 1))),
                Some(Rc::new(move |_| w.set(w.get() + 1))),
                || {
                    state.set(5);
                    let _ = state.get();
                },
            );
        }
        assert_eq!(writes.get(), 1);
        assert_eq!(reads.get(), 1);

        let a = Rc::clone(&applies);
        let handle = registerApplyObserver(Rc::new(move || a.set(a.get() + 1)));
        snapshot.apply();
        assert_eq!(applies.get(), 1);
        handle.dispose();
    }

    #[test]
    fn multiple_writes_in_one_snapshot_apply_atomically() {
        let first = mutableSnapshotStateOf(1_i32);
        let second = mutableSnapshotStateOf(2_i32);
        let snapshot = takeMutableSnapshot();
        {
            let _guard = snapshot.enter();
            first.set(11);
            second.set(22);
        }
        assert_eq!(first.get(), 1);
        assert_eq!(second.get(), 2);
        snapshot.apply();
        assert_eq!(first.get(), 11);
        assert_eq!(second.get(), 22);
    }
}
