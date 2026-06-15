//! 对齐 `androidx.compose.foundation.pager`：PageSize / PagerSnapDistance / 页面偏移算法。

use super::snap::{calculateDistanceToDesiredSnapPosition, SnapPosition};
use rustmp_runtime::prelude::{mutableStateOf, MutableState};

/// 对齐 `PageSize.kt:32-75`。`Fixed` 直接以像素表示（Kotlin 的 `Dp` 需 density 转换）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageSize {
    /// 页面占满可用空间。
    Fill,
    /// 固定像素尺寸。
    Fixed(i32),
}

impl PageSize {
    pub fn calculateMainAxisPageSize(self, available_space: i32, _page_spacing: i32) -> i32 {
        match self {
            Self::Fill => available_space,
            Self::Fixed(size) => size,
        }
    }
}

/// 对齐 `PagerSnapDistance.kt:28-65`。
pub trait PagerSnapDistance {
    /// 限制一次 fling 可跨越的页数；返回被约束后的目标页。
    fn calculateTargetPage(
        &self,
        start_page: i32,
        suggested_target_page: i32,
        _velocity: f32,
        _page_size: i32,
        _page_spacing: i32,
    ) -> i32;
}

/// 对齐 `PagerSnapDistanceMaxPages`：把目标页限制在 `start_page ± pages_limit`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PagerSnapDistanceMaxPages {
    pub pagesLimit: i32,
}

impl PagerSnapDistanceMaxPages {
    pub fn new(pages: i32) -> Self {
        assert!(pages >= 0, "pages should be greater than or equal to 0");
        Self { pagesLimit: pages }
    }
}

impl PagerSnapDistance for PagerSnapDistanceMaxPages {
    fn calculateTargetPage(
        &self,
        start_page: i32,
        suggested_target_page: i32,
        _velocity: f32,
        _page_size: i32,
        _page_spacing: i32,
    ) -> i32 {
        let minimum = (start_page as i64 - self.pagesLimit as i64).max(0) as i32;
        let maximum = (start_page as i64 + self.pagesLimit as i64).min(i32::MAX as i64) as i32;
        suggested_target_page.clamp(minimum, maximum)
    }
}

/// 对齐 `PagerSnapDistance.atMost(pages)`。
pub fn pagerSnapDistanceAtMost(pages: i32) -> PagerSnapDistanceMaxPages {
    PagerSnapDistanceMaxPages::new(pages)
}

/// 可见页的测量信息（对齐 `MeasuredPage` 中与吸附计算相关的字段）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageInfo {
    pub index: i32,
    pub offset: i32,
    pub size: i32,
}

/// 页面定位结果：页索引与其在主轴上的偏移。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageOffset {
    pub index: i32,
    pub offset: i32,
}

