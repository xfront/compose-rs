//! 对齐 `androidx.compose.animation.AnimatedContent.kt`。
//!
//! Kotlin 版把「可见状态列表 + 每状态的 `AnimatedEnterExitImpl` + 容器尺寸动画」挂在一个
//! 自定义 `Layout` 上，靠 `SizeModifierNode` / `AnimatedContentMeasurePolicy` 完成测量。
//! 本工程没有 Layout / Modifier 体系，因此本模块把同样的状态机暴露成显式的组合期 API：
//! - [`AnimatedContent`] 是容器句柄，保存 `currentlyVisible` / 尺寸动画 / 本轮条目；
//! - 内容块在组合期内联执行，每条目产出 [`AnimatedContentEntry`]（含 `EnterExitHandle`、
//!   `zIndex`、`isTarget` / `isPendingTarget`），由调用方按 `key` 顺序渲染；
//! - 测量回报由调用方完成：先取全部内容的自然尺寸，调 [`AnimatedContent::measure`] 拿到
//!   容器尺寸，观察模式下再用
//!   [`AnimatedContentTransitionScope::setMeasuredSize`] 写回（Kotlin 由 measure policy 写入）。
//!
//! 有意未移植（与 [`crate::animated_visibility`] 同类）：
//! - `Modifier` / `clipToBounds()` / `ZIndexModifierElement` / `ChildData`：改为条目上的
//!   `clip` / `zIndex` / `isTarget` 数据，交给渲染层执行；
//! - `AnimatedContentMeasurePolicy` 的 lookahead 双轨测量：统一按单轨；
//! - `MutableContentTransform`（predictive back 的延迟阶段手动变换）：Kotlin 的
//!   `mutableTransformSpec` 默认返回 `null`，这里直接不接该参数；
//! - `LocalLayoutDirection`：改由 [`AnimatedContentTransitionScope::setLayoutDirection`] 维护；
//! - `contentMap`：Kotlin 用它把 composable lambda 延后到 `Layout` 的 content 里执行，
//!   本层内容直接内联跑，缓存职责由条目内的 `rememberWithKeys` 承担。

use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use rustmp_runtime::prelude::{disposableEffectUnit, mutableStateOf, rememberWithKeys};
use rustmp_runtime::runtime::MutableState;

use crate::animated_visibility::AnimatedEnterExitImplKeyed;
use crate::core::{
    spring, tween, AnimationSpec, DAMPING_RATIO_LOW_BOUNCY, DeferredAnimation, IntOffset, IntSize,
    LayoutDirection, LINEAR_EASING, Segment, STIFFNESS_LOW, STIFFNESS_MEDIUM_LOW, Transition,
};
use crate::core::{Alignment, TransformOrigin};
use crate::core::transition::updateTransition;
use crate::enter_exit::{
    fadeIn, fadeOut, intSizeConverter, intSizeZero, scaleIn, slideInHorizontally,
    slideInVertically, slideOutHorizontally, slideOutVertically, EnterExitHandle, EnterExitState,
    EnterTransition, ExitTransition,
};

/// `contentKey` 的擦除形式，对齐 Kotlin 的 `(targetState: S) -> Any?`。
pub type ContentKeyFn<S> = Rc<dyn Fn(&S) -> u64>;

/// `transitionSpec` 的擦除形式，对齐 `AnimatedContentTransitionScope<S>.() -> ContentTransform`。
pub type TransitionSpecFn<S> = Rc<dyn Fn(&AnimatedContentTransitionScope<S>) -> ContentTransform>;

/// 对齐 `ContentTransform` 构造参数的默认 `targetContentZIndex = 0f`。
const DEFAULT_CONTENT_Z_INDEX: f32 = 0.0;

/// 对齐 `private const val MaxInterruptionRetention = 3`。
const MAX_INTERRUPTION_RETENTION: usize = 3;

/// 对齐 `private val UnspecifiedSize`。
fn unspecifiedSize() -> IntSize {
    IntSize::new(i32::MIN, i32::MIN)
}

/// 对齐 `SizeTransform` / `SizeTransformImpl`。
///
/// Kotlin 侧是接口 + 工厂函数；这里合成一个引用语义的句柄，比较按对象身份。
#[derive(Clone)]
pub struct SizeTransform {
    inner: Rc<SizeTransformInner>,
}

struct SizeTransformInner {
    clipValue: bool,
    sizeAnimationSpec: Rc<dyn Fn(&IntSize, &IntSize) -> AnimationSpec<IntSize>>,
}

impl SizeTransform {
    /// 对齐 `SizeTransform(clip, sizeAnimationSpec)`。
    pub fn new(
        clip: bool,
        sizeAnimationSpec: impl Fn(&IntSize, &IntSize) -> AnimationSpec<IntSize> + 'static,
    ) -> Self {
        Self {
            inner: Rc::new(SizeTransformInner {
                clipValue: clip,
                sizeAnimationSpec: Rc::new(sizeAnimationSpec),
            }),
        }
    }

    /// 对齐 Kotlin 的默认参数：`clip = true`，规格恒为
    /// [`AnimatedContentDefaults::sizeAnimationSpec`]。
    pub fn defaults() -> Self {
        Self::new(true, |_, _| AnimatedContentDefaults::sizeAnimationSpec())
    }

    /// 对齐 `SizeTransform.clip`。
    pub fn clip(&self) -> bool {
        self.inner.clipValue
    }

    /// 对齐 `SizeTransform.createAnimationSpec(initialSize, targetSize)`。
    pub fn createAnimationSpec(
        &self,
        initialSize: &IntSize,
        targetSize: &IntSize,
    ) -> AnimationSpec<IntSize> {
        (self.inner.sizeAnimationSpec)(initialSize, targetSize)
    }

    /// 实例标识，对齐 Kotlin 的对象引用。
    pub fn token(&self) -> u64 {
        Rc::as_ptr(&self.inner) as *const () as usize as u64
    }
}

impl PartialEq for SizeTransform {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl fmt::Debug for SizeTransform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SizeTransform")
            .field("clip", &self.inner.clipValue)
            .finish_non_exhaustive()
    }
}

/// 对齐 `ContentTransform`。
///
/// Kotlin 的两个 `var` 成员都是可观察状态：`targetContentZIndex` 用 `mutableFloatStateOf`，
/// `sizeTransform` 由 `ContentTransform.using(sizeTransform)` 就地改写。
#[derive(Clone)]
pub struct ContentTransform {
    inner: Rc<ContentTransformInner>,
}

struct ContentTransformInner {
    targetContentEnter: EnterTransition,
    initialContentExit: ExitTransition,
    targetContentZIndex: MutableState<f32>,
    sizeTransform: RefCell<Option<SizeTransform>>,
}

