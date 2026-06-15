//! 对齐 `androidx.compose.animation.EnterExitTransition.kt`。
//!
//! Kotlin 侧这一层产出的是 `Modifier`（`graphicsLayer` + `LayoutModifierNode` + `DrawModifierNode`），
//! 而本工程目前没有 Layout / graphicsLayer / draw-modifier 体系（`rustmp-ui` 直接下发 `DrawCmd`）。
//! 因此这里把「产出 Modifier」改写为「产出属性」：
//! - [`animateEnterExit`] 在组合期建好 alpha / scale / transformOrigin / size / offset / slide /
//!   veil 七路延迟动画槽位（对应 `createEnterExitModifier` 里的 `createDeferredAnimation`）；
//! - [`EnterExitHandle::transform`] 在拿到内容尺寸后产出 [`EnterExitTransform`]，由 UI 层消费；
//! - Kotlin 在 `MeasureScope.measure` 内用 lookahead constraints 求 `target`，这里由调用方把
//!   上一次测量得到的 `fullSize` 传进来（近似点，见各函数注释）。
//!
//! 有意未移植的部分：
//! - `SharedMutableTransformState`（shared element 的速度交接 `*HandoffValue`）与
//!   `ModifierLocalSharedMutableTransformState`：`forcedInitialValue` / `forcedInitialVelocity`
//!   一律传 `None`；
//! - `TransitionEffect` / `effectsMap`（仅供 `AnimatedContent` 的 `ContentScale` 使用，Kotlin 内部
//!   可见），本层不落；
//! - `lookaheadSize` / `lookaheadConstraints`（predictive back）。

use std::rc::Rc;

use rustmp_foundation::Constraints;
use rustmp_runtime::prelude::{mutableStateOf, rememberWithKeys};
use rustmp_runtime::runtime::{Color, MutableState};

use crate::core::{spring, AnimationSpec, DAMPING_RATIO_NO_BOUNCY, STIFFNESS_MEDIUM_LOW};
use crate::core::geometry::{
    Alignment, AlignmentHorizontal, AlignmentVertical, IntOffset, IntSize, LayoutDirection,
    TransformOrigin,
};
use crate::core::transition::{DeferredAnimation, Segment, Transition};
use crate::core::vector::{
    AnimationVector, AnimationVector2D, ColorVectorConverter, FloatVectorConverter,
    IntOffsetVectorConverter, IntSizeVectorConverter, TwoWayConverter,
};
use crate::core::ConverterRef;

/// 退出/进入的三段状态，对齐 `AnimatedVisibility.kt` 的 `enum class EnterExitState`。
///
/// Kotlin 把它定义在 `AnimatedVisibility.kt`，但真正的使用者是 enter/exit 机制本身，
/// 因此这里就近定义，`animated_visibility` 再原样导出。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EnterExitState {
    /// 自定义进入动画的起始态。
    #[default]
    PreEnter,
    /// 进入动画的目标态，同时也是退出动画的起始态。
    Visible,
    /// 自定义退出动画的目标态。
    PostExit,
}

/// 零 veil（`Color.Transparent`）。
pub const TRANSPARENT: Color = [0.0, 0.0, 0.0, 0.0];

/// 纯黑半透明（`Color.Black.copy(alpha = 0.5f)`），veil 的默认色。
pub const BLACK_HALF: Color = [0.0, 0.0, 0.0, 0.5];

/// 零偏移，对齐 `IntOffset.Zero`。
pub fn intOffsetZero() -> IntOffset {
    IntOffset::new(0, 0)
}

/// 零尺寸，对齐 `IntSize(0, 0)`。
pub fn intSizeZero() -> IntSize {
    IntSize::new(0, 0)
}

/// 对齐 `DefaultAlphaSpring`。
pub fn defaultAlphaSpring() -> AnimationSpec<f32> {
    spring(DAMPING_RATIO_NO_BOUNCY, STIFFNESS_MEDIUM_LOW, None)
}

/// 对齐 `DefaultScaleSpring`：0.2% 阈值可避免接近目标时的视觉跳变。
pub fn defaultScaleSpring() -> AnimationSpec<f32> {
    spring(
        DAMPING_RATIO_NO_BOUNCY,
        STIFFNESS_MEDIUM_LOW,
        Some(0.002),
    )
}

/// 对齐 `DefaultColorAnimationSpec`。
pub fn defaultColorAnimationSpec() -> AnimationSpec<Color> {
    spring(DAMPING_RATIO_NO_BOUNCY, STIFFNESS_MEDIUM_LOW, None)
}

/// 对齐 `DefaultOffsetAnimationSpec`（`IntOffset.VisibilityThreshold == IntOffset(1, 1)`）。
pub fn defaultOffsetAnimationSpec() -> AnimationSpec<IntOffset> {
    spring(
        DAMPING_RATIO_NO_BOUNCY,
        STIFFNESS_MEDIUM_LOW,
        Some(IntOffset::new(1, 1)),
    )
}

/// 对齐 `DefaultSizeAnimationSpec`（`IntSize.VisibilityThreshold == IntSize(1, 1)`）。
pub fn defaultSizeAnimationSpec() -> AnimationSpec<IntSize> {
    spring(
        DAMPING_RATIO_NO_BOUNCY,
        STIFFNESS_MEDIUM_LOW,
        Some(IntSize::new(1, 1)),
    )
}

/// `TransformOrigin` 的向量转换器，对齐 `TransformOriginVectorConverter`。
#[derive(Clone, Copy, Debug, Default)]
pub struct TransformOriginVectorConverter;

impl TwoWayConverter<TransformOrigin> for TransformOriginVectorConverter {
    fn convertToVector(&self, value: &TransformOrigin) -> AnimationVector {
        AnimationVector2D(value.pivotFractionX, value.pivotFractionY)
    }

    fn convertFromVector(&self, vector: &AnimationVector) -> TransformOrigin {
        TransformOrigin::new(vector.v1(), vector.v2())
    }
}

/// `Float.VectorConverter`。
pub fn floatConverter() -> ConverterRef<f32> {
    Rc::new(FloatVectorConverter)
}

/// `IntOffset.VectorConverter`。
pub fn intOffsetConverter() -> ConverterRef<IntOffset> {
    Rc::new(IntOffsetVectorConverter)
}

/// `IntSize.VectorConverter`。
pub fn intSizeConverter() -> ConverterRef<IntSize> {
    Rc::new(IntSizeVectorConverter)
}

/// `Color.VectorConverter`。
pub fn colorConverter() -> ConverterRef<Color> {
    Rc::new(ColorVectorConverter)
}

/// `TransformOrigin.VectorConverter`。
pub fn transformOriginConverter() -> ConverterRef<TransformOrigin> {
    Rc::new(TransformOriginVectorConverter)
}

/// 淡入淡出配置，对齐 `FadeConfig`。
///
/// `alpha` 对进入动画是初始值，对退出动画是目标值。
#[derive(Clone, Debug, PartialEq)]
pub struct FadeConfig {
    pub alpha: f32,
    pub animationSpec: AnimationSpec<f32>,
}

