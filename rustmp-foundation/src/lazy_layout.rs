//! 对齐 `LazyListLayoutInfo` / `LazyListItemInfo` 的纯计算布局层。
//!
//! 这里不依赖 Subcomposition、MeasurePolicy 或 coroutines，只根据已知 item 尺寸、
//! spacing、content padding、viewport 和 scrollOffset 计算可见项与滚动边界。
//! 真实的 LazyList/Grid Measure 仍需 UI 节点树支持，暂不在本层实现。

use rustmp_runtime::prelude::{mutableStateOf, MutableState};

/// 对齐 `LazyListState` 中把 item 对齐到视口的三种方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemAlignment {
    Start,
    End,
    Center,
}

/// 对齐 `LazyListItemInfo`：index/key/offset/size。
#[derive(Clone, Debug, PartialEq)]
pub struct LazyListItemInfo {
    pub index: usize,
    pub key: u64,
    /// item 相对视口顶部的偏移，可能被滚动裁剪为负值。
    pub offset: i32,
    pub size: i32,
}

/// 对齐 `LazyListLayoutInfo`，并补充纯计算所需的滚动边界。
#[derive(Clone, Debug, PartialEq)]
pub struct LazyListLayoutInfo {
    pub visibleItemsInfo: Vec<LazyListItemInfo>,
    pub viewportStartOffset: i32,
    pub viewportEndOffset: i32,
    pub totalItemsCount: usize,
    pub viewportSize: i32,
    pub beforeContentPadding: i32,
    pub afterContentPadding: i32,
    pub mainAxisItemSpacing: i32,
    pub totalContentSize: i32,
    pub reverseLayout: bool,
    pub canScrollBackward: bool,
    pub canScrollForward: bool,
}

impl LazyListLayoutInfo {
    pub fn firstVisibleItemIndex(&self) -> Option<usize> {
        self.visibleItemsInfo.first().map(|item| item.index)
    }

    pub fn lastVisibleItemIndex(&self) -> Option<usize> {
        self.visibleItemsInfo.last().map(|item| item.index)
    }
}

/// 只做几何计算的 LazyList 布局器。
#[derive(Clone, Debug)]
pub struct LazyListLayoutCalculator {
    itemSizes: Vec<i32>,
    itemKeys: Option<Vec<u64>>,
    mainAxisItemSpacing: i32,
    beforeContentPadding: i32,
    afterContentPadding: i32,
    reverseLayout: bool,
}

impl LazyListLayoutCalculator {
    pub fn new(itemSizes: Vec<i32>) -> Self {
        Self {
            itemSizes,
            itemKeys: None,
            mainAxisItemSpacing: 0,
            beforeContentPadding: 0,
            afterContentPadding: 0,
            reverseLayout: false,
        }
    }

    pub fn withKeys(mut self, itemKeys: Vec<u64>) -> Self {
        self.itemKeys = Some(itemKeys);
        self
    }

    pub fn withSpacing(mut self, mainAxisItemSpacing: i32) -> Self {
        self.mainAxisItemSpacing = mainAxisItemSpacing.max(0);
        self
    }

    pub fn withContentPadding(mut self, before: i32, after: i32) -> Self {
        self.beforeContentPadding = before.max(0);
        self.afterContentPadding = after.max(0);
        self
    }

    pub fn withReverseLayout(mut self, reverseLayout: bool) -> Self {
        self.reverseLayout = reverseLayout;
        self
    }

    pub fn itemCount(&self) -> usize {
        self.itemSizes.len()
    }

    pub fn mainAxisItemSpacing(&self) -> i32 {
        self.mainAxisItemSpacing
    }

    pub fn totalContentSize(&self) -> i32 {
        self.beforeContentPadding + self.itemsSpan() + self.afterContentPadding
    }

    pub fn maxScrollOffset(&self, viewportSize: i32) -> i32 {
        (self.totalContentSize() - viewportSize.max(0)).max(0)
    }

    /// 把指定 item 对齐到视口，返回需要的 scrollOffset。
    pub fn scrollOffsetForItem(&self, index: usize, viewportSize: i32, alignment: ItemAlignment) -> i32 {
        let (start, size) = self.itemGeometry(index);
        let viewport = viewportSize.max(0);
        let target = match alignment {
            ItemAlignment::Start => start,
            ItemAlignment::End => start + size - viewport,
            ItemAlignment::Center => start + (size - viewport) / 2,
        };
        target.clamp(0, self.maxScrollOffset(viewport))
    }

    /// 计算当前视口内的 item 与滚动边界。
    pub fn measure(&self, viewportSize: i32, scrollOffset: i32) -> LazyListLayoutInfo {
        let viewportSize = viewportSize.max(0);
        let viewportStart = scrollOffset.clamp(0, self.maxScrollOffset(viewportSize));
        let viewportEnd = viewportStart + viewportSize;
        let mut visibleItemsInfo = Vec::new();

        for index in 0..self.itemSizes.len() {
            let (start, size) = self.itemGeometry(index);
            if size <= 0 || start + size <= viewportStart || start >= viewportEnd {
                continue;
            }
            let key = self
                .itemKeys
                .as_ref()
                .and_then(|keys| keys.get(index).copied())
                .unwrap_or(index as u64);
            visibleItemsInfo.push(LazyListItemInfo {
                index,
                key,
                offset: start - viewportStart,
                size,
            });
        }

        let totalContentSize = self.totalContentSize();
        LazyListLayoutInfo {
            visibleItemsInfo,
            viewportStartOffset: viewportStart,
            viewportEndOffset: viewportEnd,
            totalItemsCount: self.itemSizes.len(),
            viewportSize,
            beforeContentPadding: self.beforeContentPadding,
            afterContentPadding: self.afterContentPadding,
            mainAxisItemSpacing: self.mainAxisItemSpacing,
            totalContentSize,
            reverseLayout: self.reverseLayout,
            canScrollBackward: viewportStart > 0,
            canScrollForward: viewportEnd < totalContentSize,
        }
    }

