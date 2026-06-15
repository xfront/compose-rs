//! 对齐 `androidx.compose.foundation.gestures.ScrollableState` 与 `Scroll.kt` 的状态层。
//!
//! 帧推进由宿主驱动；本层只负责边界裁剪、consumed 计算与可选的 fling 距离计算，
//! 与 rustmp-runtime 的 `MutableState` / `TaskId` 取消机制配合。

use super::snap::{MIN_FLING_VELOCITY_DP, SnapLayoutInfoProvider};
use rustmp_runtime::prelude::{mutableStateOf, remember};
use rustmp_runtime::runtime::MutableState;

/// 最近一次实际滚动的方向。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollDirection {
    Forward,
    Backward,
}

/// 对齐 Compose `DecayAnimationSpec`：由初速度推算衰减终点与时长。
pub trait DecayAnimationSpec {
    fn calculateTargetOffset(&self, initial_velocity: f32) -> f32;
    fn calculateDuration(&self, initial_velocity: f32) -> i64;
}

/// 指数衰减（对齐 `exponentialDecay`），`friction` 越大衰减距离越短。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExponentialDecay {
    pub friction: f32,
}

impl Default for ExponentialDecay {
    fn default() -> Self {
        Self { friction: 2.0 }
    }
}

impl DecayAnimationSpec for ExponentialDecay {
    fn calculateTargetOffset(&self, initial_velocity: f32) -> f32 {
        initial_velocity / self.friction
    }

    fn calculateDuration(&self, initial_velocity: f32) -> i64 {
        if initial_velocity == 0.0 {
            0
        } else {
            ((4.0 / self.friction) * 1000.0) as i64
        }
    }
}

/// 对齐 `FlingBehavior`：给定初速度返回要消耗的位移。
pub trait FlingBehavior {
    fn performFling(&self, initial_velocity: f32, decay: &dyn DecayAnimationSpec) -> f32;
}

/// 对齐 KMP `SnapFlingBehavior` 的两阶段结果：
/// 先按自然衰减走 `approachDistance`，再用弹簧吸附到 `snapTarget`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapFlingResult {
    pub approachDistance: f32,
    pub snapTarget: f32,
}

/// 对齐 `SnapFlingBehavior.performFling`：宿主逐帧推进 approach，结束后吸附到 target。
pub trait SnapFlingBehavior {
    fn performFling(
        &self,
        initial_velocity: f32,
        decay: &dyn DecayAnimationSpec,
        provider: &dyn SnapLayoutInfoProvider,
    ) -> SnapFlingResult;
}

/// 默认吸附 fling：velocity 低于阈值时直接吸附，否则先衰减再吸附。
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultSnapFlingBehavior;

impl SnapFlingBehavior for DefaultSnapFlingBehavior {
    fn performFling(
        &self,
        initial_velocity: f32,
        decay: &dyn DecayAnimationSpec,
        provider: &dyn SnapLayoutInfoProvider,
    ) -> SnapFlingResult {
        let target = provider.calculateSnapOffset(initial_velocity);
        if initial_velocity.abs() < MIN_FLING_VELOCITY_DP {
            return SnapFlingResult { approachDistance: 0.0, snapTarget: target };
        }
        let natural = decay.calculateTargetOffset(initial_velocity);
        let approach = provider.calculateApproachOffset(initial_velocity, natural);
        let approach = if approach.is_finite() { approach } else { 0.0 };
        SnapFlingResult { approachDistance: approach, snapTarget: target }
    }
}

/// 默认衰减 fling：速度低于 `MinFlingVelocityDp` 时不产生位移。
#[derive(Clone, Copy, Debug, Default)]
pub struct DecayFlingBehavior;

impl FlingBehavior for DecayFlingBehavior {
    fn performFling(&self, initial_velocity: f32, decay: &dyn DecayAnimationSpec) -> f32 {
        if initial_velocity.abs() < MIN_FLING_VELOCITY_DP {
            return 0.0;
        }
        decay.calculateTargetOffset(initial_velocity)
    }
}

/// 对齐 `ScrollableState.kt:185-230`：用外部状态承载 offset / maxOffset / scrolling 标记。
#[derive(Clone, Copy, Debug)]
pub struct ScrollableState {
    offset: MutableState<f32>,
    max_offset: MutableState<f32>,
    scrolling: MutableState<bool>,
    last_direction: MutableState<Option<ScrollDirection>>,
}