/// 滑动配置，对齐 `SlideConfig`。
#[derive(Clone)]
pub struct SlideConfig {
    /// 由内容完整尺寸算出滑动偏移。
    pub slideOffset: Rc<dyn Fn(IntSize) -> IntOffset>,
    pub animationSpec: AnimationSpec<IntOffset>,
}

impl PartialEq for SlideConfig {
    fn eq(&self, other: &Self) -> bool {
        // 对齐 Kotlin：`slideOffset === other.slideOffset`（比引用）。
        Rc::ptr_eq(&self.slideOffset, &other.slideOffset) && self.animationSpec == other.animationSpec
    }
}

impl std::fmt::Debug for SlideConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlideConfig")
            .field("animationSpec", &self.animationSpec)
            .finish_non_exhaustive()
    }
}

/// 尺寸变化（expand/shrink）配置，对齐 `ChangeSizeConfig`。
#[derive(Clone)]
pub struct ChangeSizeConfig {
    pub alignment: Alignment,
    /// 进入动画的初始尺寸 / 退出动画的目标尺寸；Kotlin 默认 `{ IntSize(0, 0) }`。
    pub size: Rc<dyn Fn(IntSize) -> IntSize>,
    pub animationSpec: AnimationSpec<IntSize>,
    /// 为 `true` 时超出动画边界的内容被裁剪。
    pub clip: bool,
}

impl PartialEq for ChangeSizeConfig {
    fn eq(&self, other: &Self) -> bool {
        // 对齐 Kotlin：`size === other.size`（比引用）。
        Rc::ptr_eq(&self.size, &other.size)
            && self.alignment == other.alignment
            && self.animationSpec == other.animationSpec
            && self.clip == other.clip
    }
}

impl std::fmt::Debug for ChangeSizeConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChangeSizeConfig")
            .field("alignment", &self.alignment)
            .field("animationSpec", &self.animationSpec)
            .field("clip", &self.clip)
            .finish_non_exhaustive()
    }
}

/// 缩放配置，对齐 `ScaleConfig`。
#[derive(Clone, Debug, PartialEq)]
pub struct ScaleConfig {
    pub scale: f32,
    pub transformOrigin: TransformOrigin,
    pub animationSpec: AnimationSpec<f32>,
}

/// 面纱（颜色遮罩）配置，对齐 `VeilConfig`。
#[derive(Clone, Debug, PartialEq)]
pub struct VeilConfig {
    pub initialColor: Color,
    pub targetColor: Color,
    pub animationSpec: AnimationSpec<Color>,
    /// 为 `true` 时遮罩匹配父容器尺寸，独立于其它变换。
    pub matchParentSize: bool,
}

/// 一个 enter 或 exit 的全部效果配置，对齐 `EnterExitTransitionConfig`。
#[derive(Clone, Debug, PartialEq)]
pub struct EnterExitTransitionConfig {
    pub fade: Option<FadeConfig>,
    pub slide: Option<SlideConfig>,
    pub changeSize: Option<ChangeSizeConfig>,
    pub scale: Option<ScaleConfig>,
    pub veil: Option<VeilConfig>,
    /// 对齐 Kotlin internal 的 `hold`：`ExitTransition.KeepUntilTransitionsFinished` 使用。
    pub hold: bool,
}

impl Default for EnterExitTransitionConfig {
    fn default() -> Self {
        Self {
            fade: None,
            slide: None,
            changeSize: None,
            scale: None,
            veil: None,
            hold: false,
        }
    }
}

impl EnterExitTransitionConfig {
    /// 是否为空配置（等价于 `None`）。
    pub fn isEmpty(&self) -> bool {
        self.fade.is_none()
            && self.slide.is_none()
            && self.changeSize.is_none()
            && self.scale.is_none()
            && self.veil.is_none()
            && !self.hold
    }

    /// 对齐 `plus` 的合并规则：后者覆盖前者的同类效果；`hold` 取或。
    fn merged(&self, other: &Self) -> Self {
        Self {
            fade: other.fade.clone().or_else(|| self.fade.clone()),
            slide: other.slide.clone().or_else(|| self.slide.clone()),
            changeSize: other.changeSize.clone().or_else(|| self.changeSize.clone()),
            scale: other.scale.clone().or_else(|| self.scale.clone()),
            veil: other.veil.clone().or_else(|| self.veil.clone()),
            hold: other.hold || self.hold,
        }
    }
}

/// 进入动画，对齐 `EnterTransition`。
///
/// Kotlin 是 `sealed class`，唯一内容物就是 `config`；这里用薄结构体等价。
#[derive(Clone, Debug, PartialEq)]
pub struct EnterTransition {
    pub config: EnterExitTransitionConfig,
}

impl EnterTransition {
    /// 对齐 `EnterTransition.None`：不做任何内置进入效果。
    pub fn none() -> Self {
        Self {
            config: EnterExitTransitionConfig::default(),
        }
    }

    /// 是否为 `None`。
    pub fn isNone(&self) -> bool {
        self.config.isEmpty()
    }

    /// 对齐 `EnterTransition.plus(enter)`。
    pub fn plus(&self, other: &EnterTransition) -> EnterTransition {
        if self.isNone() {
            return other.clone();
        }
        if other.isNone() {
            return self.clone();
        }
        EnterTransition {
            config: self.config.merged(&other.config),
        }
    }
}

impl std::ops::Add for EnterTransition {
    type Output = EnterTransition;

    fn add(self, rhs: Self) -> Self {
        EnterTransition::plus(&self, &rhs)
    }
}

/// 退出动画，对齐 `ExitTransition`。
#[derive(Clone, Debug, PartialEq)]
pub struct ExitTransition {
    pub config: EnterExitTransitionConfig,
}

impl ExitTransition {
    /// 对齐 `ExitTransition.None`。
    pub fn none() -> Self {
        Self {
            config: EnterExitTransitionConfig::default(),
        }
    }

    /// 是否为 `None`（`KeepUntilTransitionsFinished` 不算 `None`）。
    pub fn isNone(&self) -> bool {
        self.config.fade.is_none()
            && self.config.slide.is_none()
            && self.config.changeSize.is_none()
            && self.config.scale.is_none()
            && self.config.veil.is_none()
            && !self.config.hold
    }

    /// 对齐 `ExitTransition.KeepUntilTransitionsFinished`：内容保留到其它过渡结束。
    pub fn keepUntilTransitionsFinished() -> Self {
        Self {
            config: EnterExitTransitionConfig {
                hold: true,
                ..Default::default()
            },
        }
    }

    /// 是否要求保留内容。
    pub fn isHold(&self) -> bool {
        self.config.hold
    }

    /// 对齐 `ExitTransition.plus(exit)`。
    pub fn plus(&self, other: &ExitTransition) -> ExitTransition {
        if self.isNone() {
            return other.clone();
        }
        if other.isNone() {
            return self.clone();
        }
        ExitTransition {
            config: self.config.merged(&other.config),
        }
    }
}

impl std::ops::Add for ExitTransition {
    type Output = ExitTransition;

    fn add(self, rhs: Self) -> Self {
        ExitTransition::plus(&self, &rhs)
    }
}

/// 对齐 `fadeIn(animationSpec, initialAlpha)`。
pub fn fadeIn(
    animationSpec: AnimationSpec<f32>,
    initialAlpha: f32,
) -> EnterTransition {
    EnterTransition {
        config: EnterExitTransitionConfig {
            fade: Some(FadeConfig {
                alpha: initialAlpha,
                animationSpec,
            }),
            ..Default::default()
        },
    }
}