    fn itemsSpan(&self) -> i32 {
        let sizes: Vec<i32> = self.itemSizes.iter().map(|size| (*size).max(0)).collect();
        let sum: i32 = sizes.iter().sum();
        if sizes.len() > 1 {
            sum + self.mainAxisItemSpacing * (sizes.len() - 1) as i32
        } else {
            sum
        }
    }

    fn itemGeometry(&self, index: usize) -> (i32, i32) {
        let size = self.itemSizes.get(index).copied().unwrap_or(0).max(0);
        let mut cumulative = 0;
        for (current, itemSize) in self.itemSizes.iter().enumerate() {
            if current == index {
                break;
            }
            cumulative += (*itemSize).max(0) + self.mainAxisItemSpacing;
        }
        let start = if self.reverseLayout {
            self.beforeContentPadding + self.itemsSpan() - cumulative - size
        } else {
            self.beforeContentPadding + cumulative
        };
        (start, size)
    }
}

/// 对齐 KMP `LazyListState`：layoutInfo 每次 measure 都发布新值，scrollToItem 复用布局器的对齐计算。
#[derive(Clone, Debug)]
pub struct LazyListState {
    pub layoutInfo: MutableState<LazyListLayoutInfo>,
    pub firstVisibleItemIndex: MutableState<usize>,
    pub scrollOffset: MutableState<i32>,
}

impl LazyListState {
    pub fn new(info: LazyListLayoutInfo) -> Self {
        let index = info.firstVisibleItemIndex().unwrap_or(0);
        let scrollOffset = info.viewportStartOffset;
        Self {
            layoutInfo: mutableStateOf(info),
            firstVisibleItemIndex: mutableStateOf(index),
            scrollOffset: mutableStateOf(scrollOffset),
        }
    }

    /// 每次 measure 后调用：对齐 KMP `neverEqualPolicy()` 的发布语义。
    pub fn publishMeasure(&self, info: LazyListLayoutInfo) {
        self.firstVisibleItemIndex.set(info.firstVisibleItemIndex().unwrap_or(0));
        self.scrollOffset.set(info.viewportStartOffset);
        self.layoutInfo.set(info);
    }

    /// 对齐 `scrollToItem`：返回目标 scrollOffset，由宿主提交后触发 measure。
    pub fn scrollToItem(
        &self,
        calculator: &LazyListLayoutCalculator,
        index: usize,
        viewportSize: i32,
        alignment: ItemAlignment,
    ) -> i32 {
        calculator.scrollOffsetForItem(index, viewportSize, alignment)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_visible_items_with_spacing_and_padding() {
        let calculator = LazyListLayoutCalculator::new(vec![40, 50, 60, 70])
            .withSpacing(10)
            .withContentPadding(5, 15)
            .withKeys(vec![100, 101, 102, 103]);
        let info = calculator.measure(100, 30);

        assert_eq!(info.totalContentSize, 5 + 40 + 10 + 50 + 10 + 60 + 10 + 70 + 15);
        assert_eq!(info.viewportStartOffset, 30);
        assert_eq!(info.firstVisibleItemIndex(), Some(0));
        assert_eq!(info.lastVisibleItemIndex(), Some(2));
        assert_eq!(info.visibleItemsInfo[0], LazyListItemInfo { index: 0, key: 100, offset: -25, size: 40 });
        assert!(info.canScrollBackward);
        assert!(info.canScrollForward);
    }

    #[test]
    fn scroll_offset_is_clamped_to_content_bounds() {
        let calculator = LazyListLayoutCalculator::new(vec![50, 50, 50]);
        let info = calculator.measure(100, 500);
        assert_eq!(info.viewportStartOffset, 50);
        assert_eq!(info.visibleItemsInfo.len(), 2);
        assert_eq!(info.visibleItemsInfo[0].index, 1);
        assert_eq!(info.firstVisibleItemIndex(), Some(1));
        assert!(!info.canScrollForward);
    }

    #[test]
    fn lazy_list_state_publishes_measure_and_scroll_target() {
        use rustmp_runtime::runtime::ComposeContext;
        let _context = ComposeContext::new();
        let calculator = LazyListLayoutCalculator::new(vec![50, 50, 50]);
        let state = LazyListState::new(calculator.measure(100, 0));
        assert_eq!(state.firstVisibleItemIndex.get(), 0);
        assert_eq!(state.scrollToItem(&calculator, 2, 100, ItemAlignment::Start), 50);
        state.publishMeasure(calculator.measure(100, 50));
        assert_eq!(state.scrollOffset.get(), 50);
        assert_eq!(state.layoutInfo.get().firstVisibleItemIndex(), Some(1));
    }

    #[test]
    fn reverse_layout_places_items_from_the_end() {
        let calculator = LazyListLayoutCalculator::new(vec![20, 30, 40]).withReverseLayout(true);
        let info = calculator.measure(100, 0);
        assert_eq!(info.visibleItemsInfo[0].index, 0);
        assert_eq!(info.visibleItemsInfo[0].offset, 70);
        assert_eq!(calculator.scrollOffsetForItem(2, 100, ItemAlignment::Start), 0);
        assert_eq!(calculator.scrollOffsetForItem(0, 100, ItemAlignment::End), 0);
    }
}
