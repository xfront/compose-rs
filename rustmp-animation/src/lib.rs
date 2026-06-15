//! rustmp-animation：对齐 `androidx.compose.animation`（`animation.core` + `animation`）。
//!
//! 分层与 Kotlin 一致：
//! - [`core`]：`androidx.compose.animation.core`，纯算法 + 规格 + 可动画状态机，
//!   不依赖渲染层；可单独使用（例如测试里手动推进帧）。
//! - [`driver`]：帧驱动入口，替代 Kotlin 的 `MonotonicFrameClock` + 协程。
//!   采用「调用方按帧推进」模型：渲染循环每帧调用一次 [`driver::animationFrame`]。
//! - 顶层组合动画（`AnimatedVisibility` / `Crossfade` / `AnimatedContent` …）在
//!   [`prelude`] 中一并导出。
//!
//! 命名沿用工程约定：对外类型 UpperCamelCase、方法/字段 lowerCamelCase、
//! 常量 UPPER_SNAKE_CASE、组合函数保留 PascalCase。

// 对外 API 采用 Java 命名：类型 UpperCamelCase，方法/函数/字段 lowerCamelCase，常量 UPPER_SNAKE_CASE。
#![allow(non_snake_case)]

pub use rustmp_foundation as foundation;
pub use rustmp_runtime as runtime;

pub mod core;
pub mod driver;
pub mod animated_content;
pub mod animated_visibility;
pub mod bounds;
pub mod crossfade;
pub mod enter_exit;
pub mod fling;
pub mod shared_transition;

mod slots;

pub mod prelude {
    //! 动画层的统一引用面。

