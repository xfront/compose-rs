//! 对齐 `androidx.compose.foundation.lazy.layout.IntervalList.kt`。

/// 对齐 `IntervalList.Interval`：区间在扁平 item 索引空间中的位置与值。
#[derive(Clone, Debug, PartialEq)]
pub struct Interval<T> {
    pub startIndex: i32,
    pub size: i32,
    pub value: T,
}

impl<T> Interval<T> {
    pub fn new(start_index: i32, size: i32, value: T) -> Self {
        assert!(start_index >= 0, "startIndex should be >= 0");
        assert!(size > 0, "size should be > 0");
        Self {
            startIndex: start_index,
            size,
            value,
        }
    }

    pub fn contains(&self, index: i32) -> bool {
        index >= self.startIndex && index < self.startIndex + self.size
    }
}

/// 对齐 `MutableIntervalList`：可增长的区间表，带上次命中缓存的二分查找。
#[derive(Clone, Debug)]
pub struct MutableIntervalList<T> {
    intervals: Vec<Interval<T>>,
    size: i32,
    last_interval: Option<usize>,
}

impl<T> Default for MutableIntervalList<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> MutableIntervalList<T> {
    pub fn new() -> Self {
        Self {
            intervals: Vec::new(),
            size: 0,
            last_interval: None,
        }
    }

    /// 所有区间的 item 数量之和（不是区间个数）。
    pub fn size(&self) -> i32 {
        self.size
    }

    /// 对齐 `addInterval`：size 为 0 时不插入，负数非法。
    pub fn addInterval(&mut self, size: i32, value: T) {
        assert!(size >= 0, "size should be >= 0");
        if size == 0 {
            return;
        }
        self.intervals
            .push(Interval::new(self.size, size, value));
        self.size += size;
    }

    /// 对齐 `get(index)`：越界时 panic，与 Kotlin 抛 `IndexOutOfBoundsException` 对应。
    pub fn get(&self, index: i32) -> &Interval<T> {
        self.check_index_bounds(index);
        let position = self.binary_search(index);
        &self.intervals[position]
    }

    /// 对齐 `forEach`：迭代包含 `from_index..=to_index` 的所有区间（含首尾）。
    pub fn forEach(
        &self,
        from_index: i32,
        to_index: i32,
        mut block: impl FnMut(&Interval<T>),
    ) {
        self.check_index_bounds(from_index);
        self.check_index_bounds(to_index);
        assert!(
            to_index >= from_index,
            "toIndex should be not smaller than fromIndex"
        );

        let mut position = self.binary_search(from_index);
        let mut item_index = self.intervals[position].startIndex;
        while item_index <= to_index {
            let interval = &self.intervals[position];
            block(interval);
            item_index += interval.size;
            position += 1;
            if position >= self.intervals.len() {
                break;
            }
        }
    }

    /// 命中缓存版本（用于连续局部查询）。
    pub fn getCached(&mut self, index: i32) -> &Interval<T> {
        self.check_index_bounds(index);
        if let Some(position) = self.last_interval {
            if self.intervals[position].contains(index) {
                return &self.intervals[position];
            }
        }
        let position = self.binary_search(index);
        self.last_interval = Some(position);
        &self.intervals[position]
    }

    fn check_index_bounds(&self, index: i32) {
        assert!(index >= 0 && index < self.size, "Index {index}, size {}", self.size);
    }

    /// 找到 startIndex <= itemIndex 的最大区间下标。
    fn binary_search(&self, item_index: i32) -> usize {
        let mut low = 0_usize;
        let mut high = self.intervals.len();
        while low < high {
            let middle = low + (high - low) / 2;
            if self.intervals[middle].startIndex <= item_index {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low.saturating_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_reports_containment() {
        let interval = Interval::new(5, 3, "a");
        assert!(!interval.contains(4));
        assert!(interval.contains(5));
        assert!(interval.contains(7));
        assert!(!interval.contains(8));
    }

    #[test]
    fn add_interval_skips_zero_and_tracks_total_size() {
        let mut list = MutableIntervalList::new();
        list.addInterval(0, "skip");
        assert_eq!(list.size(), 0);
        list.addInterval(2, "a");
        list.addInterval(3, "b");
        assert_eq!(list.size(), 5);
        assert_eq!(list.get(0).value, "a");
        assert_eq!(list.get(1).value, "a");
        assert_eq!(list.get(2).value, "b");
        assert_eq!(list.get(4).value, "b");
    }

    #[test]
    fn for_each_visits_intersecting_intervals() {
        let mut list = MutableIntervalList::new();
        list.addInterval(2, 10_i32);
        list.addInterval(3, 20);
        list.addInterval(4, 30);
        let mut visited = Vec::new();
        list.forEach(1, 5, |interval| visited.push(interval.value));
        assert_eq!(visited, vec![10, 20, 30]);
    }

    #[test]
    fn cached_get_returns_same_interval() {
        let mut list = MutableIntervalList::new();
        list.addInterval(4, "first");
        list.addInterval(4, "second");
        assert_eq!(list.getCached(0).value, "first");
        assert_eq!(list.getCached(3).value, "first");
        assert_eq!(list.getCached(4).value, "second");
    }

    #[test]
    #[should_panic(expected = "Index 5, size 5")]
    fn out_of_range_get_panics() {
        let mut list = MutableIntervalList::new();
        list.addInterval(5, 1_i32);
        let _ = list.get(5);
    }
}