/// 默认参数的 `fadeIn()`。
pub fn fadeInDefaults() -> EnterTransition {
    fadeIn(defaultAlphaSpring(), 0.0)
}

/// 对齐 `fadeOut(animationSpec, targetAlpha)`。
pub fn fadeOut(
    animationSpec: AnimationSpec<f32>,
    targetAlpha: f32,
) -> ExitTransition {
    ExitTransition {
        config: EnterExitTransitionConfig {
            fade: Some(FadeConfig {
                alpha: targetAlpha,
                animationSpec,
            }),
            ..Default::default()
        },
    }
}

/// 默认参数的 `fadeOut()`。
pub fn fadeOutDefaults() -> ExitTransition {
    fadeOut(defaultAlphaSpring(), 0.0)
}

/// 对齐 `slideIn(animationSpec, initialOffset)`。
pub fn slideIn<F>(animationSpec: AnimationSpec<IntOffset>, initialOffset: F) -> EnterTransition
where
    F: Fn(IntSize) -> IntOffset + 'static,
{
    EnterTransition {
        config: EnterExitTransitionConfig {
            slide: Some(SlideConfig {
                slideOffset: Rc::new(initialOffset),
                animationSpec,
            }),
            ..Default::default()
        },
    }
}

/// 对齐 `slideOut(animationSpec, targetOffset)`。
pub fn slideOut<F>(animationSpec: AnimationSpec<IntOffset>, targetOffset: F) -> ExitTransition
where
    F: Fn(IntSize) -> IntOffset + 'static,
{
    ExitTransition {
        config: EnterExitTransitionConfig {
            slide: Some(SlideConfig {
                slideOffset: Rc::new(targetOffset),
                animationSpec,
            }),
            ..Default::default()
        },
    }
}

/// 对齐 `slideInHorizontally(animationSpec, initialOffsetX)`，默认 `-fullWidth / 2`。
pub fn slideInHorizontally<F>(animationSpec: AnimationSpec<IntOffset>, initialOffsetX: F) -> EnterTransition
where
    F: Fn(i32) -> i32 + 'static,
{
    slideIn(animationSpec, move |size| IntOffset::new(initialOffsetX(size.width), 0))
}

/// 默认参数的 `slideInHorizontally()`。
pub fn slideInHorizontallyDefaults() -> EnterTransition {
    slideInHorizontally(defaultOffsetAnimationSpec(), |fullWidth| -fullWidth / 2)
}

/// 对齐 `slideInVertically(animationSpec, initialOffsetY)`，默认 `-fullHeight / 2`。
pub fn slideInVertically<F>(animationSpec: AnimationSpec<IntOffset>, initialOffsetY: F) -> EnterTransition
where
    F: Fn(i32) -> i32 + 'static,
{
    slideIn(animationSpec, move |size| IntOffset::new(0, initialOffsetY(size.height)))
}

/// 默认参数的 `slideInVertically()`。
pub fn slideInVerticallyDefaults() -> EnterTransition {
    slideInVertically(defaultOffsetAnimationSpec(), |fullHeight| -fullHeight / 2)
}

/// 对齐 `slideOutHorizontally(animationSpec, targetOffsetX)`，默认 `-fullWidth / 2`。
pub fn slideOutHorizontally<F>(animationSpec: AnimationSpec<IntOffset>, targetOffsetX: F) -> ExitTransition
where
    F: Fn(i32) -> i32 + 'static,
{
    slideOut(animationSpec, move |size| IntOffset::new(targetOffsetX(size.width), 0))
}

/// 默认参数的 `slideOutHorizontally()`。
pub fn slideOutHorizontallyDefaults() -> ExitTransition {
    slideOutHorizontally(defaultOffsetAnimationSpec(), |fullWidth| -fullWidth / 2)
}

/// 对齐 `slideOutVertically(animationSpec, targetOffsetY)`，默认 `-fullHeight / 2`。
pub fn slideOutVertically<F>(animationSpec: AnimationSpec<IntOffset>, targetOffsetY: F) -> ExitTransition
where
    F: Fn(i32) -> i32 + 'static,
{
    slideOut(animationSpec, move |size| IntOffset::new(0, targetOffsetY(size.height)))
}

/// 默认参数的 `slideOutVertically()`。
pub fn slideOutVerticallyDefaults() -> ExitTransition {
    slideOutVertically(defaultOffsetAnimationSpec(), |fullHeight| -fullHeight / 2)
}

/// 对齐 `scaleIn(animationSpec, initialScale, transformOrigin)`。
pub fn scaleIn(
    animationSpec: AnimationSpec<f32>,
    initialScale: f32,
    transformOrigin: TransformOrigin,
) -> EnterTransition {
    EnterTransition {
        config: EnterExitTransitionConfig {
            scale: Some(ScaleConfig {
                scale: initialScale,
                transformOrigin,
                animationSpec,
            }),
            ..Default::default()
        },
    }
}

/// 默认参数的 `scaleIn()`。
pub fn scaleInDefaults() -> EnterTransition {
    scaleIn(defaultScaleSpring(), 0.0, TransformOrigin::CENTER)
}

/// 对齐 `scaleOut(animationSpec, targetScale, transformOrigin)`。
pub fn scaleOut(
    animationSpec: AnimationSpec<f32>,
    targetScale: f32,
    transformOrigin: TransformOrigin,
) -> ExitTransition {
    ExitTransition {
        config: EnterExitTransitionConfig {
            scale: Some(ScaleConfig {
                scale: targetScale,
                transformOrigin,
                animationSpec,
            }),
            ..Default::default()
        },
    }
}

/// 默认参数的 `scaleOut()`。
pub fn scaleOutDefaults() -> ExitTransition {
    scaleOut(defaultScaleSpring(), 0.0, TransformOrigin::CENTER)
}

/// 对齐 `unveilIn(animationSpec, initialColor, matchParentSize)`。
pub fn unveilIn(
    animationSpec: AnimationSpec<Color>,
    initialColor: Color,
    matchParentSize: bool,
) -> EnterTransition {
    let mut target = initialColor;
    target[3] = 0.0;
    EnterTransition {
        config: EnterExitTransitionConfig {
            veil: Some(VeilConfig {
                initialColor,
                targetColor: target,
                animationSpec,
                matchParentSize,
            }),
            ..Default::default()
        },
    }
}

/// 默认参数的 `unveilIn()`。
pub fn unveilInDefaults() -> EnterTransition {
    unveilIn(defaultColorAnimationSpec(), BLACK_HALF, false)
}

/// 对齐 `veilOut(animationSpec, targetColor, matchParentSize)`。
pub fn veilOut(
    animationSpec: AnimationSpec<Color>,
    targetColor: Color,
    matchParentSize: bool,
) -> ExitTransition {
    let mut initial = targetColor;
    initial[3] = 0.0;
    ExitTransition {
        config: EnterExitTransitionConfig {
            veil: Some(VeilConfig {
                initialColor: initial,
                targetColor,
                animationSpec,
                matchParentSize,
            }),
            ..Default::default()
        },
    }
}