impl ScrollableState {
    pub fn new(
        offset: MutableState<f32>,
        max_offset: MutableState<f32>,
        scrolling: MutableState<bool>,
        last_direction: MutableState<Option<ScrollDirection>>,
    ) -> Self {
        Self {
            offset,
            max_offset,
            scrolling,
            last_direction,
        }
    }

    pub fn offset(&self) -> f32 {
        self.offset.get()
    }

    pub fn maxOffset(&self) -> f32 {
        self.max_offset.get()
    }

    pub fn setMaxOffset(&self, value: f32) {
        let max = value.max(0.0);
        self.max_offset.setIfChanged(max);
        self.offset.setIfChanged(self.offset.peek().clamp(0.0, max));
    }

    pub fn canScrollForward(&self) -> bool {
        self.offset() < self.maxOffset()
    }

    pub fn canScrollBackward(&self) -> bool {
        self.offset() > 0.0
    }

    pub fn isScrollInProgress(&self) -> bool {
        self.scrolling.get()
    }

    pub fn lastScrolledDirection(&self) -> Option<ScrollDirection> {
        self.last_direction.get()
    }

    /// 对齐 `dispatchRawDelta`：裁剪到 `[0, maxOffset]` 并返回实际消耗量。
    pub fn dispatchRawDelta(&self, delta: f32) -> f32 {
        if delta.is_nan() {
            return 0.0;
        }
        let previous = self.offset();
        let next = (previous + delta).clamp(0.0, self.maxOffset());
        let consumed = next - previous;
        if consumed != 0.0 {
            self.offset.set(next);
            self.last_direction.set(Some(if consumed > 0.0 {
                ScrollDirection::Forward
            } else {
                ScrollDirection::Backward
            }));
        }
        consumed
    }

    /// 对齐 `ScrollScope.scrollBy`：等价于 `dispatchRawDelta`，NaN 时返回 0。
    pub fn scrollBy(&self, pixels: f32) -> f32 {
        self.dispatchRawDelta(pixels)
    }

    /// 计算一次 fling 应消耗的位移（不直接写 offset，由宿主逐帧推进）。
    pub fn calculateFlingDistance(
        &self,
        velocity: f32,
        behavior: &dyn FlingBehavior,
        decay: &dyn DecayAnimationSpec,
    ) -> f32 {
        if !self.canScrollForward() && velocity > 0.0 {
            return 0.0;
        }
        if !self.canScrollBackward() && velocity < 0.0 {
            return 0.0;
        }
        behavior.performFling(velocity, decay)
    }
}

/// KMP `ScrollIndicatorState`：供 Scrollbar 读取滚动范围，对齐
/// `androidx.compose.foundation.ScrollIndicatorState`（value 即 scrollOffset）。
#[derive(Clone, Copy, Debug)]
pub struct ScrollIndicatorState {
    pub scrollOffset: f32,
    pub contentSize: f32,
    pub viewportSize: f32,
}

impl ScrollIndicatorState {
    /// 滑块比例（0..1）；内容未溢出时为 1。
    pub fn fraction(&self) -> f32 {
        let range = (self.contentSize - self.viewportSize).max(0.0);
        if range <= 0.0 {
            0.0
        } else {
            (self.scrollOffset / range).clamp(0.0, 1.0)
        }
    }
}

/// 滚动条几何快照：由 Scrollbar 控件在组合期绘制时写入状态，供事件期命中 / 拖拽用。
///
/// rustmp 无 `LayoutCoordinates`，故几何随 ScrollState 一起 hoist（对齐 KMP 状态提升），
/// 避免 story 用 thread_local 在组合期与事件期之间传快照。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarGeometry {
    /// 视口矩形（x, y, width, height，绝对坐标）。
    pub viewX: f32,
    pub viewY: f32,
    pub viewW: f32,
    pub viewH: f32,
    /// 滚动条厚度。
    pub barWidth: f32,
}

impl ScrollbarGeometry {
    pub fn overPanel(&self, px: f32, py: f32) -> bool {
        px >= self.viewX && px <= self.viewX + self.viewW
            && py >= self.viewY && py <= self.viewY + self.viewH
    }
    pub fn overBar(&self, px: f32, py: f32, vertical: bool) -> bool {
        if vertical {
            px >= self.viewX + self.viewW - self.barWidth
                && px <= self.viewX + self.viewW
                && py >= self.viewY && py <= self.viewY + self.viewH
        } else {
            px >= self.viewX && px <= self.viewX + self.viewW
                && py >= self.viewY + self.viewH - self.barWidth
                && py <= self.viewY + self.viewH
        }
    }
}