impl ContentTransform {
    /// 对齐 `ContentTransform(targetContentEnter, initialContentExit, targetContentZIndex, sizeTransform)`。
    pub fn new(
        targetContentEnter: EnterTransition,
        initialContentExit: ExitTransition,
        targetContentZIndex: f32,
        sizeTransform: Option<SizeTransform>,
    ) -> Self {
        Self {
            inner: Rc::new(ContentTransformInner {
                targetContentEnter,
                initialContentExit,
                targetContentZIndex: mutableStateOf(targetContentZIndex),
                sizeTransform: RefCell::new(sizeTransform),
            }),
        }
    }

    /// 对齐 `ContentTransform.targetContentEnter`。
    pub fn targetContentEnter(&self) -> EnterTransition {
        self.inner.targetContentEnter.clone()
    }

    /// 对齐 `ContentTransform.initialContentExit`。
    pub fn initialContentExit(&self) -> ExitTransition {
        self.inner.initialContentExit.clone()
    }

    /// 对齐 `ContentTransform.targetContentZIndex`。
    pub fn targetContentZIndex(&self) -> f32 {
        self.inner.targetContentZIndex.get()
    }

    /// 写入 `targetContentZIndex`。
    pub fn setTargetContentZIndex(&self, value: f32) {
        self.inner.targetContentZIndex.set(value);
    }

    /// 对齐 `ContentTransform.sizeTransform`。
    pub fn sizeTransform(&self) -> Option<SizeTransform> {
        self.inner.sizeTransform.borrow().clone()
    }

    /// 对齐 `internal set` 的 `sizeTransform` 写入；对外一般经 [`using`] 使用。
    pub fn setSizeTransform(&self, value: Option<SizeTransform>) {
        *self.inner.sizeTransform.borrow_mut() = value;
    }

    /// 实例标识，对齐 Kotlin 的对象引用。
    pub fn token(&self) -> u64 {
        Rc::as_ptr(&self.inner) as *const () as usize as u64
    }
}

impl PartialEq for ContentTransform {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl fmt::Debug for ContentTransform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ContentTransform")
            .field("targetContentEnter", &self.inner.targetContentEnter)
            .field("initialContentExit", &self.inner.initialContentExit)
            .field("targetContentZIndex", &self.targetContentZIndex())
            .field("sizeTransform", &self.sizeTransform())
            .finish()
    }
}

/// 对齐 `infix fun EnterTransition.togetherWith(exit: ExitTransition): ContentTransform`。
pub fn togetherWith(enter: EnterTransition, exit: ExitTransition) -> ContentTransform {
    ContentTransform::new(
        enter,
        exit,
        DEFAULT_CONTENT_Z_INDEX,
        Some(SizeTransform::defaults()),
    )
}

/// 对齐 `object AnimatedContentDefaults`。
pub struct AnimatedContentDefaults;

impl AnimatedContentDefaults {
    /// 对齐 `SizeAnimationSpec`：`spring(StiffnessMediumLow, IntSize 阈值)`。
    pub fn sizeAnimationSpec() -> AnimationSpec<IntSize> {
        spring(
            DAMPING_RATIO_LOW_BOUNCY,
            STIFFNESS_MEDIUM_LOW,
            Some(IntSize::new(1, 1)),
        )
    }

    /// 对齐 `SizeTransform`（默认 `clip = true`）。
    pub fn sizeTransform() -> SizeTransform {
        SizeTransform::defaults()
    }

    /// 对齐 `ContentTransform`：延迟淡入 + 延迟缩放进场，配合淡出。
    pub fn contentTransform() -> ContentTransform {
        let enter = fadeIn(tween(220, 90, LINEAR_EASING), 0.0)
            + scaleIn(
                tween(220, 90, LINEAR_EASING),
                0.92,
                TransformOrigin::CENTER,
            );
        let exit = fadeOut(tween(90, 0, LINEAR_EASING), 0.0);
        togetherWith(enter, exit)
    }
}

/// 对齐 `AnimatedContentTransitionScope.SlideDirection`。
///
/// Kotlin 是 `value class SlideDirection(Int)`；这里用枚举表达同样的六个方向，
/// [`SlideDirection::value`] 保留原始编码便于与 Kotlin 对照。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SlideDirection {
    /// 向左。
    #[default]
    Left,
    /// 向右。
    Right,
    /// 向上。
    Up,
    /// 向下。
    Down,
    /// 起始边（随布局方向翻转）。
    Start,
    /// 结束边（随布局方向翻转）。
    End,
}

impl SlideDirection {
    /// 对齐 Kotlin `value class` 内部的 `value: Int`。
    pub fn value(&self) -> i32 {
        match self {
            SlideDirection::Left => 0,
            SlideDirection::Right => 1,
            SlideDirection::Up => 2,
            SlideDirection::Down => 3,
            SlideDirection::Start => 4,
            SlideDirection::End => 5,
        }
    }
}

/// 对齐 `AnimatedContentTransitionScope<S>`。
///
/// 克隆共享同一份底层状态；[`Self::pending`] 产生的副本只覆写 `initialState` /
/// `targetState`，等价于 Kotlin 的 `PendingAnimatedContentTransitionScope(by delegate)`。
#[derive(Clone)]
pub struct AnimatedContentTransitionScope<S: Clone + PartialEq + 'static> {
    inner: Rc<ScopeInner<S>>,
    /// 对齐 `PendingAnimatedContentTransitionScope` 的两个 override。
    segmentOverride: Option<(S, S)>,
}

struct ScopeInner<S: Clone + PartialEq + 'static> {
    transition: Transition<S>,
    contentAlignment: MutableState<Alignment>,
    layoutDirection: Cell<LayoutDirection>,
    measuredSize: MutableState<IntSize>,
    /// 对齐 `targetSizeMap: MutableMap<S, State<IntSize>>`。
    targetSizeMap: RefCell<Vec<(S, MutableState<IntSize>)>>,
    animatedSize: RefCell<Option<MutableState<IntSize>>>,
}