/// 默认参数的 `veilOut()`。
pub fn veilOutDefaults() -> ExitTransition {
    veilOut(defaultColorAnimationSpec(), BLACK_HALF, false)
}

/// 对齐 `expandIn(animationSpec, expandFrom, clip, initialSize)`。
pub fn expandIn<F>(
    animationSpec: AnimationSpec<IntSize>,
    expandFrom: Alignment,
    clip: bool,
    initialSize: F,
) -> EnterTransition
where
    F: Fn(IntSize) -> IntSize + 'static,
{
    EnterTransition {
        config: EnterExitTransitionConfig {
            changeSize: Some(ChangeSizeConfig {
                alignment: expandFrom,
                size: Rc::new(initialSize),
                animationSpec,
                clip,
            }),
            ..Default::default()
        },
    }
}

/// 默认参数的 `expandIn()`：从 `BottomEnd` 由 `IntSize(0, 0)` 展开。
pub fn expandInDefaults() -> EnterTransition {
    expandIn(defaultSizeAnimationSpec(), Alignment::BottomEnd, true, |_| intSizeZero())
}

/// 对齐 `shrinkOut(animationSpec, shrinkTowards, clip, targetSize)`。
pub fn shrinkOut<F>(
    animationSpec: AnimationSpec<IntSize>,
    shrinkTowards: Alignment,
    clip: bool,
    targetSize: F,
) -> ExitTransition
where
    F: Fn(IntSize) -> IntSize + 'static,
{
    ExitTransition {
        config: EnterExitTransitionConfig {
            changeSize: Some(ChangeSizeConfig {
                alignment: shrinkTowards,
                size: Rc::new(targetSize),
                animationSpec,
                clip,
            }),
            ..Default::default()
        },
    }
}

/// 默认参数的 `shrinkOut()`：朝 `BottomEnd` 收缩到 `IntSize(0, 0)`。
pub fn shrinkOutDefaults() -> ExitTransition {
    shrinkOut(defaultSizeAnimationSpec(), Alignment::BottomEnd, true, |_| intSizeZero())
}

/// 对齐 `expandHorizontally(animationSpec, expandFrom, clip, initialWidth)`。
pub fn expandHorizontally<F>(
    animationSpec: AnimationSpec<IntSize>,
    expandFrom: AlignmentHorizontal,
    clip: bool,
    initialWidth: F,
) -> EnterTransition
where
    F: Fn(i32) -> i32 + 'static,
{
    expandIn(animationSpec, expandFrom.toAlignment(), clip, move |size| {
        IntSize::new(initialWidth(size.width), size.height)
    })
}

/// 默认参数的 `expandHorizontally()`。
pub fn expandHorizontallyDefaults() -> EnterTransition {
    expandHorizontally(defaultSizeAnimationSpec(), AlignmentHorizontal::End, true, |_| 0)
}

/// 对齐 `expandVertically(animationSpec, expandFrom, clip, initialHeight)`。
pub fn expandVertically<F>(
    animationSpec: AnimationSpec<IntSize>,
    expandFrom: AlignmentVertical,
    clip: bool,
    initialHeight: F,
) -> EnterTransition
where
    F: Fn(i32) -> i32 + 'static,
{
    expandIn(animationSpec, expandFrom.toAlignment(), clip, move |size| {
        IntSize::new(size.width, initialHeight(size.height))
    })
}

/// 默认参数的 `expandVertically()`。
pub fn expandVerticallyDefaults() -> EnterTransition {
    expandVertically(defaultSizeAnimationSpec(), AlignmentVertical::Bottom, true, |_| 0)
}

/// 对齐 `shrinkHorizontally(animationSpec, shrinkTowards, clip, targetWidth)`。
pub fn shrinkHorizontally<F>(
    animationSpec: AnimationSpec<IntSize>,
    shrinkTowards: AlignmentHorizontal,
    clip: bool,
    targetWidth: F,
) -> ExitTransition
where
    F: Fn(i32) -> i32 + 'static,
{
    shrinkOut(animationSpec, shrinkTowards.toAlignment(), clip, move |size| {
        IntSize::new(targetWidth(size.width), size.height)
    })
}

/// 默认参数的 `shrinkHorizontally()`。
pub fn shrinkHorizontallyDefaults() -> ExitTransition {
    shrinkHorizontally(defaultSizeAnimationSpec(), AlignmentHorizontal::End, true, |_| 0)
}

/// 对齐 `shrinkVertically(animationSpec, shrinkTowards, clip, targetHeight)`。
pub fn shrinkVertically<F>(
    animationSpec: AnimationSpec<IntSize>,
    shrinkTowards: AlignmentVertical,
    clip: bool,
    targetHeight: F,
) -> ExitTransition
where
    F: Fn(i32) -> i32 + 'static,
{
    shrinkOut(animationSpec, shrinkTowards.toAlignment(), clip, move |size| {
        IntSize::new(size.width, targetHeight(size.height))
    })
}

/// 默认参数的 `shrinkVertically()`。
pub fn shrinkVerticallyDefaults() -> ExitTransition {
    shrinkVertically(defaultSizeAnimationSpec(), AlignmentVertical::Bottom, true, |_| 0)
}

/// `NeutralSlideOffset`：把已有 slide 效果中和为不位移。
pub fn neutralSlideOffset() -> Rc<dyn Fn(IntSize) -> IntOffset> {
    Rc::new(|_| intOffsetZero())
}

/// `NeutralChangeSize`：把已有 expand/shrink 效果中和为保持原尺寸。
pub fn neutralChangeSize() -> Rc<dyn Fn(IntSize) -> IntSize> {
    Rc::new(|size| size)
}

impl ExitTransition {
    /// 对齐 `trackActiveExit` 里的 `neutralizedExit`：把当前退出效果动画回「静息态」
    /// （alpha=1、scale=1、slide=0、size=原尺寸、veil 目标色回到初始色），
    /// 避免旧的退出动画串到新一轮退出里造成跳变。
    fn neutralized(&self) -> ExitTransition {
        let mut config = self.config.clone();
        if let Some(fade) = config.fade.as_mut() {
            fade.alpha = 1.0;
        }
        if let Some(scale) = config.scale.as_mut() {
            scale.scale = 1.0;
        }
        if let Some(slide) = config.slide.clone() {
            config.slide = Some(SlideConfig {
                slideOffset: neutralSlideOffset(),
                animationSpec: slide.animationSpec,
            });
        }
        if let Some(changeSize) = config.changeSize.clone() {
            config.changeSize = Some(ChangeSizeConfig {
                alignment: changeSize.alignment,
                size: neutralChangeSize(),
                animationSpec: changeSize.animationSpec,
                clip: changeSize.clip,
            });
        }
        if let Some(veil) = config.veil.clone() {
            let initial = veil.initialColor;
            config.veil = Some(VeilConfig {
                initialColor: initial,
                targetColor: initial,
                animationSpec: veil.animationSpec,
                matchParentSize: veil.matchParentSize,
            });
        }
        ExitTransition { config }
    }
}