/// 对齐 `Scroll.kt` 的 `ScrollState`：封装 `ScrollableState` 并提供 `value` / `maxValue`，
/// 并持有 measure 阶段回填的 `viewportSize` / `contentSize`（KMP 同名 internal 字段）
/// 与 Scrollbar 几何快照。
#[derive(Clone, Copy, Debug)]
pub struct ScrollState {
    inner: ScrollableState,
    viewportSize: MutableState<f32>,
    contentSize: MutableState<f32>,
    geometry: MutableState<Option<ScrollbarGeometry>>,
}

impl ScrollState {
    pub fn new(
        value: MutableState<f32>,
        max_value: MutableState<f32>,
        scrolling: MutableState<bool>,
        last_direction: MutableState<Option<ScrollDirection>>,
    ) -> Self {
        Self {
            inner: ScrollableState::new(value, max_value, scrolling, last_direction),
            viewportSize: mutableStateOf(0.0_f32),
            contentSize: mutableStateOf(0.0_f32),
            geometry: mutableStateOf(None),
        }
    }

    pub fn value(&self) -> f32 {
        self.inner.offset()
    }

    pub fn maxValue(&self) -> f32 {
        self.inner.maxOffset()
    }

    pub fn setMaxValue(&self, value: f32) {
        self.inner.setMaxOffset(value);
    }

    /// measure 阶段回填的可视区尺寸（对齐 KMP `ScrollState.viewportSize`）。
    pub fn viewportSize(&self) -> f32 {
        self.viewportSize.get()
    }

    pub fn setViewportSize(&self, value: f32) {
        self.viewportSize.setIfChanged(value.max(0.0));
        self.recomputeMax();
    }

    /// measure 阶段回填的内容总尺寸（对齐 KMP `ScrollState.contentSize`）。
    pub fn contentSize(&self) -> f32 {
        self.contentSize.get()
    }

    pub fn setContentSize(&self, value: f32) {
        self.contentSize.setIfChanged(value.max(0.0));
        self.recomputeMax();
    }

    /// 由 contentSize - viewportSize 推导 maxValue 并夹紧 value（KMP ScrollNode.measure 语义）。
    fn recomputeMax(&self) {
        let max = (self.contentSize() - self.viewportSize()).max(0.0);
        self.inner.setMaxOffset(max);
    }

    /// 对齐 KMP `ScrollState.scrollIndicatorState`：Scrollbar 的数据源。
    pub fn scrollIndicatorState(&self) -> ScrollIndicatorState {
        ScrollIndicatorState {
            scrollOffset: self.value(),
            contentSize: self.contentSize(),
            viewportSize: self.viewportSize(),
        }
    }

    /// Scrollbar 绘制时写入的几何快照（供事件期命中 / 滚轮域判断）。
    pub fn setGeometry(&self, geometry: Option<ScrollbarGeometry>) {
        self.geometry.setIfChanged(geometry);
    }

    pub fn geometry(&self) -> Option<ScrollbarGeometry> {
        self.geometry.get()
    }

    pub fn canScrollForward(&self) -> bool {
        self.inner.canScrollForward()
    }

    pub fn canScrollBackward(&self) -> bool {
        self.inner.canScrollBackward()
    }

    pub fn dispatchRawDelta(&self, delta: f32) -> f32 {
        self.inner.dispatchRawDelta(delta)
    }

    /// 直接滚动到指定位置，返回实际位移。
    pub fn scrollTo(&self, value: f32) -> f32 {
        if value.is_nan() {
            return 0.0;
        }
        self.inner.dispatchRawDelta(value - self.value())
    }

    pub fn lastScrolledForward(&self) -> bool {
        self.inner.lastScrolledDirection() == Some(ScrollDirection::Forward)
    }

    pub fn lastScrolledBackward(&self) -> bool {
        self.inner.lastScrolledDirection() == Some(ScrollDirection::Backward)
    }

    pub fn isScrollInProgress(&self) -> bool {
        self.inner.isScrollInProgress()
    }

    /// 计算一次 fling 应消耗的位移（不直接写 value，由宿主逐帧推进）。
    pub fn calculateFlingDistance(
        &self,
        velocity: f32,
        behavior: &dyn FlingBehavior,
        decay: &dyn DecayAnimationSpec,
    ) -> f32 {
        self.inner.calculateFlingDistance(velocity, behavior, decay)
    }

