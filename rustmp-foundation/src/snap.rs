//! 对齐 `androidx.compose.foundation.gestures.snapping`：吸附位置与最终偏移算法。

use rustmp_runtime::prelude::MutableState;

use crate::lazy_layout::LazyListLayoutInfo;
use crate::pager::PageInfo;

/// 对齐 `SnapPosition.kt:26`：Kotlin 是 interface，允许自定义策略。
pub trait SnapPositionStrategy {
    fn position(
        &self,
        layout_size: i32,
        item_size: i32,
        before_content_padding: i32,
        after_content_padding: i32,
        item_index: i32,
        item_count: i32,
    ) -> i32;
}

/// 描述条目在其容器中吸附后对齐的位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapPosition {
    /// 条目中心与容器中心对齐。
    Center,
    /// 条目起点与容器起点对齐（含 content padding）。
    Start,
    /// 条目终点与容器终点对齐。
    End,
}

impl SnapPosition {
    /// 对齐 SnapPosition.kt:48-55。返回吸附位置的偏移（相对布局起点，含前置 padding）。
    pub fn position(
        self,
        layout_size: i32,
        item_size: i32,
        before_content_padding: i32,
        after_content_padding: i32,
        _item_index: i32,
        _item_count: i32,
    ) -> i32 {
        let available = layout_size - before_content_padding - after_content_padding;
        match self {
            Self::Center => available / 2 - item_size / 2,
            Self::Start => 0,
            Self::End => available - item_size,
        }
    }
}

impl SnapPositionStrategy for SnapPosition {
    fn position(
        &self,
        layout_size: i32,
        item_size: i32,
        before_content_padding: i32,
        after_content_padding: i32,
        item_index: i32,
        item_count: i32,
    ) -> i32 {
        (*self).position(
            layout_size,
            item_size,
            before_content_padding,
            after_content_padding,
            item_index,
            item_count,
        )
    }
}

/// 对齐 SnapPosition.kt:116-140：条目当前偏移到目标吸附位置的距离。
pub fn calculateDistanceToDesiredSnapPosition(
    main_axis_viewport_size: i32,
    before_content_padding: i32,
    after_content_padding: i32,
    item_size: i32,
    item_offset: i32,
    item_index: i32,
    snap_position: SnapPosition,
    item_count: i32,
) -> f32 {
    calculateDistanceToDesiredSnapPositionWith(
        &snap_position,
        main_axis_viewport_size,
        before_content_padding,
        after_content_padding,
        item_size,
        item_offset,
        item_index,
        item_count,
    )
}

/// 可注入策略版本（对齐 `SnapPosition` interface 的扩展性）。
pub fn calculateDistanceToDesiredSnapPositionWith(
    snap_position: &dyn SnapPositionStrategy,
    main_axis_viewport_size: i32,
    before_content_padding: i32,
    after_content_padding: i32,
    item_size: i32,
    item_offset: i32,
    item_index: i32,
    item_count: i32,
) -> f32 {
    let desired = snap_position.position(
        main_axis_viewport_size,
        item_size,
        before_content_padding,
        after_content_padding,
        item_index,
        item_count,
    );
    item_offset as f32 - desired as f32
}

/// 对齐 SnapLayoutInfoProvider.kt:35-62。
pub trait SnapLayoutInfoProvider {
    /// 进入吸附前要消耗的距离；默认按自然衰减偏移。
    fn calculateApproachOffset(&self, _velocity: f32, decay_offset: f32) -> f32 {
        decay_offset
    }

    /// 给定速度方向上的下一个吸附偏移。
    fn calculateSnapOffset(&self, velocity: f32) -> f32;
}

