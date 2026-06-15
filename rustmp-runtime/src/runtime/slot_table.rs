//! 对齐 `androidx.compose.runtime.composer.gapbuffer.SlotTable` 的分组槽位模型。
//!
//! 这里保留「按 group 组织、按位置存槽、组可移动/删除」的核心语义，
//! 不实现 gap buffer 的物理压缩；上层仍用 `Composer` 的捕获回放做跳过优化。

use std::collections::HashMap;

use super::SlotValue;

#[derive(Clone, Default)]
struct SlotGroup {
    parent: Option<u64>,
    slots: Vec<SlotValue>,
    keys: Vec<Option<u64>>,
}

/// 按 group 组织的槽位表。
#[derive(Clone, Default)]
pub struct SlotTable {
    groups: HashMap<u64, SlotGroup>,
    stack: Vec<u64>,
}

impl SlotTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// 进入一个 group（同 key 复用已有槽位）。
    pub fn startGroup(&mut self, key: u64) {
        let parent = self.stack.last().copied();
        self.groups.entry(key).or_insert_with(|| SlotGroup {
            parent,
            ..SlotGroup::default()
        });
        self.stack.push(key);
    }

    pub fn endGroup(&mut self) {
        self.stack.pop();
    }

    pub fn currentGroup(&self) -> Option<u64> {
        self.stack.last().copied()
    }

    /// 在当前 group 的第 `index` 个槽位读取或初始化值。
    pub fn remembered<T: Clone + 'static>(
        &mut self,
        index: usize,
        keys: Option<u64>,
        init: impl FnOnce() -> T,
    ) -> T {
        let key = match self.currentGroup() {
            Some(key) => key,
            None => return init(),
        };
        let group = self.groups.entry(key).or_default();
        if group.slots.len() <= index {
            group.slots.resize_with(index + 1, || SlotValue::new(()));
            group.keys.resize(index + 1, None);
        }
        if group.keys[index] == keys {
            if let Some(value) = group.slots[index].get::<T>() {
                return value.clone();
            }
        }
        let value = init();
        group.slots[index] = SlotValue::new(value.clone());
        group.keys[index] = keys;
        value
    }

    pub fn groupCount(&self) -> usize {
        self.groups.len()
    }

    pub fn slotCount(&self, group: u64) -> usize {
        self.groups.get(&group).map(|group| group.slots.len()).unwrap_or(0)
    }

    pub fn parentOf(&self, group: u64) -> Option<u64> {
        self.groups.get(&group).and_then(|group| group.parent)
    }

    pub fn containsGroup(&self, group: u64) -> bool {
        self.groups.contains_key(&group)
    }

    /// 把一个 group 移到另一个父 group 下（用于列表项移动时保留状态）。
    pub fn moveGroup(&mut self, group: u64, new_parent: u64) -> bool {
        if group == new_parent {
            return false;
        }
        let mut ancestor = Some(new_parent);
        while let Some(current) = ancestor {
            if current == group {
                return false;
            }
            ancestor = self.parentOf(current);
        }
        let Some(entry) = self.groups.get_mut(&group) else {
            return false;
        };
        entry.parent = Some(new_parent);
        true
    }

    /// 删除 group 及其所有后代，返回删除的 group 数量。
    pub fn removeGroup(&mut self, group: u64) -> usize {
        let mut descendants = Vec::new();
        let mut stack = vec![group];
        while let Some(current) = stack.pop() {
            if !self.groups.contains_key(&current) {
                continue;
            }
            descendants.push(current);
            for (&candidate, entry) in &self.groups {
                if entry.parent == Some(current) {
                    stack.push(candidate);
                }
            }
        }
        for descendant in &descendants {
            self.groups.remove(descendant);
        }
        descendants.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_keep_slots_across_reentry() {
        let mut table = SlotTable::new();
        table.startGroup(1);
        let first = table.remembered(0, None, || 10_i32);
        assert_eq!(first, 10);
        table.endGroup();

        table.startGroup(1);
        assert_eq!(table.remembered(0, None, || 99), 10);
        assert_eq!(table.remembered(1, None, || "new"), "new");
        table.endGroup();
        assert_eq!(table.groupCount(), 1);
        assert_eq!(table.slotCount(1), 2);
    }

    #[test]
    fn keyed_slot_reinitializes_on_key_change() {
        let mut table = SlotTable::new();
        table.startGroup(7);
        assert_eq!(table.remembered(0, Some(1), || String::from("a")), "a");
        assert_eq!(table.remembered(0, Some(1), || String::from("b")), "a");
        assert_eq!(table.remembered(0, Some(2), || String::from("c")), "c");
        table.endGroup();
    }

    #[test]
    fn move_and_remove_group() {
        let mut table = SlotTable::new();
        table.startGroup(1);
        table.endGroup();
        table.startGroup(2);
        table.startGroup(3);
        table.endGroup();
        table.endGroup();

        assert_eq!(table.parentOf(3), Some(2));
        assert!(table.moveGroup(3, 1));
        assert_eq!(table.parentOf(3), Some(1));
        assert!(!table.moveGroup(1, 3));
        assert_eq!(table.removeGroup(1), 2);
        assert!(!table.containsGroup(3));
    }
}
