//! 对齐 `SnapshotState.kt` 的 `SnapshotStateList` / `SnapshotStateMap`。
//!
//! 集合内容整体存放在一个 `MutableState` 中：读取集合登记当前 restart group 为读者，
//! 任何写操作都替换内容并精确标脏读者（Kotlin 快照语义的简化但可观察版本）。

use std::collections::HashMap;
use std::hash::Hash;

use crate::runtime::MutableState;
use crate::state::mutableStateOf;

/// 对齐 `SnapshotStateList<T>`。
#[derive(Clone, Debug)]
pub struct SnapshotStateList<T: Clone + 'static> {
    state: MutableState<Vec<T>>,
}

impl<T: Clone + 'static> Default for SnapshotStateList<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Clone + 'static> SnapshotStateList<T> {
    pub fn new() -> Self {
        Self {
            state: mutableStateOf(Vec::new()),
        }
    }

    pub fn from(items: Vec<T>) -> Self {
        Self {
            state: mutableStateOf(items),
        }
    }

    pub fn size(&self) -> usize {
        self.state.get().len()
    }

    pub fn isEmpty(&self) -> bool {
        self.state.get().is_empty()
    }

    pub fn get(&self, index: usize) -> T {
        self.state
            .get()
            .get(index)
            .cloned()
            .unwrap_or_else(|| panic!("index {index} out of bounds"))
    }

    pub fn getOrNull(&self, index: usize) -> Option<T> {
        self.state.get().get(index).cloned()
    }

    pub fn contains(&self, value: &T) -> bool
    where
        T: PartialEq,
    {
        self.state.get().contains(value)
    }

    /// 替换指定位置，返回旧值。
    pub fn set(&self, index: usize, value: T) -> T {
        let mut items = self.state.get();
        let old = std::mem::replace(&mut items[index], value);
        self.state.set(items);
        old
    }

    pub fn add(&self, value: T) {
        self.state.update(|items| items.push(value));
    }

    pub fn addAt(&self, index: usize, value: T) {
        self.state.update(|items| items.insert(index, value));
    }

    pub fn removeAt(&self, index: usize) -> T {
        let mut items = self.state.get();
        let removed = items.remove(index);
        self.state.set(items);
        removed
    }

    pub fn clear(&self) {
        self.state.update(|items| items.clear());
    }

    /// 返回当前内容的独立快照。
    pub fn snapshot(&self) -> Vec<T> {
        self.state.get()
    }
}

/// 对齐 `SnapshotStateMap<K, V>`。
#[derive(Clone, Debug)]
pub struct SnapshotStateMap<K, V>
where
    K: Clone + Eq + Hash + 'static,
    V: Clone + 'static,
{
    state: MutableState<HashMap<K, V>>,
}

impl<K, V> Default for SnapshotStateMap<K, V>
where
    K: Clone + Eq + Hash + 'static,
    V: Clone + 'static,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<K, V> SnapshotStateMap<K, V>
where
    K: Clone + Eq + Hash + 'static,
    V: Clone + 'static,
{
    pub fn new() -> Self {
        Self {
            state: mutableStateOf(HashMap::new()),
        }
    }

    pub fn from(entries: HashMap<K, V>) -> Self {
        Self {
            state: mutableStateOf(entries),
        }
    }

    pub fn size(&self) -> usize {
        self.state.get().len()
    }

    pub fn isEmpty(&self) -> bool {
        self.state.get().is_empty()
    }

    pub fn get(&self, key: &K) -> Option<V> {
        self.state.get().get(key).cloned()
    }

    pub fn containsKey(&self, key: &K) -> bool {
        self.state.get().contains_key(key)
    }

    /// 插入或替换，返回旧值。
    pub fn put(&self, key: K, value: V) -> Option<V> {
        let mut entries = self.state.get();
        let old = entries.insert(key, value);
        self.state.set(entries);
        old
    }

    pub fn remove(&self, key: &K) -> Option<V> {
        let mut entries = self.state.get();
        let old = entries.remove(key);
        self.state.set(entries);
        old
    }

    pub fn clear(&self) {
        self.state.update(|entries| entries.clear());
    }

    pub fn snapshot(&self) -> HashMap<K, V> {
        self.state.get()
    }
}

#[allow(non_snake_case)]
pub fn mutableStateListOf<T: Clone + 'static>() -> SnapshotStateList<T> {
    SnapshotStateList::new()
}

#[allow(non_snake_case)]
pub fn mutableStateListFrom<T: Clone + 'static>(items: Vec<T>) -> SnapshotStateList<T> {
    SnapshotStateList::from(items)
}

#[allow(non_snake_case)]
pub fn mutableStateMapOf<K, V>() -> SnapshotStateMap<K, V>
where
    K: Clone + Eq + Hash + 'static,
    V: Clone + 'static,
{
    SnapshotStateMap::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::ComposeContext;

    #[test]
    fn list_operations_return_values_and_snapshot() {
        let _context = ComposeContext::new();
        let list = mutableStateListOf::<i32>();
        assert!(list.isEmpty());
        list.add(1);
        list.addAt(0, 0);
        assert_eq!(list.snapshot(), vec![0, 1]);
        assert_eq!(list.set(1, 9), 1);
        assert_eq!(list.get(1), 9);
        assert_eq!(list.removeAt(0), 0);
        assert_eq!(list.size(), 1);
        list.clear();
        assert!(list.isEmpty());
    }

    #[test]
    fn map_operations_return_values_and_snapshot() {
        let _context = ComposeContext::new();
        let map = mutableStateMapOf::<String, i32>();
        assert_eq!(map.put("a".to_string(), 1), None);
        assert_eq!(map.put("a".to_string(), 2), Some(1));
        assert_eq!(map.get(&"a".to_string()), Some(2));
        assert!(map.containsKey(&"a".to_string()));
        assert_eq!(map.remove(&"a".to_string()), Some(2));
        assert!(map.isEmpty());
    }

    #[test]
    fn list_writes_invalidate_reading_group() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let list = mutableStateListFrom(vec![1_i32]);
        let mut seen = Vec::new();
        context.recompose(window, |_| {
            let first = list.get(0);
            seen.push(first);
        });
        list.set(0, 7);
        context.recompose(window, |_| {
            let first = list.get(0);
            seen.push(first);
        });
        assert_eq!(seen, vec![1, 7]);
    }
}