/// 从候选条目里按速度选出吸附目标，返回需要滚动的距离（对齐 KMP 的 `snapOffset`）。
fn snapOffsetForItems(
    items: &[(i32, i32, i32)],
    velocity: f32,
    viewport_size: i32,
    before_content_padding: i32,
    after_content_padding: i32,
    snap_position: &dyn SnapPositionStrategy,
) -> f32 {
    if items.is_empty() {
        return NO_DISTANCE;
    }
    let count = items.len() as i32;
    let mut candidates: Vec<(i32, f32)> = items
        .iter()
        .map(|(index, offset, size)| {
            (
                *index,
                calculateDistanceToDesiredSnapPositionWith(
                    snap_position,
                    viewport_size,
                    before_content_padding,
                    after_content_padding,
                    *size,
                    *offset,
                    *index,
                    count,
                ),
            )
        })
        .collect();
    candidates.sort_by(|a, b| a.1.total_cmp(&b.1));
    let nearest = 0usize;
    let chosen = if velocity > MIN_FLING_VELOCITY_DP {
        candidates.iter().find(|candidate| candidate.1 > candidates[nearest].1)
    } else if velocity < -MIN_FLING_VELOCITY_DP {
        candidates.iter().rev().find(|candidate| candidate.1 < candidates[nearest].1)
    } else {
        None
    }
    .map(|candidate| candidate.1)
    .unwrap_or(candidates[nearest].1);
    let distance = -chosen;
    if distance.is_finite() { distance } else { NO_DISTANCE }
}

/// 对齐 KMP `LazyListSnapLayoutInfoProvider`：layoutInfo 由 State 发布，reader 自动登记依赖。
#[derive(Clone, Copy, Debug)]
pub struct LazyListSnapLayoutInfoProvider {
    pub layoutInfo: MutableState<LazyListLayoutInfo>,
    pub snapPosition: SnapPosition,
}

impl LazyListSnapLayoutInfoProvider {
    pub fn new(layoutInfo: MutableState<LazyListLayoutInfo>, snapPosition: SnapPosition) -> Self {
        Self { layoutInfo, snapPosition }
    }
}

impl SnapLayoutInfoProvider for LazyListSnapLayoutInfoProvider {
    fn calculateApproachOffset(&self, velocity: f32, decay_offset: f32) -> f32 {
        let snap_offset = self.calculateSnapOffset(velocity);
        if velocity.signum() == snap_offset.signum() && decay_offset.abs() > snap_offset.abs() {
            snap_offset
        } else {
            decay_offset
        }
    }

    fn calculateSnapOffset(&self, velocity: f32) -> f32 {
        let info = self.layoutInfo.get();
        let items: Vec<(i32, i32, i32)> = info
            .visibleItemsInfo
            .iter()
            .map(|item| (item.index as i32, item.offset, item.size))
            .collect();
        snapOffsetForItems(
            &items,
            velocity,
            info.viewportSize,
            info.beforeContentPadding,
            info.afterContentPadding,
            &self.snapPosition,
        )
    }
}

/// 对齐 KMP `PagerSnapLayoutInfoProvider`：可见页由 State 发布。
#[derive(Clone, Copy, Debug)]
pub struct PagerSnapLayoutInfoProvider {
    pub visiblePages: MutableState<Vec<PageInfo>>,
    pub viewportSize: i32,
    pub beforeContentPadding: i32,
    pub afterContentPadding: i32,
    pub snapPosition: SnapPosition,
}

impl PagerSnapLayoutInfoProvider {
    pub fn new(
        visiblePages: MutableState<Vec<PageInfo>>,
        viewportSize: i32,
        snapPosition: SnapPosition,
    ) -> Self {
        Self {
            visiblePages,
            viewportSize,
            beforeContentPadding: 0,
            afterContentPadding: 0,
            snapPosition,
        }
    }

    pub fn withContentPadding(mut self, before: i32, after: i32) -> Self {
        self.beforeContentPadding = before;
        self.afterContentPadding = after;
        self
    }
}

impl SnapLayoutInfoProvider for PagerSnapLayoutInfoProvider {
    fn calculateApproachOffset(&self, velocity: f32, decay_offset: f32) -> f32 {
        let snap_offset = self.calculateSnapOffset(velocity);
        if velocity.signum() == snap_offset.signum() && decay_offset.abs() > snap_offset.abs() {
            snap_offset
        } else {
            decay_offset
        }
    }

    fn calculateSnapOffset(&self, velocity: f32) -> f32 {
        let pages = self.visiblePages.get();
        let items: Vec<(i32, i32, i32)> = pages
            .iter()
            .map(|page| (page.index, page.offset, page.size))
            .collect();
        snapOffsetForItems(
            &items,
            velocity,
            self.viewportSize,
            self.beforeContentPadding,
            self.afterContentPadding,
            &self.snapPosition,
        )
    }
}