impl<S: Clone + PartialEq + 'static> AnimatedContentTransitionScope<S> {
    /// 对齐 `AnimatedContentTransitionScopeImpl(transition, contentAlignment, layoutDirection)`。
    fn new(
        transition: &Transition<S>,
        contentAlignment: Alignment,
        layoutDirection: LayoutDirection,
    ) -> Self {
        Self {
            inner: Rc::new(ScopeInner {
                transition: transition.clone(),
                contentAlignment: mutableStateOf(contentAlignment),
                layoutDirection: Cell::new(layoutDirection),
                measuredSize: mutableStateOf(intSizeZero()),
                targetSizeMap: RefCell::new(Vec::new()),
                animatedSize: RefCell::new(None),
            }),
            segmentOverride: None,
        }
    }

    /// 对齐 `PendingAnimatedContentTransitionScope(delegate, overrideInitialState, overrideTargetState)`。
    pub fn pending(&self, overrideInitialState: S, overrideTargetState: S) -> Self {
        Self {
            inner: self.inner.clone(),
            segmentOverride: Some((overrideInitialState, overrideTargetState)),
        }
    }

    /// 实例标识（共享状态标识；`pending` 副本与之相同，对齐 Kotlin 的对象委托）。
    pub fn token(&self) -> u64 {
        Rc::as_ptr(&self.inner) as *const () as usize as u64
    }

    /// 对齐 `AnimatedContentTransitionScopeImpl.initialState`。
    pub fn initialState(&self) -> S {
        match &self.segmentOverride {
            Some((initial, _)) => initial.clone(),
            None => self.inner.transition.segment().initialState,
        }
    }

    /// 对齐 `AnimatedContentTransitionScopeImpl.targetState`。
    pub fn targetState(&self) -> S {
        match &self.segmentOverride {
            Some((_, target)) => target.clone(),
            None => self.inner.transition.segment().targetState,
        }
    }

    /// 宿主过渡；始终读真实过渡（`slideOutOfContainer` 依赖它取目标尺寸）。
    pub fn transition(&self) -> &Transition<S> {
        &self.inner.transition
    }

    /// 对齐 `AnimatedContentTransitionScope.contentAlignment`。
    pub fn contentAlignment(&self) -> Alignment {
        self.inner.contentAlignment.get()
    }

    /// 写入 `contentAlignment`（Kotlin 里是 `override var`）。
    pub fn setContentAlignment(&self, value: Alignment) {
        self.inner.contentAlignment.set(value);
    }

    /// 当前布局方向。
    pub fn layoutDirection(&self) -> LayoutDirection {
        self.inner.layoutDirection.get()
    }

    /// 对齐 `internal var layoutDirection`。
    pub fn setLayoutDirection(&self, value: LayoutDirection) {
        self.inner.layoutDirection.set(value);
    }

    /// 对齐 `internal var measuredSize`。
    pub fn measuredSize(&self) -> IntSize {
        self.inner.measuredSize.get()
    }

    /// 回报内容的自然尺寸（Kotlin 由 `AnimatedContentMeasurePolicy` 写入）。
    pub fn setMeasuredSize(&self, value: IntSize) {
        self.inner.measuredSize.set(value);
    }

    /// 对齐 `internal var animatedSize`。
    pub fn animatedSize(&self) -> Option<IntSize> {
        self.inner.animatedSize.borrow().as_ref().map(|state| state.get())
    }

    /// 写入尺寸动画状态；`None` 表示回到观察模式。
    pub fn setAnimatedSize(&self, value: Option<MutableState<IntSize>>) {
        *self.inner.animatedSize.borrow_mut() = value;
    }

    /// 对齐 `private val currentSize get() = animatedSize?.value ?: measuredSize`。
    pub fn currentSize(&self) -> IntSize {
        self.animatedSize().unwrap_or_else(|| self.measuredSize())
    }

    /// 读取某状态已回报的尺寸，对齐 `targetSizeMap[state]?.value`。
    pub fn targetSizeOf(&self, state: &S) -> Option<IntSize> {
        self.inner
            .targetSizeMap
            .borrow()
            .iter()
            .find(|(key, _)| key == state)
            .map(|(_, size)| size.get())
    }

    /// 注册某状态的目标尺寸，对齐 `targetSizeMap[state] = scope.targetSize`。
    pub fn setTargetSize(&self, state: &S, size: MutableState<IntSize>) {
        let mut map = self.inner.targetSizeMap.borrow_mut();
        match map.iter_mut().find(|(key, _)| key == state) {
            Some(entry) => entry.1 = size,
            None => map.push((state.clone(), size)),
        }
    }

    /// 摘除某状态的目标尺寸，对齐 `targetSizeMap.remove(state)`。
    pub fn removeTargetSize(&self, state: &S) {
        self.inner
            .targetSizeMap
            .borrow_mut()
            .retain(|(key, _)| key != state);
    }

    /// 对齐 `infix fun ContentTransform.using(sizeTransform: SizeTransform?)`：
    /// 就地改写 `sizeTransform` 并返回同一个对象。
    pub fn using(
        &self,
        transform: &ContentTransform,
        sizeTransform: Option<SizeTransform>,
    ) -> ContentTransform {
        transform.setSizeTransform(sizeTransform);
        transform.clone()
    }

    /// 对齐 `private val SlideDirection.isLeft`。
    pub fn isLeft(&self, direction: SlideDirection) -> bool {
        let rtl = self.layoutDirection() == LayoutDirection::Rtl;
        match direction {
            SlideDirection::Left => true,
            SlideDirection::Start => !rtl,
            SlideDirection::End => rtl,
            _ => false,
        }
    }

    /// 对齐 `private val SlideDirection.isRight`。
    pub fn isRight(&self, direction: SlideDirection) -> bool {
        let rtl = self.layoutDirection() == LayoutDirection::Rtl;
        match direction {
            SlideDirection::Right => true,
            SlideDirection::Start => rtl,
            SlideDirection::End => !rtl,
            _ => false,
        }
    }

    /// 对齐 `private fun calculateOffset(fullSize, currentSize)`。
    pub fn calculateOffset(&self, fullSize: IntSize, currentSize: IntSize) -> IntOffset {
        self.contentAlignment()
            .align(fullSize, currentSize, LayoutDirection::Ltr)
    }

    /// 对齐 `slideIntoContainer(towards, animationSpec, initialOffset)`。
    pub fn slideIntoContainer<F>(
        &self,
        towards: SlideDirection,
        animationSpec: AnimationSpec<IntOffset>,
        initialOffset: F,
    ) -> EnterTransition
    where
        F: Fn(i32) -> i32 + 'static,
    {
        if self.isLeft(towards) {
            let host = self.clone();
            return slideInHorizontally(animationSpec, move |it| {
                let current = host.currentSize();
                let offset = host.calculateOffset(IntSize::new(it, it), current);
                initialOffset(current.width - offset.x)
            });
        }
        if self.isRight(towards) {
            let host = self.clone();
            return slideInHorizontally(animationSpec, move |it| {
                let offset = host.calculateOffset(IntSize::new(it, it), host.currentSize());
                initialOffset(-offset.x - it)
            });
        }
        if towards == SlideDirection::Up {
            let host = self.clone();
            return slideInVertically(animationSpec, move |it| {
                let current = host.currentSize();
                let offset = host.calculateOffset(IntSize::new(it, it), current);
                initialOffset(current.height - offset.y)
            });
        }
        if towards == SlideDirection::Down {
            let host = self.clone();
            return slideInVertically(animationSpec, move |it| {
                let offset = host.calculateOffset(IntSize::new(it, it), host.currentSize());
                initialOffset(-offset.y - it)
            });
        }
        EnterTransition::none()
    }

    /// 默认规格的 [`Self::slideIntoContainer`]（`initialOffset = { it }`）。
    pub fn slideIntoContainerDefaults(&self, towards: SlideDirection) -> EnterTransition {
        let spec = spring(
            DAMPING_RATIO_LOW_BOUNCY,
            STIFFNESS_LOW,
            Some(IntOffset::new(1, 1)),
        );
        self.slideIntoContainer(towards, spec, |it| it)
    }

    /// 对齐 `slideOutOfContainer(towards, animationSpec, targetOffset)`。
    pub fn slideOutOfContainer<F>(
        &self,
        towards: SlideDirection,
        animationSpec: AnimationSpec<IntOffset>,
        targetOffset: F,
    ) -> ExitTransition
    where
        F: Fn(i32) -> i32 + 'static,
    {
        // 注意：Kotlin 这里读的是真实过渡的目标状态尺寸。target 尺寸可能是 0（空内容）。
        if self.isLeft(towards) {
            let host = self.clone();
            return slideOutHorizontally(animationSpec, move |it| {
                let target = host.transition().targetState();
                let size = host.targetSizeOf(&target).unwrap_or_else(intSizeZero);
                let offset = host.calculateOffset(IntSize::new(it, it), size);
                targetOffset(-offset.x - it)
            });
        }
        if self.isRight(towards) {
            let host = self.clone();
            return slideOutHorizontally(animationSpec, move |it| {
                let target = host.transition().targetState();
                let size = host.targetSizeOf(&target).unwrap_or_else(intSizeZero);
                let offset = host.calculateOffset(IntSize::new(it, it), size);
                targetOffset(-offset.x + size.width)
            });
        }
        if towards == SlideDirection::Up {
            let host = self.clone();
            return slideOutVertically(animationSpec, move |it| {
                let target = host.transition().targetState();
                let size = host.targetSizeOf(&target).unwrap_or_else(intSizeZero);
                let offset = host.calculateOffset(IntSize::new(it, it), size);
                targetOffset(-offset.y - it)
            });
        }
        if towards == SlideDirection::Down {
            let host = self.clone();
            return slideOutVertically(animationSpec, move |it| {
                let target = host.transition().targetState();
                let size = host.targetSizeOf(&target).unwrap_or_else(intSizeZero);
                let offset = host.calculateOffset(IntSize::new(it, it), size);
                targetOffset(-offset.y + size.height)
            });
        }
        ExitTransition::none()
    }

    /// 默认规格的 [`Self::slideOutOfContainer`]（`targetOffset = { it }`）。
    pub fn slideOutOfContainerDefaults(&self, towards: SlideDirection) -> ExitTransition {
        let spec = spring(
            DAMPING_RATIO_LOW_BOUNCY,
            STIFFNESS_LOW,
            Some(IntOffset::new(1, 1)),
        );
        self.slideOutOfContainer(towards, spec, |it| it)
    }

    /// 对齐 `@Composable internal fun createSizeAnimationModifier(contentTransform): Modifier`。
    pub fn createSizeAnimationModifier(
        &self,
        contentTransform: &ContentTransform,
    ) -> SizeAnimation<S> {
        // Kotlin: `var shouldAnimateSize by remember(this) { mutableStateOf(false) }`。
        let shouldAnimateSize: MutableState<bool> =
            rememberWithKeys(&[self.token()], || mutableStateOf(false));
        let transition = &self.inner.transition;
        if transition.currentState() == transition.targetState() {
            shouldAnimateSize.set(false);
        } else if contentTransform.sizeTransform().is_some() {
            shouldAnimateSize.set(true);
        }
        if shouldAnimateSize.get() {
            let animation =
                transition.createDeferredAnimation(intSizeConverter(), "AnimatedContent size");
            // 对齐 `if (sizeTransform.value?.clip == false) Modifier else Modifier.clipToBounds()`。
            let clip = contentTransform
                .sizeTransform()
                .map_or(true, |transform| transform.clip());
            SizeAnimation {
                animateSize: true,
                clip,
                animation: Some(animation),
            }
        } else {
            self.setAnimatedSize(None);
            SizeAnimation {
                animateSize: false,
                clip: false,
                animation: None,
            }
        }
    }
}