/// 记录「当前真正在跑」的 enter/exit，对齐 `EnterExitTransitionTracker`。
///
/// Kotlin 版本还会维护 `SharedMutableTransformState`（shared element 的手动变换交接），
/// 本层没有该能力，因此 `getHandoffEnter/Exit` 恒为 `None`、`isMutating` 恒为 `false`。
#[derive(Clone)]
pub struct EnterExitTransitionTracker {
    inner: Rc<TrackerInner>,
}

struct TrackerInner {
    activeEnter: std::cell::RefCell<Option<EnterTransition>>,
    activeExit: std::cell::RefCell<Option<ExitTransition>>,
}

impl Default for EnterExitTransitionTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl EnterExitTransitionTracker {
    /// 新建一个空 tracker。
    pub fn new() -> Self {
        Self {
            inner: Rc::new(TrackerInner {
                activeEnter: std::cell::RefCell::new(None),
                activeExit: std::cell::RefCell::new(None),
            }),
        }
    }

    /// 对齐 `EnterExitTransitionTracker.update(...)`；`isSeeking` 在本层恒为 `false`。
    pub fn update(
        &self,
        enter: &EnterTransition,
        exit: &ExitTransition,
        currentState: EnterExitState,
        targetState: EnterExitState,
    ) -> EnterExitModifierState {
        self.trackActiveEnter(enter, currentState, targetState);
        self.trackActiveExit(exit, currentState, targetState);
        EnterExitModifierState {
            enter: self.inner.activeEnter.borrow().clone().unwrap_or_else(EnterTransition::none),
            exit: self.inner.activeExit.borrow().clone().unwrap_or_else(ExitTransition::none),
        }
    }

    fn trackActiveEnter(
        &self,
        enter: &EnterTransition,
        currentState: EnterExitState,
        targetState: EnterExitState,
    ) {
        let mut slot = self.inner.activeEnter.borrow_mut();
        if slot.is_none() {
            *slot = Some(enter.clone());
        }
        if currentState == targetState && currentState == EnterExitState::Visible {
            // 已停在 Visible：不需要继续保留进入动画。
            *slot = Some(EnterTransition::none());
        } else if targetState != EnterExitState::PostExit {
            // 累积本轮 enter，保证被打断时仍能接住上一轮的动画。
            let merged = slot
                .as_ref()
                .expect("active enter initialized above")
                .plus(enter);
            *slot = Some(merged);
        }
    }

    fn trackActiveExit(
        &self,
        exit: &ExitTransition,
        currentState: EnterExitState,
        targetState: EnterExitState,
    ) {
        let mut slot = self.inner.activeExit.borrow_mut();
        if slot.is_none() {
            *slot = Some(exit.clone());
        }
        if currentState == targetState && currentState == EnterExitState::Visible {
            *slot = Some(ExitTransition::none());
        } else if targetState != EnterExitState::Visible {
            let neutralized = slot
                .as_ref()
                .expect("active exit initialized above")
                .neutralized();
            *slot = Some(neutralized.plus(exit));
        }
    }
}

/// tracker 解析出的当前生效 enter/exit，对齐 `EnterExitModifierState`。
#[derive(Clone, Debug)]
pub struct EnterExitModifierState {
    pub enter: EnterTransition,
    pub exit: ExitTransition,
}

/// 对齐 `updateEnterExitModifierState(transition, enter, exit)`。
pub fn updateEnterExitModifierState(
    transition: &Transition<EnterExitState>,
    enter: &EnterTransition,
    exit: &ExitTransition,
) -> EnterExitModifierState {
    let tracker = rememberWithKeys(&[transition.token()], EnterExitTransitionTracker::new);
    tracker.update(
        enter,
        exit,
        transition.currentState(),
        transition.targetState(),
    )
}

/// 各路动画的标签，避免每帧重复格式化字符串。
#[derive(Clone)]
struct EnterExitLabels {
    alpha: String,
    scale: String,
    slide: String,
    size: String,
    offset: String,
    veil: String,
}

/// enter/exit 一层算出来的可视属性，供 UI 层（渲染节点）消费。
///
/// 对应 Kotlin 里 `graphicsLayer` + `placeWithLayer` + veil `drawRect` 三者之和。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnterExitTransform {
    /// 透明度（`graphicsLayer.alpha`）。
    pub alpha: f32,
    /// 水平缩放。
    pub scaleX: f32,
    /// 垂直缩放；Kotlin 的 scaleIn/Out 是等比的，二者同值。
    pub scaleY: f32,
    /// 缩放基准点。
    pub transformOrigin: TransformOrigin,
    /// 纯滑动量（不含对齐与 offsetDelta）。
    pub slideOffset: IntOffset,
    /// 内容应放置的总偏移：`alignment.align(...) + slideOffset + offsetDelta`。
    pub offset: IntOffset,
    /// 当前动画尺寸（已按 `constraints` 收敛）；仅在存在 size 动画时有意义。
    pub size: IntSize,
    /// 是否按动画边界裁剪。
    pub clip: bool,
    /// 面纱遮罩颜色（alpha 为 0 表示不绘制）。
    pub veilColor: Color,
    /// 遮罩是否应匹配父容器尺寸。
    pub veilMatchParentSize: bool,
}

/// [`animateEnterExit`] 的产物：持有本次 enter/exit 需要的全部延迟动画槽位。
#[derive(Clone)]
pub struct EnterExitHandle {
    transition: Transition<EnterExitState>,
    enter: EnterTransition,
    exit: ExitTransition,
    alpha: Option<DeferredAnimation<EnterExitState, f32>>,
    scale: Option<DeferredAnimation<EnterExitState, f32>>,
    transformOrigin: Option<DeferredAnimation<EnterExitState, TransformOrigin>>,
    size: Option<DeferredAnimation<EnterExitState, IntSize>>,
    offset: Option<DeferredAnimation<EnterExitState, IntOffset>>,
    slide: Option<DeferredAnimation<EnterExitState, IntOffset>>,
    veil: Option<DeferredAnimation<EnterExitState, Color>>,
    currentAlignment: MutableState<Option<Alignment>>,
    disableClip: bool,
    veilMatchParentSize: bool,
}

/// 对齐 `Transition<EnterExitState>.createEnterExitModifier(...)` 的建槽部分。
///
/// 每次组合都调用：槽位本身按 `transition.token()` 记住，enter/exit 变化只更新配置。
pub fn animateEnterExit(
    transition: &Transition<EnterExitState>,
    enter: EnterTransition,
    exit: ExitTransition,
    label: &str,
) -> EnterExitHandle {
    let state = updateEnterExitModifierState(transition, &enter, &exit);
    animateEnterExitWithState(transition, state, label)
}

/// [`animateEnterExit`] 的变体：直接接受已经算好的 [`EnterExitModifierState`]。
///
/// Kotlin 的 `AnimatedEnterExitImpl` 会先在上层调用 `updateEnterExitModifierState`，
/// 再把结果传给 `createEnterExitModifier`，以免 Layout 节点临时销毁时丢失 tracker 状态。
/// 本工程没有 Layout 节点，但 `AnimatedVisibility` 仍沿用同样的分层：tracker 提在
/// [`crate::animated_visibility`] 一层，子节点复用同一份解析结果。
/// 对齐 `@Composable internal fun animateEnterExitWithState(...)`：外壳只负责槽位隔离。
///
/// 同一个 transition 下会有多个句柄（`"Built-in"` 与用户调用的 `animateEnterExit(label)`），
/// Kotlin 里它们各自成组；这里按 `(transition, label)` 派生独立作用域，避免互相挤位。
pub fn animateEnterExitWithState(
    transition: &Transition<EnterExitState>,
    state: EnterExitModifierState,
    label: &str,
) -> EnterExitHandle {
    let key = crate::slots::mixKeys(&[transition.token(), rustmp_runtime::runtime::callSiteHash(label)]);
    crate::slots::inSlotScope(key, move || {
        animateEnterExitWithStateInner(transition, state, label)
    })
}

