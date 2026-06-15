//! `androidx.compose.animation.core` 的 Rust 对应层。
//!
//! 分模块与 Kotlin 文件一一对应：
//! - [`easing`]：`Easing.kt` / `EasingFunctions.kt` / `PathEasing.kt`
//! - [`spline`]：`MonoSpline.kt` / `ArcSpline.kt`
//! - [`vector`]：`AnimationVectors.kt` / `VectorConverters.kt` / `VisibilityThresholds.kt`
//! - [`spring`]：`SpringSimulation.kt` / `SpringEstimation.kt`
//! - [`spec`]：`AnimationSpec.kt` / `VectorizedAnimationSpec.kt` / `FloatAnimationSpec.kt`
//! - [`decay`]：`DecayAnimationSpec.kt` / `FloatDecayAnimationSpec.kt`
//! - [`animation`]：`BaseKeyframesAnimation.kt` 一族（含 `FloatAnimation`）
//! - [`animatable`]：`Animatable.kt` / `AnimationState.kt`
//! - [`deferred`]：`DeferredTargetAnimation.kt`
//! - [`infinite`]：`InfiniteTransition.kt`
//! - [`transition`]：`Transition.kt`
//! - [`animate_as_state`]：`AnimateAsState.kt`
//!
//! 另外，`androidx.compose.ui` 的 `Alignment` / `TransformOrigin` / `LayoutDirection` 在本工程
//! 没有对应模块，统一收进 [`geometry`]，供动画组合层（`enter_exit`）使用。

pub mod easing;
pub mod animation;
pub mod animatable;
pub mod animate_as_state;
pub mod decay;
pub mod deferred;
pub mod frame_clock;
pub mod seekable;
pub mod float;
pub mod geometry;
pub mod infinite;
pub mod spline;
pub mod spring;
pub mod vector;
pub mod vectorized;
pub mod transition;
mod spec;