impl<S: Clone + PartialEq + 'static> PartialEq for AnimatedContentTransitionScope<S> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
            && self.segmentOverride == other.segmentOverride
    }
}

impl<S: Clone + PartialEq + 'static> fmt::Debug for AnimatedContentTransitionScope<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnimatedContentTransitionScope")
            .field("currentSize", &self.currentSize())
            .field("contentAlignment", &self.contentAlignment())
            .field("layoutDirection", &self.layoutDirection())
            .finish_non_exhaustive()
    }
}

/// `createSizeAnimationModifier` 的产物（Kotlin 返回 `Modifier`）。
#[derive(Clone)]
pub struct SizeAnimation<S: Clone + PartialEq + 'static> {
    /// 对齐 `shouldAnimateSize`：为 `true` 时容器尺寸由动画驱动。
    pub animateSize: bool,
    /// 对齐 `Modifier.clipToBounds()`。
    pub clip: bool,
    /// 对齐 `SizeModifierElement.sizeAnimation`；`None` 表示观察模式。
    pub animation: Option<DeferredAnimation<S, IntSize>>,
}

impl<S: Clone + PartialEq + 'static> fmt::Debug for SizeAnimation<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SizeAnimation")
            .field("animateSize", &self.animateSize)
            .field("clip", &self.clip)
            .field("animation", &self.animation)
            .finish()
    }
}

/// 对齐 `sealed interface AnimatedContentScope : AnimatedVisibilityScope`。
///
/// Kotlin 里 `AnimatedContentScope` 没有新增成员，只是 `AnimatedVisibilityScope` 的子接口，
/// 因此这里同样是对 [`AnimatedVisibilityScope`] 的薄封装。
#[derive(Clone)]
pub struct AnimatedContentScope {
    visibility: crate::animated_visibility::AnimatedVisibilityScope,
}

