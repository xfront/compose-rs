//! Compose Foundation 算法层（对齐 `androidx.compose.foundation`）。
//!
//! 移植范围：不依赖平台 UI 的纯数据/状态/算法：
//! - `snap`：SnapPosition / SnapLayoutInfoProvider / calculateFinalOffset
//! - `velocity`：VelocityTracker1D / DifferentialVelocityTracker
//! - `mutator`：MutatePriority / MutatorMutex（同步抢占语义）
//! - `interval`：IntervalList / MutableIntervalList
//! - `pager`：PageSize / PagerSnapDistance / 页面偏移与当前页计算
//! - `pointer`：通用指针路由层（命中测试/拖拽状态机/悬停追踪/右键上下文）
//! - `scroll`：ScrollableState / ScrollState / FlingBehavior / DecayAnimationSpec
//! - `shape`：CornerSize / CornerRadius / RoundRect / Outline / RoundedCornerShape
//! - `border`：BorderStroke 与 border stroke 几何
//! - `modifier`：Modifier 链、padding/size/background/border 与约束算术
//! - `interaction`：InteractionSource 事件模型与 collectIsXxxAsState 同步近似
//! - `lazy_layout`：LazyListLayoutInfo / LazyListItemInfo 的纯计算布局器
//!
//! 状态类统一使用 `mutableStateOf`，副作用统一使用 `effects`，不引入协程抽象。

#![allow(non_snake_case)]

mod border;
mod interaction;
mod interval;
mod layout;
mod lazy_layout;
mod modifier;
mod mutator;
mod pager;
mod pointer;
mod scroll;
mod shape;
mod snap;
mod velocity;

pub use border::{
    borderCommandsFor, borderDrawCommands, calculateBorderGeometry, BorderGeometry, BorderRect,
    BorderStroke, BorderWidth,
};
pub use interaction::{
    collectIsDraggedAsState, collectIsFocusedAsState, collectIsHoveredAsState,
    collectIsPressedAsState, mutableInteractionSourceOf, DragInteraction, DragStart, Focus,
    FocusInteraction, HoverEnter, HoverInteraction, Interaction, InteractionSource,
    MutableInteractionSource, Offset, Press, PressInteraction,
};
pub use interval::{Interval, MutableIntervalList};
pub use layout::{
    measureMainAxis, Arrangement, MainAxisChild, MainAxisMeasureResult,
};
pub use lazy_layout::{
    ItemAlignment, LazyListItemInfo, LazyListLayoutCalculator, LazyListLayoutInfo, LazyListState,
};
pub use modifier::{
    background, border, fillMaxSize, height, measurePadding, padding, paddingAll, resolveModifier,
    size, width, Constraints, CrossAlignment, Modifier, ModifierElement, PaddingValues, PaddedMeasureResult,
    ResolvedModifier, ShapeSpec,
};
pub use mutator::{MutatePriority, MutationInterrupted, MutatorGuard, MutatorMutex};
pub use pager::{
    calculateNewCurrentPage, calculatePagesOffsets, pagerSnapDistanceAtMost, PageInfo, PageOffset,
    PageSize, PagerSnapDistance, PagerSnapDistanceMaxPages, PagerState,
};
pub use pointer::{PointerButton, PointerEvent, PointerRegion, PointerRect, PointerRouter,
    POINTER_DRAG_SLOP};
pub use scroll::{
    rememberScrollState, DecayAnimationSpec, DefaultSnapFlingBehavior, DecayFlingBehavior,
    ExponentialDecay, FlingBehavior, ScrollDirection, ScrollIndicatorState, ScrollState,
    ScrollableState, ScrollbarGeometry, SnapFlingBehavior, SnapFlingResult,
};
pub use shape::{
    circleShape, CornerBasedShape, CornerRadius, CornerSize, LayoutDirection, Outline, RectangleShape,
    RoundRect, RoundedCornerShape, Shape, Size,
};
pub use snap::{
    calculateDistanceToDesiredSnapPosition, calculateDistanceToDesiredSnapPositionWith,
    calculateFinalOffset, FinalSnappingItem, LazyListSnapLayoutInfoProvider,
    PagerSnapLayoutInfoProvider, SnapLayoutInfoProvider, SnapPosition, SnapPositionStrategy,
    MIN_FLING_VELOCITY_DP, NO_DISTANCE,
};
pub use velocity::{DifferentialVelocityTracker, Velocity, VelocityTracker1D};