fn animateEnterExitWithStateInner(
    transition: &Transition<EnterExitState>,
    state: EnterExitModifierState,
    label: &str,
) -> EnterExitHandle {
    let activeEnter = state.enter;
    let activeExit = state.exit;

    let shouldAnimateAlpha =
        activeEnter.config.fade.is_some() || activeExit.config.fade.is_some();
    let shouldAnimateScale =
        activeEnter.config.scale.is_some() || activeExit.config.scale.is_some();
    let shouldAnimateSlide =
        activeEnter.config.slide.is_some() || activeExit.config.slide.is_some();
    let shouldAnimateSizeChange =
        activeEnter.config.changeSize.is_some() || activeExit.config.changeSize.is_some();
    let shouldAnimateVeil =
        activeEnter.config.veil.is_some() || activeExit.config.veil.is_some();

    let labels = rememberWithKeys(&[transition.token()], {
        let label = label.to_string();
        move || EnterExitLabels {
            alpha: format!("{label} alpha"),
            scale: format!("{label} scale"),
            slide: format!("{label} slide"),
            size: format!("{label} shrink/expand"),
            offset: format!("{label} InterruptionHandlingOffset"),
            veil: format!("{label} veil"),
        }
    });

    let alpha = shouldAnimateAlpha.then(|| {
        transition.createDeferredAnimation(floatConverter(), &labels.alpha)
    });
    let scale = shouldAnimateScale.then(|| {
        transition.createDeferredAnimation(floatConverter(), &labels.scale)
    });
    let transformOrigin = shouldAnimateScale.then(|| {
        transition.createDeferredAnimation(transformOriginConverter(), "TransformOriginInterruptionHandling")
    });
    let slide = shouldAnimateSlide.then(|| {
        transition.createDeferredAnimation(intOffsetConverter(), &labels.slide)
    });
    let size = shouldAnimateSizeChange.then(|| {
        transition.createDeferredAnimation(intSizeConverter(), &labels.size)
    });
    let offset = shouldAnimateSizeChange.then(|| {
        transition.createDeferredAnimation(intOffsetConverter(), &labels.offset)
    });
    let veil = shouldAnimateVeil.then(|| {
        transition.createDeferredAnimation(colorConverter(), &labels.veil)
    });

    // 对齐 `disableClip`：任一侧显式关闭 clip，或本轮根本不做出入尺寸变化，都不裁剪。
    let enterClipOff = activeEnter
        .config
        .changeSize
        .as_ref()
        .is_some_and(|config| !config.clip);
    let exitClipOff = activeExit
        .config
        .changeSize
        .as_ref()
        .is_some_and(|config| !config.clip);
    let disableClip = (enterClipOff || exitClipOff) || !shouldAnimateSizeChange;

    let veilMatchParentSize = activeEnter
        .config
        .veil
        .as_ref()
        .map(|config| config.matchParentSize)
        .or_else(|| {
            activeExit
                .config
                .veil
                .as_ref()
                .map(|config| config.matchParentSize)
        })
        .unwrap_or(false);

    let currentAlignment = rememberWithKeys(&[transition.token()], || mutableStateOf::<Option<Alignment>>(None));

    EnterExitHandle {
        transition: transition.clone(),
        enter: activeEnter,
        exit: activeExit,
        alpha,
        scale,
        transformOrigin,
        size,
        offset,
        slide,
        veil,
        currentAlignment,
        disableClip,
        veilMatchParentSize,
    }
}

impl EnterExitHandle {
    /// 本轮实际使用的 enter。
    pub fn enter(&self) -> &EnterTransition {
        &self.enter
    }

    /// 本轮实际使用的 exit。
    pub fn exit(&self) -> &ExitTransition {
        &self.exit
    }

    /// 宿主过渡。
    pub fn transition(&self) -> &Transition<EnterExitState> {
        &self.transition
    }

    /// 是否已经没有任何需要动画的效果。
    pub fn isIdle(&self) -> bool {
        self.alpha.is_none()
            && self.scale.is_none()
            && self.slide.is_none()
            && self.size.is_none()
            && self.veil.is_none()
    }

    /// 对齐 `alignment` getter：本段过渡应当采用的尺寸对齐方式。
    pub fn alignment(&self) -> Option<Alignment> {
        let segment = self.transition.segment();
        let enterAlignment = self.enter.config.changeSize.as_ref().map(|config| config.alignment);
        let exitAlignment = self.exit.config.changeSize.as_ref().map(|config| config.alignment);
        if segment.isTransitioningTo(&EnterExitState::PreEnter, &EnterExitState::Visible) {
            enterAlignment.or(exitAlignment)
        } else {
            exitAlignment.or(enterAlignment)
        }
    }