impl AnimatedContentScope {
    /// 对齐 `AnimatedContentScopeImpl(animatedVisibilityScope)`。
    pub fn new(
        visibility: crate::animated_visibility::AnimatedVisibilityScope,
    ) -> Self {
        Self { visibility }
    }

    /// 被委托的可见性作用域。
    pub fn visibility(&self) -> &crate::animated_visibility::AnimatedVisibilityScope {
        &self.visibility
    }

    /// 对齐 `AnimatedVisibilityScope.transition`。
    pub fn transition(&self) -> &Transition<EnterExitState> {
        self.visibility.transition()
    }

    /// 对齐 `AnimatedVisibilityScope.animateEnterExit(enter, exit, label)`。
    pub fn animateEnterExit(
        &self,
        enter: EnterTransition,
        exit: ExitTransition,
        label: &str,
    ) -> EnterExitHandle {
        self.visibility.animateEnterExit(enter, exit, label)
    }

    /// 对齐 `AnimatedVisibilityScope.targetSize`。
    pub fn targetSize(&self) -> IntSize {
        self.visibility.targetSize()
    }

    /// 回报内容尺寸。
    pub fn setTargetSize(&self, size: IntSize) {
        self.visibility.setTargetSize(size);
    }

    /// 退出动画是否已结束。
    pub fn exitFinished(&self) -> bool {
        self.visibility.exitFinished()
    }
}

impl fmt::Debug for AnimatedContentScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnimatedContentScope")
            .field("visibility", &self.visibility)
            .finish()
    }
}

/// 一个正在显示（或正在退出）的状态条目，交给渲染层。
#[derive(Clone)]
pub struct AnimatedContentEntry<S: Clone + PartialEq + 'static> {
    /// 该条目对应的状态。
    pub state: S,
    /// `contentKey(state)`，可用作渲染层的稳定 key（对齐 Kotlin 的 `key(...)`）。
    pub key: u64,
    /// 内容的 enter/exit 属性；`None` 表示本轮不渲染该条目（对齐 Kotlin 未产出 `Layout`）。
    pub handle: Option<EnterExitHandle>,
    /// 对齐 `ZIndexModifierElement(specOnEnter.targetContentZIndex, stateForContent)`。
    pub zIndex: f32,
    /// 对齐 `ChildData.isTarget`：目标状态要先测量、最后放置。
    pub isTarget: bool,
    /// 对齐 `ChildData.isPendingTarget`。
    pub isPendingTarget: bool,
    /// 组是否仍存活（`AnimatedEnterExitImplKeyed` 返回了作用域）。
    pub composed: bool,
}

impl<S: Clone + PartialEq + fmt::Debug + 'static> fmt::Debug for AnimatedContentEntry<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnimatedContentEntry")
            .field("state", &self.state)
            .field("key", &self.key)
            .field("zIndex", &self.zIndex)
            .field("isTarget", &self.isTarget)
            .field("isPendingTarget", &self.isPendingTarget)
            .field("composed", &self.composed)
            .finish_non_exhaustive()
    }
}

/// [`AnimatedContent`] 容器句柄：保存跨帧的组合期状态。
pub struct AnimatedContent<S: Clone + PartialEq + 'static> {
    inner: Rc<AnimatedContentInner<S>>,
}

struct AnimatedContentInner<S: Clone + PartialEq + 'static> {
    transition: Transition<S>,
    rootScope: AnimatedContentTransitionScope<S>,
    /// 对齐 `val currentlyVisible = remember(this) { mutableStateListOf(currentState) }`。
    currentlyVisible: RefCell<Vec<S>>,
    /// 对齐 `SizeModifierNode.lastSize`（初值为 `UnspecifiedSize`）。
    lastSize: Cell<IntSize>,
    /// 本轮 `createSizeAnimationModifier` 的产物。
    sizeAnimation: RefCell<SizeAnimation<S>>,
    /// 对齐 `remember(pendingScope, rootScope, segment) { transitionSpec(...) }`。
    contentTransform: RefCell<Option<ContentTransform>>,
    /// 缓存上一次的 segment，用于生成 remember key 的代际。
    segment: RefCell<Option<Segment<S>>>,
    segmentGeneration: Cell<u64>,
    /// 本轮渲染条目。
    entries: RefCell<Vec<AnimatedContentEntry<S>>>,
    /// 本轮 [`AnimatedContent::measure`] 得出的容器尺寸。
    measuredContainerSize: Cell<IntSize>,
    isDeferred: bool,
    label: String,
}