/// 对齐 SnapFlingBehavior 中 `FinalSnappingItem` 的四个分支。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinalSnappingItem {
    ClosestItem,
    NextItem,
    PreviousItem,
    None,
}

/// Kotlin 中的 `NoDistance`（0f）。
pub const NO_DISTANCE: f32 = 0.0;

/// 触发 fling 的最小速度（dp/s），对齐 `MinFlingVelocityDp = 400.dp`。
pub const MIN_FLING_VELOCITY_DP: f32 = 400.0;

/// 对齐 SnapFlingBehavior.kt:437-468：根据候选条目与上下界求最终滚动距离。
pub fn calculateFinalOffset(
    snapping_offset: FinalSnappingItem,
    lower_bound: f32,
    upper_bound: f32,
) -> f32 {
    let final_distance = match snapping_offset {
        FinalSnappingItem::ClosestItem => {
            if upper_bound.abs() <= lower_bound.abs() {
                upper_bound
            } else {
                lower_bound
            }
        }
        FinalSnappingItem::NextItem => upper_bound,
        FinalSnappingItem::PreviousItem => lower_bound,
        FinalSnappingItem::None => NO_DISTANCE,
    };
    if final_distance.is_finite() {
        final_distance
    } else {
        NO_DISTANCE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_position_matches_kotlin_formulas() {
        assert_eq!(SnapPosition::Center.position(100, 20, 0, 0, 0, 1), 40);
        assert_eq!(SnapPosition::Center.position(100, 20, 10, 10, 0, 1), 30);
        assert_eq!(SnapPosition::Start.position(100, 20, 10, 10, 0, 1), 0);
        assert_eq!(SnapPosition::End.position(100, 20, 10, 10, 0, 1), 60);
    }

    #[test]
    fn distance_to_desired_snap_position() {
        assert_eq!(
            calculateDistanceToDesiredSnapPosition(100, 0, 0, 20, 55, 0, SnapPosition::Center, 1),
            15.0
        );
    }

    #[test]
    fn state_backed_providers_expose_snap_offsets() {
        use crate::lazy_layout::LazyListLayoutCalculator;
        use crate::pager::PageInfo;
        use rustmp_runtime::prelude::mutableStateOf;
        use rustmp_runtime::runtime::ComposeContext;

        let _context = ComposeContext::new();
        let info = LazyListLayoutCalculator::new(vec![50, 50, 50]).measure(100, 25);
        let list = LazyListSnapLayoutInfoProvider::new(mutableStateOf(info), SnapPosition::Center);
        assert!(list.calculateSnapOffset(0.0).is_finite());

        let pages = mutableStateOf(vec![
            PageInfo { index: 0, offset: 0, size: 100 },
            PageInfo { index: 1, offset: 100, size: 100 },
        ]);
        let pager = PagerSnapLayoutInfoProvider::new(pages, 100, SnapPosition::Center);
        assert_eq!(pager.calculateSnapOffset(0.0), 0.0);
        assert!(pager.calculateApproachOffset(800.0, 500.0).abs() <= 500.0);
    }

    #[test]
    fn snap_position_strategy_is_injectable() {
        struct StartBias;
        impl SnapPositionStrategy for StartBias {
            fn position(&self, _layout: i32, _item: i32, _before: i32, _after: i32, _index: i32, _count: i32) -> i32 {
                7
            }
        }
        assert_eq!(
            calculateDistanceToDesiredSnapPositionWith(&StartBias, 100, 0, 0, 20, 20, 0, 1),
            13.0
        );
    }

    #[test]
    fn final_offset_picks_closest_or_directed_item() {
        assert_eq!(calculateFinalOffset(FinalSnappingItem::ClosestItem, -30.0, 10.0), 10.0);
        assert_eq!(calculateFinalOffset(FinalSnappingItem::ClosestItem, 5.0, -40.0), 5.0);
        assert_eq!(calculateFinalOffset(FinalSnappingItem::NextItem, -3.0, 44.0), 44.0);
        assert_eq!(calculateFinalOffset(FinalSnappingItem::PreviousItem, -44.0, 3.0), -44.0);
        assert_eq!(calculateFinalOffset(FinalSnappingItem::None, 1.0, 2.0), 0.0);
        assert_eq!(calculateFinalOffset(FinalSnappingItem::NextItem, 1.0, f32::INFINITY), 0.0);
    }
}