    /// 推进全部动画并产出本帧属性。
    ///
    /// - `fullSize`：内容（按父约束）测量出来的完整尺寸，对应 Kotlin 的
    ///   `lookaheadSize.isValid.then(lookaheadSize) ?: measuredSize`；
    /// - `constraints`：用于把动画尺寸收敛回合法范围，等价 `constraints.constrain(animSize)`；
    ///   传 `None` 时直接采用动画值。
    pub fn transform(&self, fullSize: IntSize, constraints: Option<Constraints>) -> EnterExitTransform {
        // 对齐 `measure` 开头的 currentAlignment 维护。
        if self.transition.currentState() == self.transition.targetState() {
            self.currentAlignment.set(None);
        } else if self.currentAlignment.get().is_none() {
            self.currentAlignment
                .set(self.alignment().or(Some(Alignment::TopStart)));
        }

        let target = fullSize;
        let alignment = self.alignment();
        let trackedAlignment = self.currentAlignment.get();

        let animSize = self.size.as_ref().map(|animation| {
            let enter = self.enter.clone();
            let exit = self.exit.clone();
            let sizeEnter = enter.clone();
            let sizeExit = exit.clone();
            animation
                .animate(
                    move |segment| sizeTransitionSpec(&enter, &exit, segment),
                    move |state| sizeByState(&sizeEnter, &sizeExit, state, target),
                )
                .value()
        });
        let rawSize = animSize.unwrap_or(fullSize);
        let currentSize = match constraints {
            Some(value) => {
                let (width, height) = value.constrainSize(rawSize.width, rawSize.height);
                IntSize::new(width, height)
            }
            None => rawSize,
        };

        let offsetDelta = self
            .offset
            .as_ref()
            .map(|animation| {
                let enter = self.enter.clone();
                let exit = self.exit.clone();
                let offsetEnter = enter.clone();
                let offsetExit = exit.clone();
                animation
                    .animate(
                        |_| defaultOffsetAnimationSpec(),
                        move |state| {
                            targetOffsetByState(
                                &offsetEnter,
                                &offsetExit,
                                trackedAlignment,
                                alignment,
                                state,
                                target,
                            )
                        },
                    )
                    .value()
            })
            .unwrap_or_else(intOffsetZero);

        let slideOffset = self
            .slide
            .as_ref()
            .map(|animation| {
                let enter = self.enter.clone();
                let exit = self.exit.clone();
                let slideEnter = enter.clone();
                let slideExit = exit.clone();
                animation
                    .animate(
                        move |segment| slideSpec(&enter, &exit, segment),
                        move |state| slideTargetValueByState(&slideEnter, &slideExit, state, target),
                    )
                    .value()
            })
            .unwrap_or_else(intOffsetZero);

        let alpha = self
            .alpha
            .as_ref()
            .map(|animation| {
                let enter = self.enter.clone();
                let exit = self.exit.clone();
                let alphaEnter = enter.clone();
                let alphaExit = exit.clone();
                animation
                    .animate(
                        move |segment| alphaTransitionSpec(&enter, &exit, segment),
                        move |state| alphaByState(&alphaEnter, &alphaExit, state),
                    )
                    .value()
            })
            .unwrap_or(1.0);

        let scale = self
            .scale
            .as_ref()
            .map(|animation| {
                let enter = self.enter.clone();
                let exit = self.exit.clone();
                let scaleEnter = enter.clone();
                let scaleExit = exit.clone();
                animation
                    .animate(
                        move |segment| scaleTransitionSpec(&enter, &exit, segment),
                        move |state| scaleByState(&scaleEnter, &scaleExit, state),
                    )
                    .value()
            })
            .unwrap_or(1.0);

        let transformOrigin = self
            .transformOrigin
            .as_ref()
            .map(|animation| {
                let enter = self.enter.clone();
                let exit = self.exit.clone();
                let originEnter = enter.clone();
                let originExit = exit.clone();
                let currentState = self.transition.currentState();
                let visibleOrigin = transformOriginWhenVisible(&enter, &exit, currentState);
                animation
                    .animate(
                        |_| crate::core::springDefaults::<TransformOrigin>(),
                        move |state| {
                            transformOriginByState(&originEnter, &originExit, visibleOrigin, state)
                        },
                    )
                    .value()
            })
            .unwrap_or(TransformOrigin::CENTER);

        let veilColor = self
            .veil
            .as_ref()
            .map(|animation| {
                let enter = self.enter.clone();
                let exit = self.exit.clone();
                let veilEnter = enter.clone();
                let veilExit = exit.clone();
                animation
                    .animate(
                        move |segment| veilTransitionSpec(&enter, &exit, segment),
                        move |state| veilColorByState(&veilEnter, &veilExit, state),
                    )
                    .value()
            })
            .unwrap_or(TRANSPARENT);

        // 对齐 `placeable.placeWithLayer(offset.x + offsetDelta.x, offset.y + offsetDelta.y, ...)`。
        let placed = trackedAlignment
            .map(|value| value.align(target, currentSize, LayoutDirection::Ltr))
            .unwrap_or_else(intOffsetZero);

        EnterExitTransform {
            alpha,
            scaleX: scale,
            scaleY: scale,
            transformOrigin,
            slideOffset,
            offset: IntOffset::new(
                placed.x + slideOffset.x + offsetDelta.x,
                placed.y + slideOffset.y + offsetDelta.y,
            ),
            size: currentSize,
            clip: !self.disableClip,
            veilColor,
            veilMatchParentSize: self.veilMatchParentSize,
        }
    }
}

/// 对齐 `sizeTransitionSpec`。
pub fn sizeTransitionSpec(
    enter: &EnterTransition,
    exit: &ExitTransition,
    segment: &Segment<EnterExitState>,
) -> AnimationSpec<IntSize> {
    if segment.isTransitioningTo(&EnterExitState::PreEnter, &EnterExitState::Visible) {
        enter
            .config
            .changeSize
            .as_ref()
            .map(|config| config.animationSpec.clone())
            .unwrap_or_else(defaultSizeAnimationSpec)
    } else if segment.isTransitioningTo(&EnterExitState::Visible, &EnterExitState::PostExit) {
        exit.config
            .changeSize
            .as_ref()
            .map(|config| config.animationSpec.clone())
            .unwrap_or_else(defaultSizeAnimationSpec)
    } else {
        defaultSizeAnimationSpec()
    }
}

/// 对齐 `sizeByState`。
pub fn sizeByState(
    enter: &EnterTransition,
    exit: &ExitTransition,
    state: &EnterExitState,
    fullSize: IntSize,
) -> IntSize {
    match state {
        EnterExitState::Visible => fullSize,
        EnterExitState::PreEnter => enter
            .config
            .changeSize
            .as_ref()
            .map(|config| (config.size)(fullSize))
            .unwrap_or(fullSize),
        EnterExitState::PostExit => exit
            .config
            .changeSize
            .as_ref()
            .map(|config| (config.size)(fullSize))
            .unwrap_or(fullSize),
    }
}

/// 对齐 `slideSpec`。
pub fn slideSpec(
    enter: &EnterTransition,
    exit: &ExitTransition,
    segment: &Segment<EnterExitState>,
) -> AnimationSpec<IntOffset> {
    if segment.isTransitioningTo(&EnterExitState::PreEnter, &EnterExitState::Visible) {
        enter
            .config
            .slide
            .as_ref()
            .map(|config| config.animationSpec.clone())
            .unwrap_or_else(defaultOffsetAnimationSpec)
    } else if segment.isTransitioningTo(&EnterExitState::Visible, &EnterExitState::PostExit) {
        exit.config
            .slide
            .as_ref()
            .map(|config| config.animationSpec.clone())
            .unwrap_or_else(defaultOffsetAnimationSpec)
    } else {
        defaultOffsetAnimationSpec()
    }
}

/// 对齐 `slideTargetValueByState`。
pub fn slideTargetValueByState(
    enter: &EnterTransition,
    exit: &ExitTransition,
    state: &EnterExitState,
    fullSize: IntSize,
) -> IntOffset {
    let preEnter = enter
        .config
        .slide
        .as_ref()
        .map(|config| (config.slideOffset)(fullSize))
        .unwrap_or_else(intOffsetZero);
    let postExit = exit
        .config
        .slide
        .as_ref()
        .map(|config| (config.slideOffset)(fullSize))
        .unwrap_or_else(intOffsetZero);
    match state {
        EnterExitState::Visible => intOffsetZero(),
        EnterExitState::PreEnter => preEnter,
        EnterExitState::PostExit => postExit,
    }
}