impl<S: Clone + PartialEq + 'static> AnimatedContent<S> {
    fn new(
        transition: &Transition<S>,
        contentAlignment: Alignment,
        isDeferred: bool,
        label: &str,
    ) -> Self {
        let rootScope =
            AnimatedContentTransitionScope::new(transition, contentAlignment, LayoutDirection::Ltr);
        Self {
            inner: Rc::new(AnimatedContentInner {
                transition: transition.clone(),
                rootScope,
                currentlyVisible: RefCell::new(vec![transition.currentState()]),
                lastSize: Cell::new(unspecifiedSize()),
                sizeAnimation: RefCell::new(SizeAnimation {
                    animateSize: false,
                    clip: false,
                    animation: None,
                }),
                contentTransform: RefCell::new(None),
                segment: RefCell::new(None),
                segmentGeneration: Cell::new(0),
                entries: RefCell::new(Vec::new()),
                measuredContainerSize: Cell::new(intSizeZero()),
                isDeferred,
                label: label.to_string(),
            }),
        }
    }

    /// 容器标识。
    pub fn token(&self) -> u64 {
        Rc::as_ptr(&self.inner) as *const () as usize as u64
    }

    /// 容器标签。
    pub fn label(&self) -> &str {
        &self.inner.label
    }

    /// 宿主过渡。
    pub fn transition(&self) -> &Transition<S> {
        &self.inner.transition
    }

    /// 容器作用域（尺寸动画与对齐信息都挂在它上面）。
    pub fn scope(&self) -> &AnimatedContentTransitionScope<S> {
        &self.inner.rootScope
    }

    /// 当前可见的状态列表（目标状态总在末尾）。
    pub fn currentlyVisible(&self) -> Vec<S> {
        self.inner.currentlyVisible.borrow().clone()
    }

    /// 本轮的渲染条目。
    pub fn entries(&self) -> Vec<AnimatedContentEntry<S>> {
        self.inner.entries.borrow().clone()
    }

    /// 本轮的 `ContentTransform`（`transitionSpec` 的求值结果）。
    pub fn contentTransform(&self) -> Option<ContentTransform> {
        self.inner.contentTransform.borrow().clone()
    }

    /// 是否裁剪到容器尺寸，对齐 `Modifier.clipToBounds()`。
    pub fn clip(&self) -> bool {
        self.inner.sizeAnimation.borrow().clip
    }

    /// 本轮测量出的容器尺寸。
    pub fn size(&self) -> IntSize {
        self.inner.measuredContainerSize.get()
    }

    /// 对齐 `SizeModifierNode.measure`：用内容的自然尺寸换取容器尺寸。
    ///
    /// 观察模式（无尺寸动画）直接返回自然尺寸；动画模式则推进尺寸动画并写回
    /// `scope.animatedSize`。
    pub fn measure(&self, contentSize: IntSize) -> IntSize {
        let animation = self.inner.sizeAnimation.borrow().animation.clone();
        let transform = self.inner.contentTransform.borrow().clone();
        let rootScope = self.inner.rootScope.clone();
        let size = match animation {
            None => {
                // Observing mode
                self.inner.lastSize.set(contentSize);
                contentSize
            }
            Some(animation) => {
                let scope = rootScope.clone();
                let valueScope = rootScope.clone();
                let last = self.inner.lastSize.get();
                let state = animation.animate(
                    move |segment: &Segment<S>| {
                        let initial = initialSizeOf(&scope, segment, last, contentSize);
                        let target = scope
                            .targetSizeOf(&segment.targetState)
                            .unwrap_or_else(intSizeZero);
                        transform
                            .as_ref()
                            .and_then(|transform| transform.sizeTransform())
                            .map(|sizeTransform| {
                                sizeTransform.createAnimationSpec(&initial, &target)
                            })
                            .unwrap_or_else(|| AnimatedContentDefaults::sizeAnimationSpec())
                    },
                    move |state: &S| {
                        // Animate from the approach size to the lookahead size.
                        if *state == valueScope.initialState() {
                            lastContinuousSizeOrDefault(last, contentSize)
                        } else {
                            valueScope.targetSizeOf(state).unwrap_or_else(intSizeZero)
                        }
                    },
                );
                rootScope.setAnimatedSize(Some(state.asState()));
                let value = state.value();
                self.inner.lastSize.set(value);
                value
            }
        };
        self.inner.measuredContainerSize.set(size);
        size
    }

    /// 离开组合时清空可见列表与尺寸映射，对齐 Kotlin 的组销毁。
    pub fn dispose(&self) {
        self.inner.currentlyVisible.borrow_mut().clear();
        self.inner.rootScope.setAnimatedSize(None);
        *self.inner.contentTransform.borrow_mut() = None;
        *self.inner.entries.borrow_mut() = Vec::new();
    }

    /// 对齐 `@Composable internal fun <S> Transition<S>.AnimatedContentImpl(...)` 的组合期。
    fn update<Content>(
        &self,
        transitionSpec: &TransitionSpecFn<S>,
        contentAlignment: Alignment,
        contentKey: &ContentKeyFn<S>,
        content: &Content,
    ) where
        Content: Fn(&AnimatedContentScope, &S, &EnterExitHandle),
    {
        let transition = &self.inner.transition;
        let currentState = transition.currentState();
        let targetState = transition.targetState();
        let pending = transition.pendingTargetState();
        let segment = transition.segment();
        let rootScope = self.inner.rootScope.clone();

        self.maintainVisible(
            &currentState,
            &targetState,
            &pending,
            contentKey,
            contentAlignment,
        );

        // 对齐 `pendingScope = remember(localPendingTargetState) { ... }`。
        // 仅在存在 pending 时登记，因此单独开域，避免条件注册让后续槽位错位。
        let pendingScope: Option<AnimatedContentTransitionScope<S>> = pending.as_ref().map(|state| {
            let key = (contentKey)(state);
            let token = transition.token();
            let scopeKey = crate::slots::mixKeys(&[self.token(), key, 2]);
            crate::slots::inSlotScope(scopeKey, {
                let base = rootScope.clone();
                let initial = targetState.clone();
                let target = state.clone();
                move || rememberWithKeys(&[token, key], move || base.pending(initial, target))
            })
        });

        let visible = self.inner.currentlyVisible.borrow().clone();
        let mut entries = Vec::with_capacity(visible.len());
        for stateForContent in visible.iter() {
            let key = (contentKey)(stateForContent);
            let isPending = pending.as_ref() == Some(stateForContent);
            // 每个条目独立的槽位空间（对齐 Kotlin 的 per-item group）：条目增减不会
            // 让兄弟条目的 remember / effect 错位。
            let entryScope = crate::slots::mixKeys(&[self.token(), key, 3]);
            let entry = crate::slots::inSlotScope(entryScope, || {
                let specOnEnter: ContentTransform = rememberWithKeys(
                    &[key, isPending as u64],
                    {
                        let spec = Rc::clone(transitionSpec);
                        let root = rootScope.clone();
                        let pendingScope = pendingScope.clone();
                        let initial = segment.initialState.clone();
                        let target = segment.targetState.clone();
                        let state = stateForContent.clone();
                        move || {
                            if isPending {
                                if let Some(scope) = pendingScope {
                                    return (spec)(&scope);
                                }
                            }
                            if state != initial && state != target {
                                return (spec)(&root.pending(initial, state));
                            }
                            (spec)(&root)
                        }
                    },
                );
                // NOTE: 同一条目的 enter 与 exit 用的 spec 不同，与 Kotlin 一致。
                let exit: ExitTransition = rememberWithKeys(
                    &[key, (segment.targetState == *stateForContent) as u64, isPending as u64],
                    {
                        let spec = Rc::clone(transitionSpec);
                        let root = rootScope.clone();
                        let pendingScope = pendingScope.clone();
                        let initial = segment.initialState.clone();
                        let segTarget = segment.targetState.clone();
                        let state = stateForContent.clone();
                        move || {
                            if segTarget == state || (isPending && pendingScope.is_some()) {
                                return ExitTransition::none();
                            }
                            if state != initial && state != segTarget {
                                let scope = root.pending(state, initial);
                                return (spec)(&scope).initialContentExit();
                            }
                            (spec)(&root).initialContentExit()
                        }
                    },
                );
                let hold = exit.config.hold;
                let isTarget = *stateForContent == targetState;
                let isPendingTarget = pending.as_ref().is_some_and(|pendingState| {
                    let pendingKey = (contentKey)(pendingState);
                    pendingKey == key
                        && pendingKey != (contentKey)(&targetState)
                        && pendingKey != (contentKey)(&currentState)
                });
                // 对齐 `forceVisible = this is DeferredTransition && index >= size - Max...`。
                let forceVisible = self.inner.isDeferred
                    && visible
                        .iter()
                        .position(|state| state == stateForContent)
                        .is_some_and(|index| index + MAX_INTERRUPTION_RETENTION >= visible.len());
                let enter = specOnEnter.targetContentEnter();
                let scope = AnimatedEnterExitImplKeyed(
                    transition,
                    &[key],
                    move |state: &S| state == stateForContent,
                    enter.clone(),
                    exit.clone(),
                    move |current: EnterExitState, target: EnterExitState| {
                        current == EnterExitState::PostExit
                            && target == EnterExitState::PostExit
                            && !hold
                    },
                    forceVisible,
                    |visibility, handle| {
                        // 对齐 `DisposableEffect(this, stateForContent) { onDispose { ... } }`。
                        let holder = self.clone();
                        let removed = stateForContent.clone();
                        let removedForMap = stateForContent.clone();
                        disposableEffectUnit(&[key], move || {
                            holder
                                .inner
                                .currentlyVisible
                                .borrow_mut()
                                .retain(|other| other != &removed);
                            holder.inner.rootScope.removeTargetSize(&removedForMap);
                        });
                        // 对齐 `rootScope.targetSizeMap[stateForContent] = scope.targetSize`。
                        rootScope.setTargetSize(stateForContent, visibility.targetSizeState());
                        let scope = AnimatedContentScope::new(visibility.clone());
                        content(&scope, stateForContent, handle);
                    },
                );
                let composed = scope.is_some();
                let handle = scope.and_then(|scope| scope.builtinHandle());
                AnimatedContentEntry {
                    state: stateForContent.clone(),
                    key,
                    handle,
                    zIndex: specOnEnter.targetContentZIndex(),
                    isTarget,
                    isPendingTarget,
                    composed,
                }
            });
            entries.push(entry);
        }
        *self.inner.entries.borrow_mut() = entries;

        let specKey = pendingScope
            .as_ref()
            .map(|scope| scope.token())
            .unwrap_or_else(|| rootScope.token());
        let segmentKey = self.segmentKey(&segment);
        // 收尾段（contentTransform + 尺寸动画）同样单独开域：前面的条目登记不再影响它的下标。
        crate::slots::inSlotScope(crate::slots::mixKeys(&[self.token(), 4]), || {
            // 对齐 `val contentTransform = remember(pendingScope, rootScope, segment) { ... }`。
            let contentTransform: ContentTransform = rememberWithKeys(
                &[transition.token(), specKey, segmentKey],
                {
                    let spec = Rc::clone(transitionSpec);
                    let root = rootScope.clone();
                    let pendingScope = pendingScope.clone();
                    move || match &pendingScope {
                        Some(scope) => (spec)(scope),
                        None => (spec)(&root),
                    }
                },
            );
            *self.inner.contentTransform.borrow_mut() = Some(contentTransform.clone());
            let sizeAnimation = rootScope.createSizeAnimationModifier(&contentTransform);
            *self.inner.sizeAnimation.borrow_mut() = sizeAnimation;
        });
    }

    /// 把 segment 的变化翻译成 remember key：内容不变时复用缓存的 `ContentTransform`。
    fn segmentKey(&self, segment: &Segment<S>) -> u64 {
        let mut cached = self.inner.segment.borrow_mut();
        let same = cached.as_ref().is_some_and(|prev| prev == segment);
        if !same {
            *cached = Some(segment.clone());
            let next = self.inner.segmentGeneration.get() + 1;
            self.inner.segmentGeneration.set(next);
        }
        self.inner.segmentGeneration.get()
    }

    /// 对齐 `AnimatedContentImpl` 里对 `currentlyVisible` 的三段维护。
    fn maintainVisible(
        &self,
        currentState: &S,
        targetState: &S,
        pending: &Option<S>,
        contentKey: &ContentKeyFn<S>,
        contentAlignment: Alignment,
    ) {
        let rootScope = self.inner.rootScope.clone();
        let mut visible = self.inner.currentlyVisible.borrow_mut();
        // 工具可以直接改 currentState：此时清掉全部内容，只留新的 current/target。
        if !visible.iter().any(|state| state == currentState) {
            visible.clear();
            visible.push(currentState.clone());
        }
        if currentState == targetState && pending.is_none() {
            if visible.len() != 1 || visible[0] != *currentState {
                visible.clear();
                visible.push(currentState.clone());
            }
            // TODO: 动画过程中是否允许改 contentAlignment（Kotlin 原注释）。
            rootScope.setContentAlignment(contentAlignment);
        }
        if let Some(pendingState) = pending.as_ref() {
            if pendingState != currentState {
                let pendingKey = (contentKey)(pendingState);
                if pendingKey != (contentKey)(targetState) {
                    // Replace the target with the same key if any.
                    match visible
                        .iter()
                        .position(|state| (contentKey)(state) == pendingKey)
                    {
                        None => visible.push(pendingState.clone()),
                        Some(index) => {
                            if visible[index] != *pendingState {
                                visible[index] = pendingState.clone();
                            }
                        }
                    }
                }
            }
        }
        // 目标状态总在列表末尾，因此它的内容排在最后（除非指定了 zIndex）。
        if currentState != targetState {
            let targetKey = (contentKey)(targetState);
            match visible
                .iter()
                .position(|state| (contentKey)(state) == targetKey)
            {
                None => visible.push(targetState.clone()),
                Some(index) => {
                    if visible[index] != *targetState || index != visible.len() - 1 {
                        visible.remove(index);
                        visible.push(targetState.clone());
                    }
                }
            }
        }
    }
}