pub use easing::{
    EASE, EASE_IN, EASE_IN_BOUNCE, EASE_IN_CIRC, EASE_IN_CUBIC, EASE_IN_ELASTIC, EASE_IN_EXPO,
    EASE_IN_OUT, EASE_IN_OUT_BOUNCE, EASE_IN_OUT_CIRC, EASE_IN_OUT_CUBIC, EASE_IN_OUT_ELASTIC,
    EASE_IN_OUT_EXPO, EASE_IN_OUT_QUAD, EASE_IN_OUT_QUART, EASE_IN_OUT_QUINT, EASE_IN_OUT_SINE,
    EASE_IN_QUAD, EASE_IN_QUART, EASE_IN_QUINT, EASE_IN_SINE, EASE_OUT, EASE_OUT_BOUNCE,
    EASE_OUT_CIRC, EASE_OUT_CUBIC, EASE_OUT_ELASTIC, EASE_OUT_EXPO, EASE_OUT_QUAD, EASE_OUT_QUART,
    EASE_OUT_QUINT, EASE_OUT_SINE, FAST_OUT_LINEAR_IN_EASING, FAST_OUT_SLOW_IN_EASING,
    LINEAR_EASING, LINEAR_OUT_SLOW_IN_EASING,
};
pub use easing::{BounceMode, Easing, ElasticMode, Path, PathEasing, PathSegment};
pub use geometry::{
    Alignment, AlignmentHorizontal, AlignmentVertical, Dp, DpOffset, Density, IntOffset, IntSize,
    LayoutDirection, Rect, TransformOrigin,
};
pub use geometry::{Offset, Size};
pub use vector::{
    twoWayConverter, lerp, AnimationVector, AnimationVectorOf, ConverterFn, TwoWayConverter,
    COLOR_VISIBILITY_THRESHOLD, DP_VISIBILITY_THRESHOLD, FLOAT_VISIBILITY_THRESHOLD,
    INT_VISIBILITY_THRESHOLD, MAX_VECTOR_DIMS, PX_VISIBILITY_THRESHOLD,
};
pub use vector::{
    ColorVectorConverter, DpVectorConverter, FloatVectorConverter, IntOffsetVectorConverter,
    IntSizeVectorConverter, IntVectorConverter, OffsetVectorConverter, RectVectorConverter,
    SizeVectorConverter,
};
pub use vector::{AnimationVector1D, AnimationVector2D, AnimationVector3D, AnimationVector4D};
pub use vector::{DpOffsetVectorConverter};
pub use spline::{hermiteDifferential, hermiteInterpolate, ArcMode, ArcSpline, MonoSpline};
pub use spline::{ARC_ABOVE, ARC_BELOW, ARC_LINEAR};
pub use spring::{
    estimateAnimationDurationMillis, estimateAnimationDurationMillisF64,
    estimateAnimationDurationMillisWithMass, estimateAnimationDurationNanos, Motion,
    SpringSimulation, MILLIS_TO_NANOS, MAX_LONG_MILLIS, SECONDS_TO_MILLIS, SECONDS_TO_NANOS,
};
pub use float::{
    FloatAnimationSpec, FloatAnimationSpecKind, FloatAnimations, FloatSpringSpec, FloatTweenSpec,
    DEFAULT_DISPLACEMENT_THRESHOLD,
};
pub use spec::{
    arc, arcAbove, arcLinear, delayed, infiniteRepeatable, interruptionAware, keyframes, repeatable,
    snap, spring, springDefaults, tween, tweenDefaults, vectorizedFloat, AnimationSpec, ArcAnimationSpec,
    InterruptionAwareAnimationSpec, KeyframeEntity, KeyframesSpec, KeyframesSpecConfig,
    KeyframesWithSplineSpec, RepeatMode, RepeatableSpec, SnapSpec, Spring, SpringSpec, StartDelayAnimationSpec,
    StartOffset, StartOffsetType, TweenSpec, DAMPING_RATIO_HIGH_BOUNCY, DAMPING_RATIO_LOW_BOUNCY,
    DAMPING_RATIO_MEDIUM_BOUNCY, DAMPING_RATIO_NO_BOUNCY, DEFAULT_DURATION_MILLIS, STIFFNESS_HIGH,
    STIFFNESS_LOW, STIFFNESS_MEDIUM, STIFFNESS_MEDIUM_LOW, STIFFNESS_VERY_LOW,
};
pub use vectorized::{
    clampPlayTimeMillis, clampPlayTimeNanos, vectorized, StartDelayVectorizedAnimationSpec,
    VectorizedAnimationSpec, VectorizedFloatAnimationSpec, VectorizedInfiniteRepeatableSpec,
    VectorizedKeyframe, VectorizedKeyframesSpec, VectorizedMonoSplineKeyframesSpec,
    VectorizedRepeatableSpec, VectorizedSnapSpec, VectorizedSpecRef, VectorizedSpringSpec,
    VectorizedTweenSpec,
};
pub use decay::{
    exponentialDecay, exponentialDecayDefaults, generateDecayAnimationSpec, vectorizedDecay,
    DecayAnimationSpec, FloatDecayAnimationSpec, FloatExponentialDecaySpec, VectorizedDecaySpecRef,
    VectorizedDecayAnimationSpec, VectorizedFloatDecaySpec, DEFAULT_DECAY_ABS_VELOCITY_THRESHOLD,
    DEFAULT_FRICTION_MULTIPLIER, EXPONENTIAL_DECAY_FRICTION,
};
pub use animation::{
    Animation, AnimationRef, ConverterRef, DecayAnimation, TargetBasedAnimation,
    UNSPECIFIED_TIME, createAnimation, decayAnimationOfFloat, identityConverter,
};
pub use animatable::{
    durationScale, endBlock, frameBlock, setDurationScale, AnimationEndReason, AnimationResult,
    AnimationScope, AnimationState, Animatable, EndBlock, FrameBlock,
};
pub use deferred::DeferredTargetAnimation;
pub use frame_clock::{DefaultFrameClock, FrameClock, ManualFrameClock};
pub use seekable::SeekableTransitionState;
pub use infinite::{
    rememberInfiniteTransition, rememberInfiniteTransitionDefault, InfiniteAnimationNode,
    InfiniteTransition, TransitionAnimationState as InfiniteAnimationState,
};
pub use transition::{
    rememberDeferredMutableTransition, rememberDeferredTransition, rememberMutableTransition,
    rememberTransition, transitionOf, updateTransition, DeferredAnimation, MutableTransitionState,
    Segment, Transition, TransitionAnimationNode, TransitionAnimationState, TransitionNode,
    TransitionState,
};
pub use animate_as_state::{
    animateColorAsState, animateColorAsStateWith, animateDpOffsetAsState,
    animateDpOffsetAsStateWith, animateDpAsState, animateDpAsStateWith, animateFloatAsState,
    animateFloatAsStateLabeled, animateFloatAsStateWith, animateIntAsState, animateIntAsStateWith,
    animateIntOffsetAsState, animateIntOffsetAsStateWith, animateIntSizeAsState,
    animateIntSizeAsStateWith, animateOffsetAsState, animateOffsetAsStateWith, animateRectAsState,
    animateRectAsStateWith, animateSizeAsState, animateSizeAsStateWith, animateValueAsState,
    defaultSpringFor, defaultVisibilityThresholdOf, AnimateAsState, FinishedListener,
};