/// 对齐 `targetOffsetByState`：enter/exit 对齐方式不对称时，用一路 offset 动画平滑衔接。
///
/// Kotlin 的实现只读 `exit.config.changeSize`，`enter` 形参保留只为与其它 helper 对称。
pub fn targetOffsetByState(
    _enter: &EnterTransition,
    exit: &ExitTransition,
    currentAlignment: Option<Alignment>,
    alignment: Option<Alignment>,
    state: &EnterExitState,
    fullSize: IntSize,
) -> IntOffset {
    let (Some(previous), Some(now)) = (currentAlignment, alignment) else {
        return intOffsetZero();
    };
    if previous == now {
        return intOffsetZero();
    }
    match state {
        EnterExitState::Visible | EnterExitState::PreEnter => intOffsetZero(),
        EnterExitState::PostExit => exit
            .config
            .changeSize
            .as_ref()
            .map(|config| {
                let endSize = (config.size)(fullSize);
                let targetOffset = now.align(fullSize, endSize, LayoutDirection::Ltr);
                let currentOffset = previous.align(fullSize, endSize, LayoutDirection::Ltr);
                IntOffset::new(
                    targetOffset.x - currentOffset.x,
                    targetOffset.y - currentOffset.y,
                )
            })
            .unwrap_or_else(intOffsetZero),
    }
}

/// 对齐 alpha 动画的 `transitionSpec`。
pub fn alphaTransitionSpec(
    enter: &EnterTransition,
    exit: &ExitTransition,
    segment: &Segment<EnterExitState>,
) -> AnimationSpec<f32> {
    if segment.isTransitioningTo(&EnterExitState::PreEnter, &EnterExitState::Visible) {
        enter
            .config
            .fade
            .as_ref()
            .map(|config| config.animationSpec.clone())
            .unwrap_or_else(defaultAlphaSpring)
    } else if segment.isTransitioningTo(&EnterExitState::Visible, &EnterExitState::PostExit) {
        exit.config
            .fade
            .as_ref()
            .map(|config| config.animationSpec.clone())
            .unwrap_or_else(defaultAlphaSpring)
    } else {
        defaultAlphaSpring()
    }
}

/// 对齐 alpha 的 `targetValueByState`。
pub fn alphaByState(enter: &EnterTransition, exit: &ExitTransition, state: &EnterExitState) -> f32 {
    match state {
        EnterExitState::Visible => 1.0,
        EnterExitState::PreEnter => enter.config.fade.as_ref().map(|config| config.alpha).unwrap_or(1.0),
        EnterExitState::PostExit => exit.config.fade.as_ref().map(|config| config.alpha).unwrap_or(1.0),
    }
}

/// 对齐 scale 动画的 `transitionSpec`。
pub fn scaleTransitionSpec(
    enter: &EnterTransition,
    exit: &ExitTransition,
    segment: &Segment<EnterExitState>,
) -> AnimationSpec<f32> {
    if segment.isTransitioningTo(&EnterExitState::PreEnter, &EnterExitState::Visible) {
        enter
            .config
            .scale
            .as_ref()
            .map(|config| config.animationSpec.clone())
            .unwrap_or_else(defaultScaleSpring)
    } else if segment.isTransitioningTo(&EnterExitState::Visible, &EnterExitState::PostExit) {
        exit.config
            .scale
            .as_ref()
            .map(|config| config.animationSpec.clone())
            .unwrap_or_else(defaultScaleSpring)
    } else {
        defaultScaleSpring()
    }
}

/// 对齐 scale 的 `targetValueByState`。
pub fn scaleByState(enter: &EnterTransition, exit: &ExitTransition, state: &EnterExitState) -> f32 {
    match state {
        EnterExitState::Visible => 1.0,
        EnterExitState::PreEnter => enter.config.scale.as_ref().map(|config| config.scale).unwrap_or(1.0),
        EnterExitState::PostExit => exit.config.scale.as_ref().map(|config| config.scale).unwrap_or(1.0),
    }
}

/// 对齐 `transformOriginWhenVisible`。
pub fn transformOriginWhenVisible(
    enter: &EnterTransition,
    exit: &ExitTransition,
    currentState: EnterExitState,
) -> Option<TransformOrigin> {
    if currentState == EnterExitState::PreEnter {
        let fromEnter = enter.config.scale.as_ref().map(|config| config.transformOrigin);
        let fromExit = exit.config.scale.as_ref().map(|config| config.transformOrigin);
        fromEnter.or(fromExit)
    } else {
        let fromExit = exit.config.scale.as_ref().map(|config| config.transformOrigin);
        let fromEnter = enter.config.scale.as_ref().map(|config| config.transformOrigin);
        fromExit.or(fromEnter)
    }
}

/// 对齐 transformOrigin 的 `targetValueByState`。
pub fn transformOriginByState(
    enter: &EnterTransition,
    exit: &ExitTransition,
    whenVisible: Option<TransformOrigin>,
    state: &EnterExitState,
) -> TransformOrigin {
    let fromEnter = || enter.config.scale.as_ref().map(|config| config.transformOrigin);
    let fromExit = || exit.config.scale.as_ref().map(|config| config.transformOrigin);
    match state {
        EnterExitState::Visible => whenVisible.or_else(fromEnter).or_else(fromExit),
        EnterExitState::PreEnter => fromEnter().or_else(fromExit),
        EnterExitState::PostExit => fromExit().or(Some(TransformOrigin::CENTER)),
    }
    .unwrap_or(TransformOrigin::CENTER)
}

/// 对齐 veil 动画的 `transitionSpec`。
pub fn veilTransitionSpec(
    enter: &EnterTransition,
    exit: &ExitTransition,
    segment: &Segment<EnterExitState>,
) -> AnimationSpec<Color> {
    if segment.isTransitioningTo(&EnterExitState::PreEnter, &EnterExitState::Visible) {
        enter
            .config
            .veil
            .as_ref()
            .map(|config| config.animationSpec.clone())
            .unwrap_or_else(defaultColorAnimationSpec)
    } else if segment.isTransitioningTo(&EnterExitState::Visible, &EnterExitState::PostExit) {
        exit.config
            .veil
            .as_ref()
            .map(|config| config.animationSpec.clone())
            .unwrap_or_else(defaultColorAnimationSpec)
    } else {
        defaultColorAnimationSpec()
    }
}

/// 对齐 `VeilModifierNode.draw` 里的 veil 颜色 `targetValueByState`。
pub fn veilColorByState(
    enter: &EnterTransition,
    exit: &ExitTransition,
    state: &EnterExitState,
) -> Color {
    match state {
        EnterExitState::Visible => enter
            .config
            .veil
            .as_ref()
            .map(|config| config.targetColor)
            .or_else(|| exit.config.veil.as_ref().map(|config| config.initialColor))
            .unwrap_or(TRANSPARENT),
        EnterExitState::PreEnter => enter
            .config
            .veil
            .as_ref()
            .map(|config| config.initialColor)
            .unwrap_or(TRANSPARENT),
        EnterExitState::PostExit => exit
            .config
            .veil
            .as_ref()
            .map(|config| config.targetColor)
            .unwrap_or(TRANSPARENT),
    }
}

impl Default for EnterExitTransform {
    fn default() -> Self {
        Self {
            alpha: 1.0,
            scaleX: 1.0,
            scaleY: 1.0,
            transformOrigin: TransformOrigin::CENTER,
            slideOffset: intOffsetZero(),
            offset: intOffsetZero(),
            size: intSizeZero(),
            clip: true,
            veilColor: TRANSPARENT,
            veilMatchParentSize: false,
        }
    }
}

impl Default for EnterExitModifierState {
    fn default() -> Self {
        Self {
            enter: EnterTransition::none(),
            exit: ExitTransition::none(),
        }
    }
}