impl<S: Clone + PartialEq + 'static> Clone for AnimatedContent<S> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<S: Clone + PartialEq + 'static> PartialEq for AnimatedContent<S> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl<S: Clone + PartialEq + 'static> fmt::Debug for AnimatedContent<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnimatedContent")
            .field("label", &self.inner.label)
            .field("visible", &self.inner.currentlyVisible.borrow().len())
            .field("size", &self.inner.measuredContainerSize.get())
            .finish_non_exhaustive()
    }
}

/// 尺寸动画的初始值：`lastContinuousSizeOrDefault(currentSize)` 或该状态已回报的尺寸。
fn initialSizeOf<S: Clone + PartialEq + 'static>(
    scope: &AnimatedContentTransitionScope<S>,
    segment: &Segment<S>,
    last: IntSize,
    currentSize: IntSize,
) -> IntSize {
    if segment.initialState == scope.initialState() {
        lastContinuousSizeOrDefault(last, currentSize)
    } else {
        scope
            .targetSizeOf(&segment.initialState)
            .unwrap_or_else(intSizeZero)
    }
}

/// 对齐 `private fun lastContinuousSizeOrDefault(default: IntSize)`。
fn lastContinuousSizeOrDefault(last: IntSize, default: IntSize) -> IntSize {
    if last == unspecifiedSize() {
        default
    } else {
        last
    }
}