    /// 对齐 `SnapFlingBehavior.performFling` 的入口；边界处不产生 approach。
    pub fn calculateSnapFling(
        &self,
        velocity: f32,
        behavior: &dyn SnapFlingBehavior,
        decay: &dyn DecayAnimationSpec,
        provider: &dyn SnapLayoutInfoProvider,
    ) -> SnapFlingResult {
        if !self.canScrollForward() && velocity > 0.0 || !self.canScrollBackward() && velocity < 0.0 {
            return SnapFlingResult { approachDistance: 0.0, snapTarget: 0.0 };
        }
        behavior.performFling(velocity, decay, provider)
    }
}

/// 对齐 KMP `rememberScrollState(initial)`：控件在组合期调用，状态由 `remember`
/// 持有、跨重组存活。UI 显示与交互状态内聚在控件中，无需调用方集中管理。
pub fn rememberScrollState(initial: f32) -> ScrollState {
    remember(|| {
        ScrollState::new(
            mutableStateOf(initial),
            mutableStateOf(0.0_f32),
            mutableStateOf(false),
            mutableStateOf(None),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustmp_runtime::prelude::mutableStateOf;
    use rustmp_runtime::runtime::ComposeContext;

    fn state(max: f32) -> ScrollState {
        ScrollState::new(
            mutableStateOf(0.0),
            mutableStateOf(max),
            mutableStateOf(false),
            mutableStateOf(None),
        )
    }

    #[test]
    fn raw_delta_is_clamped_and_reports_consumed() {
        let _context = ComposeContext::new();
        let scroll = state(100.0);
        assert_eq!(scroll.dispatchRawDelta(40.0), 40.0);
        assert_eq!(scroll.value(), 40.0);
        assert_eq!(scroll.dispatchRawDelta(200.0), 60.0);
        assert_eq!(scroll.value(), 100.0);
        assert_eq!(scroll.dispatchRawDelta(10.0), 0.0);
        assert_eq!(scroll.dispatchRawDelta(f32::NAN), 0.0);
        assert!(scroll.lastScrolledForward());
    }

    #[test]
    fn scroll_backward_and_bounds() {
        let _context = ComposeContext::new();
        let scroll = state(50.0);
        assert_eq!(scroll.scrollTo(30.0), 30.0);
        assert!(scroll.canScrollBackward());
        assert!(scroll.lastScrolledForward());
        assert_eq!(scroll.scrollTo(-10.0), -30.0);
        assert!(scroll.lastScrolledBackward());
        assert!(!scroll.canScrollBackward());
        assert_eq!(scroll.value(), 0.0);
    }

    #[test]
    fn max_value_change_clamps_current_value() {
        let _context = ComposeContext::new();
        let scroll = state(100.0);
        assert_eq!(scroll.dispatchRawDelta(80.0), 80.0);
        scroll.setMaxValue(50.0);
        assert_eq!(scroll.value(), 50.0);
        assert!(!scroll.canScrollForward());
    }

    #[test]
    fn fling_respects_threshold_and_scroll_bounds() {
        let _context = ComposeContext::new();
        let scroll = state(1000.0);
        let decay = ExponentialDecay::default();
        let behavior = DecayFlingBehavior;
        assert_eq!(scroll.calculateFlingDistance(100.0, &behavior, &decay), 0.0);
        assert_eq!(scroll.calculateFlingDistance(1000.0, &behavior, &decay), 500.0);
        assert_eq!(scroll.calculateFlingDistance(-1000.0, &behavior, &decay), 0.0);
        assert_eq!(decay.calculateDuration(1000.0), 2000);
    }

    #[test]
    fn snap_fling_separates_approach_and_snap_phase() {
        struct FixedProvider;
        impl SnapLayoutInfoProvider for FixedProvider {
            fn calculateApproachOffset(&self, _velocity: f32, decay_offset: f32) -> f32 {
                decay_offset.min(80.0)
            }
            fn calculateSnapOffset(&self, _velocity: f32) -> f32 {
                100.0
            }
        }

        let _context = ComposeContext::new();
        let scroll = state(1000.0);
        let decay = ExponentialDecay::default();
        let fast = scroll.calculateSnapFling(800.0, &DefaultSnapFlingBehavior, &decay, &FixedProvider);
        assert_eq!(fast.approachDistance, 80.0);
        assert_eq!(fast.snapTarget, 100.0);

        let slow = scroll.calculateSnapFling(100.0, &DefaultSnapFlingBehavior, &decay, &FixedProvider);
        assert_eq!(slow.approachDistance, 0.0);
        assert_eq!(slow.snapTarget, 100.0);
    }
}