/// 对齐 `PagerMeasure.kt:565-588`：选出离目标吸附位置最近的可见页。
pub fn calculateNewCurrentPage(
    viewport_size: i32,
    visible_pages: &[PageInfo],
    before_content_padding: i32,
    after_content_padding: i32,
    item_size: i32,
    snap_position: SnapPosition,
    page_count: i32,
) -> Option<PageInfo> {
    visible_pages
        .iter()
        .copied()
        .min_by(|left, right| {
            let left_distance = calculateDistanceToDesiredSnapPosition(
                viewport_size,
                before_content_padding,
                after_content_padding,
                item_size,
                left.offset,
                left.index,
                snap_position,
                page_count,
            )
            .abs();
            let right_distance = calculateDistanceToDesiredSnapPosition(
                viewport_size,
                before_content_padding,
                after_content_padding,
                item_size,
                right.offset,
                right.index,
                snap_position,
                page_count,
            )
            .abs();
            left_distance
                .partial_cmp(&right_distance)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
}

/// 简化的 `PagerMeasure.kt:630-` 页面偏移计算：等尺寸页按 `size + spacing` 步进排列。
///
/// `reverse_layout` 为 true 时反转页面顺序（对齐 Kotlin 的 reverseLayout 镜像语义）。
pub fn calculatePagesOffsets(
    page_count: i32,
    page_size: i32,
    spacing: i32,
    scroll_offset: i32,
    reverse_layout: bool,
) -> Vec<PageOffset> {
    let step = page_size + spacing;
    (0..page_count.max(0))
        .map(|index| {
            let position = if reverse_layout {
                page_count - 1 - index
            } else {
                index
            };
            PageOffset {
                index,
                offset: position * step - scroll_offset,
            }
        })
        .collect()
}

/// 对齐 KMP `PagerState`：`currentPage` / `targetPage` / `currentPageOffsetFraction` 三态契约。
/// 状态由 `MutableState` 承载，读取自动登记重组依赖，不使用全局句柄。
#[derive(Clone, Copy, Debug)]
pub struct PagerState {
    pub currentPage: MutableState<i32>,
    pub targetPage: MutableState<i32>,
    pub currentPageOffsetFraction: MutableState<f32>,
    pub pageCount: MutableState<i32>,
    pub pageStep: i32,
}

impl PagerState {
    pub fn new(current_page: i32, page_count: i32, page_step: i32) -> Self {
        assert!(page_count > 0, "pageCount should be greater than 0");
        Self {
            currentPage: mutableStateOf(current_page),
            targetPage: mutableStateOf(current_page),
            currentPageOffsetFraction: mutableStateOf(0.0),
            pageCount: mutableStateOf(page_count),
            pageStep: page_step.max(1),
        }
    }

    /// 同步切页（对齐 `scrollToPage`）：落位后立即更新三态。
    pub fn scrollToPage(&self, page: i32) -> f32 {
        let page = page.clamp(0, self.pageCount.get() - 1);
        let from = self.currentPage.get();
        self.currentPage.set(page);
        self.targetPage.set(page);
        self.currentPageOffsetFraction.set(0.0);
        (page - from) as f32 * self.pageStep as f32
    }

    /// 对齐 `animateScrollToPage` 的位移契约：只给出总位移，逐帧推进由宿主驱动。
    pub fn animateDisplacementToPage(&self, page: i32) -> f32 {
        let page = page.clamp(0, self.pageCount.get() - 1);
        self.targetPage.set(page);
        (page - self.currentPage.get()) as f32 * self.pageStep as f32
            - self.currentPageOffsetFraction.get() * self.pageStep as f32
    }

    /// 拖拽 / 动画过程中按当前滚动偏移更新三态（fraction 限制在 -0.5..0.5）。
    pub fn updateFromOffset(&self, scroll_offset: f32) {
        let step = self.pageStep as f32;
        let raw = scroll_offset / step;
        let page = raw.round() as i32;
        let fraction = (raw - page as f32).clamp(-0.5, 0.5);
        self.currentPage.set(page.clamp(0, self.pageCount.get() - 1));
        self.currentPageOffsetFraction.set(fraction);
        if fraction.abs() < f32::EPSILON {
            self.targetPage.set(page);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_size_resolves_main_axis() {
        assert_eq!(PageSize::Fill.calculateMainAxisPageSize(300, 8), 300);
        assert_eq!(PageSize::Fixed(120).calculateMainAxisPageSize(300, 8), 120);
    }

    #[test]
    fn snap_distance_limits_target_page() {
        let policy = pagerSnapDistanceAtMost(2);
        assert_eq!(policy.calculateTargetPage(5, 9, 0.0, 100, 0), 7);
        assert_eq!(policy.calculateTargetPage(5, 1, 0.0, 100, 0), 3);
        assert_eq!(policy.calculateTargetPage(0, 99, 0.0, 100, 0), 2);
    }

    #[test]
    fn current_page_is_closest_to_snap_position() {
        let pages = [
            PageInfo { index: 0, offset: -100, size: 100 },
            PageInfo { index: 1, offset: 0, size: 100 },
            PageInfo { index: 2, offset: 100, size: 100 },
        ];
        let current = calculateNewCurrentPage(100, &pages, 0, 0, 100, SnapPosition::Start, 3);
        assert_eq!(current.map(|page| page.index), Some(1));
    }

    #[test]
    fn pager_state_tracks_page_and_fraction() {
        use rustmp_runtime::runtime::ComposeContext;
        let _context = ComposeContext::new();
        let state = PagerState::new(0, 5, 100);
        assert_eq!(state.scrollToPage(2), 200.0);
        assert_eq!(state.currentPage.get(), 2);
        assert_eq!(state.targetPage.get(), 2);
        state.updateFromOffset(250.0);
        assert_eq!(state.currentPage.get(), 3);
        assert!(state.currentPageOffsetFraction.get() <= -0.49);
        state.updateFromOffset(230.0);
        assert_eq!(state.currentPage.get(), 2);
        assert!(state.currentPageOffsetFraction.get() > 0.0);
        assert_eq!(state.animateDisplacementToPage(4), 200.0 - 30.0);
    }

    #[test]
    fn page_offsets_step_by_size_plus_spacing() {
        let offsets = calculatePagesOffsets(3, 100, 8, 0, false);
        assert_eq!(offsets[0], PageOffset { index: 0, offset: 0 });
        assert_eq!(offsets[1], PageOffset { index: 1, offset: 108 });
        assert_eq!(offsets[2], PageOffset { index: 2, offset: 216 });

        let scrolled = calculatePagesOffsets(3, 100, 8, 50, false);
        assert_eq!(scrolled[1].offset, 58);

        let reversed = calculatePagesOffsets(3, 100, 8, 0, true);
        assert_eq!(reversed[0].offset, 216);
        assert_eq!(reversed[2].offset, 0);
    }
}