    pub use crate::core::{
        EASE, EASE_IN, EASE_IN_BOUNCE, EASE_IN_CIRC, EASE_IN_CUBIC, EASE_IN_ELASTIC, EASE_IN_EXPO,
        EASE_IN_OUT, EASE_IN_OUT_BOUNCE, EASE_IN_OUT_CIRC, EASE_IN_OUT_CUBIC, EASE_IN_OUT_ELASTIC,
        EASE_IN_OUT_EXPO, EASE_IN_OUT_QUAD, EASE_IN_OUT_QUART, EASE_IN_OUT_QUINT, EASE_IN_OUT_SINE,
        EASE_IN_QUAD, EASE_IN_QUART, EASE_IN_QUINT, EASE_IN_SINE, EASE_OUT, EASE_OUT_BOUNCE,
        EASE_OUT_CIRC, EASE_OUT_CUBIC, EASE_OUT_ELASTIC, EASE_OUT_EXPO, EASE_OUT_QUAD,
        EASE_OUT_QUART, EASE_OUT_QUINT, EASE_OUT_SINE, FAST_OUT_LINEAR_IN_EASING,
        FAST_OUT_SLOW_IN_EASING, LINEAR_EASING, LINEAR_OUT_SLOW_IN_EASING,
    };
    pub use crate::core::{
        exponentialDecay, exponentialDecayDefaults, generateDecayAnimationSpec, vectorizedDecay,
        DecayAnimationSpec, FloatDecayAnimationSpec, FloatExponentialDecaySpec,
        VectorizedDecayAnimationSpec, VectorizedDecaySpecRef, VectorizedFloatDecaySpec,
        DEFAULT_DECAY_ABS_VELOCITY_THRESHOLD, DEFAULT_FRICTION_MULTIPLIER,
        EXPONENTIAL_DECAY_FRICTION,
    };
    pub use crate::core::{
        BounceMode, Density, Dp, DpOffset, Easing, ElasticMode, IntOffset, IntSize, Offset, Path,
        PathEasing, PathSegment, Rect, Size,
    };
    pub use crate::core::{
        Alignment, AlignmentHorizontal, AlignmentVertical, LayoutDirection, TransformOrigin,
    };
    pub use crate::enter_exit::{
        alphaByState, alphaTransitionSpec, animateEnterExit, animateEnterExitWithState,
        colorConverter, defaultAlphaSpring,
        defaultColorAnimationSpec, defaultOffsetAnimationSpec, defaultScaleSpring,
        defaultSizeAnimationSpec, expandHorizontally, expandHorizontallyDefaults, expandIn,
        expandInDefaults, expandVertically, expandVerticallyDefaults, fadeIn, fadeInDefaults,
        fadeOut, fadeOutDefaults, floatConverter, intOffsetConverter, intOffsetZero, intSizeConverter,
        intSizeZero, neutralChangeSize, neutralSlideOffset, scaleByState, scaleIn, scaleInDefaults,
        scaleOut, scaleOutDefaults, scaleTransitionSpec, shrinkHorizontally,
        shrinkHorizontallyDefaults, shrinkOut, shrinkOutDefaults, shrinkVertically,
        shrinkVerticallyDefaults, slideIn, slideInHorizontally, slideInHorizontallyDefaults,
        slideInVertically, slideInVerticallyDefaults, slideOut, slideOutHorizontally,
        slideOutHorizontallyDefaults, slideOutVertically, slideOutVerticallyDefaults, slideSpec,
        slideTargetValueByState, targetOffsetByState, transformOriginByState,
        transformOriginConverter, transformOriginWhenVisible, TRANSPARENT,
        BLACK_HALF, ChangeSizeConfig, EnterExitHandle, EnterExitModifierState, EnterExitState,
        EnterExitTransitionConfig, EnterExitTransitionTracker, EnterExitTransform, EnterTransition,
        ExitTransition, FadeConfig, ScaleConfig, SlideConfig, TransformOriginVectorConverter,
        VeilConfig, veilColorByState, veilOut, veilOutDefaults, veilTransitionSpec,
        updateEnterExitModifierState, unveilIn, unveilInDefaults,
    };
    pub use crate::core::{
        AnimationVector, AnimationVector1D, AnimationVector2D, AnimationVector3D,
        AnimationVector4D, AnimationVectorOf, ColorVectorConverter, ConverterFn, DpVectorConverter,
        FloatVectorConverter, IntOffsetVectorConverter, IntSizeVectorConverter, IntVectorConverter,
        OffsetVectorConverter, RectVectorConverter, SizeVectorConverter, TwoWayConverter,
    };
    pub use crate::core::{
        COLOR_VISIBILITY_THRESHOLD, DP_VISIBILITY_THRESHOLD, FLOAT_VISIBILITY_THRESHOLD,
        INT_VISIBILITY_THRESHOLD, MAX_VECTOR_DIMS, PX_VISIBILITY_THRESHOLD,
    };
    pub use crate::core::{
        arc, arcAbove, arcLinear, delayed, infiniteRepeatable, interruptionAware, keyframes,
        repeatable, snap, spring, springDefaults, tween, tweenDefaults, vectorizedFloat,
        AnimationSpec, ArcAnimationSpec, InterruptionAwareAnimationSpec, KeyframeEntity,
        KeyframesSpec, KeyframesSpecConfig, KeyframesWithSplineSpec, RepeatMode, RepeatableSpec,
        SnapSpec, Spring, SpringSpec, StartDelayAnimationSpec, StartOffset, StartOffsetType, TweenSpec,
        DAMPING_RATIO_HIGH_BOUNCY, DAMPING_RATIO_LOW_BOUNCY, DAMPING_RATIO_MEDIUM_BOUNCY,
        DAMPING_RATIO_NO_BOUNCY, DEFAULT_DURATION_MILLIS, STIFFNESS_HIGH, STIFFNESS_LOW,
        STIFFNESS_MEDIUM, STIFFNESS_MEDIUM_LOW, STIFFNESS_VERY_LOW,
    };
    pub use crate::core::{
        clampPlayTimeMillis, clampPlayTimeNanos, vectorized, StartDelayVectorizedAnimationSpec,
        VectorizedAnimationSpec, VectorizedFloatAnimationSpec, VectorizedInfiniteRepeatableSpec,
        VectorizedKeyframe, VectorizedKeyframesSpec, VectorizedMonoSplineKeyframesSpec,
        VectorizedRepeatableSpec, VectorizedSnapSpec, VectorizedSpecRef, VectorizedSpringSpec,
        VectorizedTweenSpec,
    };
    pub use crate::core::{
        hermiteDifferential, hermiteInterpolate, ArcMode, ArcSpline, MonoSpline, ARC_ABOVE,
        ARC_BELOW, ARC_LINEAR,
    };
    pub use crate::core::{
        estimateAnimationDurationMillis, estimateAnimationDurationMillisF64,
        estimateAnimationDurationMillisWithMass, estimateAnimationDurationNanos, Motion,
        SpringSimulation, MAX_LONG_MILLIS, MILLIS_TO_NANOS, SECONDS_TO_MILLIS, SECONDS_TO_NANOS,
    };
    pub use crate::core::{
        FloatAnimationSpec, FloatAnimationSpecKind, FloatAnimations, FloatSpringSpec, FloatTweenSpec,
        DEFAULT_DISPLACEMENT_THRESHOLD,
    };
    pub use crate::core::{
        Animation, AnimationRef, ConverterRef, DecayAnimation, TargetBasedAnimation, UNSPECIFIED_TIME,
        createAnimation, decayAnimationOfFloat, identityConverter,
    };
    pub use crate::core::{
        durationScale, endBlock, frameBlock, setDurationScale, AnimationEndReason, AnimationResult,
        AnimationScope, AnimationState, Animatable, EndBlock, FrameBlock,
        DefaultFrameClock, FrameClock, ManualFrameClock, SeekableTransitionState,
    };
    pub use crate::core::{
        lerp, twoWayConverter, DeferredTargetAnimation,
    };
    pub use crate::core::{
        rememberInfiniteTransition, rememberInfiniteTransitionDefault, InfiniteAnimationNode,
        InfiniteAnimationState, InfiniteTransition,
    };
    pub use crate::core::{
        rememberDeferredMutableTransition, rememberDeferredTransition, rememberMutableTransition,
        rememberTransition, transitionOf, updateTransition, DeferredAnimation,
        MutableTransitionState, Segment, Transition, TransitionAnimationNode,
        TransitionAnimationState, TransitionNode, TransitionState,
    };
    pub use crate::core::{
        animateColorAsState, animateColorAsStateWith, animateDpAsState, animateDpAsStateWith,
        animateDpOffsetAsState, animateDpOffsetAsStateWith, animateFloatAsState,
        animateFloatAsStateLabeled, animateFloatAsStateWith, animateIntAsState,
        animateIntAsStateWith, animateIntOffsetAsState, animateIntOffsetAsStateWith,
        animateIntSizeAsState, animateIntSizeAsStateWith, animateOffsetAsState,
        animateOffsetAsStateWith, animateRectAsState, animateRectAsStateWith, animateSizeAsState,
        animateSizeAsStateWith, animateValueAsState, defaultSpringFor,
        defaultVisibilityThresholdOf, AnimateAsState, FinishedListener,
    };
    pub use crate::crossfade::{
        Crossfade, CrossfadeDefaults, CrossfadeEntry, CrossfadeWithKey, TransitionCrossfade,
    };
    pub use crate::animated_content::{
        defaultContentKey, defaultTransitionSpec, togetherWith, AnimatedContent,
        AnimatedContentDefaults, AnimatedContentEntry, AnimatedContentImpl,
        AnimatedContentScope, AnimatedContentTransitionScope, ContentTransform, DeferredAnimatedContent,
        SizeAnimation, SizeTransform, SlideDirection, TransitionAnimatedContent,
        TransitionAnimatedContentWith, AnimatedContentWith,
    };
    pub use crate::animated_visibility::{
        defaultShouldDisposeBlock, exitFinishedOf, identityVisible, targetEnterExit,
        AnimatedEnterExitImpl, AnimatedEnterExitImplKeyed, AnimatedVisibility, AnimatedVisibilityDefaults,
        AnimatedVisibilityImpl, AnimatedVisibilityOf, AnimatedVisibilityOfDefaults,
        AnimatedVisibilityScope, ColumnAnimatedVisibility, ColumnAnimatedVisibilityDefaults,
        DeferredAnimatedVisibility, RowAnimatedVisibility, RowAnimatedVisibilityDefaults,
        TransitionAnimatedVisibility,
    };
    pub use crate::bounds::{
        animateBounds, animateBoundsAsState, animateContentSize, animateContentSizeWith,
        defaultBoundsAnimationSpec, defaultBoundsTransform, defaultContentSizeSpec,
        intSizeVisibilityThreshold, isSpecifiedOffset, isSpecifiedSize, rectConverter,
        rectVisibilityThreshold, unspecifiedOffset, unspecifiedSize, AnimateContentSize,
        BoundsAnimation, BoundsTransform, SizeFinishedListener,
    };
    pub use crate::driver::{
        advanceFrames, animationFrame, cancelAnimationFrame, currentFrameTimeNanos,
        onAnimationFrame, AnimationHandle, NANOSECONDS_PER_FRAME,
    };
    pub use crate::fling::{
        splineBasedDecay, FlingCalculator, FlingInfo, FlingResult,
        SplineBasedFloatDecayAnimationSpec, PLATFORM_FLING_SCROLL_FRICTION,
    };
    pub use crate::shared_transition::{
        sharedContentKeyOf, sharedTransitionScopeOf, DeferredTransitionBehavior,
        PlaceholderSize, ResizeMode, SharedContentConfig, SharedContentState,
        SharedElementHandle, SharedElementOptions, SharedTransitionDefaults,
        SharedTransitionLayout, SharedTransitionScope, SharedTransitionScopeWith,
    };
}