/// 默认 `contentKey`：状态的哈希，对齐 Kotlin 的对象相等等价物（默认 `{ it }`）。
pub fn defaultContentKey<S: Hash + 'static>() -> ContentKeyFn<S> {
    Rc::new(|state| hashOf(state))
}

/// 默认 `transitionSpec`：`{ AnimatedContentDefaults.ContentTransform }`。
pub fn defaultTransitionSpec<S: Clone + PartialEq + 'static>() -> TransitionSpecFn<S> {
    Rc::new(|_| AnimatedContentDefaults::contentTransform())
}

/// 状态哈希，对齐 Kotlin 用对象本身作 key 的语义。
fn hashOf<T: Hash>(state: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    state.hash(&mut hasher);
    hasher.finish()
}

/// 对齐 `@Composable internal fun <S> Transition<S>.AnimatedContentImpl(...)`。
///
/// 三个函数参数已擦除为 [`TransitionSpecFn`] / [`ContentKeyFn`]，便于在 `remember`
/// 闭包里复用；常规调用请用下方的 [`AnimatedContent`] 等入口。
pub fn AnimatedContentImpl<S, Content>(
    transition: &Transition<S>,
    transitionSpec: TransitionSpecFn<S>,
    contentAlignment: Alignment,
    contentKey: ContentKeyFn<S>,
    isDeferred: bool,
    label: &str,
    content: Content,
) -> AnimatedContent<S>
where
    S: Clone + PartialEq + 'static,
    Content: Fn(&AnimatedContentScope, &S, &EnterExitHandle),
{
    // 对齐 `remember(this) { AnimatedContentTransitionScopeImpl(...) }` 与
    // `remember(this) { mutableStateListOf(currentState) }`：两者共用容器实例。
    let container = rememberWithKeys(
        &[transition.token()],
        {
            let transition = transition.clone();
            let label = label.to_string();
            move || AnimatedContent::new(&transition, contentAlignment, isDeferred, &label)
        },
    );
    // 容器自己的槽位空间：`update` 里的 `contentTransform` / `shouldAnimateSize` 等 remember
    // 与条目一起受过渡条目数量变化的影响，这里按容器标识派生独立作用域。
    let slotKey = container.token();
    let updater = container.clone();
    crate::slots::inSlotScope(slotKey, move || {
        updater.update(&transitionSpec, contentAlignment, &contentKey, &content)
    });
    // 离开组合时清空可见列表与 targetSizeMap，对齐 Kotlin 的组销毁。
    let token = container.token();
    let disposer = container.clone();
    crate::slots::inSlotScope(
        crate::slots::mixKeys(&[token, 1]),
        move || disposableEffectUnit(&[token], move || disposer.dispose()),
    );
    container
}

/// 对齐 `Transition<S>.AnimatedContent(...)`（默认 `transitionSpec` / `contentKey`）。
pub fn TransitionAnimatedContent<S, Content>(
    transition: &Transition<S>,
    contentAlignment: Alignment,
    label: &str,
    content: Content,
) -> AnimatedContent<S>
where
    S: Clone + PartialEq + Hash + 'static,
    Content: Fn(&AnimatedContentScope, &S, &EnterExitHandle),
{
    AnimatedContentImpl(
        transition,
        defaultTransitionSpec::<S>(),
        contentAlignment,
        defaultContentKey::<S>(),
        false,
        label,
        content,
    )
}

/// 完全控制 `transitionSpec` / `contentKey` 的 [`TransitionAnimatedContent`]。
pub fn TransitionAnimatedContentWith<S, Spec, Key, Content>(
    transition: &Transition<S>,
    transitionSpec: Spec,
    contentAlignment: Alignment,
    contentKey: Key,
    isDeferred: bool,
    label: &str,
    content: Content,
) -> AnimatedContent<S>
where
    S: Clone + PartialEq + 'static,
    Spec: Fn(&AnimatedContentTransitionScope<S>) -> ContentTransform + 'static,
    Key: Fn(&S) -> u64 + 'static,
    Content: Fn(&AnimatedContentScope, &S, &EnterExitHandle),
{
    AnimatedContentImpl(
        transition,
        Rc::new(transitionSpec),
        contentAlignment,
        Rc::new(contentKey),
        isDeferred,
        label,
        content,
    )
}

/// 对齐 `DeferredTransition<S>.DeferredAnimatedContent(...)`。
///
/// 本工程的 [`Transition`] 不区分子类型，`isDeferred` 在此入口被显式置为 `true`，
/// 对应 Kotlin 的 `this is DeferredTransition`（中断保留 `forceVisible`）判定。
pub fn DeferredAnimatedContent<S, Content>(
    transition: &Transition<S>,
    contentAlignment: Alignment,
    label: &str,
    content: Content,
) -> AnimatedContent<S>
where
    S: Clone + PartialEq + Hash + 'static,
    Content: Fn(&AnimatedContentScope, &S, &EnterExitHandle),
{
    AnimatedContentImpl(
        transition,
        defaultTransitionSpec::<S>(),
        contentAlignment,
        defaultContentKey::<S>(),
        true,
        label,
        content,
    )
}

/// 对齐 `AnimatedContent(targetState, transitionSpec, contentAlignment, label, contentKey, content)`。
pub fn AnimatedContent<S, Content>(
    targetState: S,
    contentAlignment: Alignment,
    label: &str,
    content: Content,
) -> AnimatedContent<S>
where
    S: Clone + PartialEq + Hash + 'static,
    Content: Fn(&AnimatedContentScope, &S, &EnterExitHandle),
{
    let transition = updateTransition(targetState, Some(label));
    TransitionAnimatedContent(&transition, contentAlignment, label, content)
}

/// 完全控制 `transitionSpec` / `contentKey` 的 [`AnimatedContent`]。
pub fn AnimatedContentWith<S, Spec, Key, Content>(
    targetState: S,
    transitionSpec: Spec,
    contentAlignment: Alignment,
    contentKey: Key,
    label: &str,
    content: Content,
) -> AnimatedContent<S>
where
    S: Clone + PartialEq + 'static,
    Spec: Fn(&AnimatedContentTransitionScope<S>) -> ContentTransform + 'static,
    Key: Fn(&S) -> u64 + 'static,
    Content: Fn(&AnimatedContentScope, &S, &EnterExitHandle),
{
    let transition = updateTransition(targetState, Some(label));
    TransitionAnimatedContentWith(
        &transition,
        transitionSpec,
        contentAlignment,
        contentKey,
        false,
        label,
        content,
    )
}
