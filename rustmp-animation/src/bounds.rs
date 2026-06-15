//! 对齐 `androidx.compose.animation.AnimationModifier.kt`（`Modifier.animateContentSize`）、
//! `SharedTransitionScope.kt` 的 `BoundsTransform`、`AnimateBoundsModifier.kt` 的
//! `BoundsTransformDeferredAnimation`。
//!
//! Kotlin 这三者都挂在 `Modifier` 上：真正的尺寸/位置动画发生在
//! `LayoutModifierNode::measure` / `ApproachLayoutModifierNode` 里，依赖 `Constraints`、
//! `LookaheadScope` 的双轨测量与 `LayoutCoordinates`。本工程没有 Layout 体系，因此这里落成
//! 「组合期句柄 + 显式回报」的近似层：
//! - 调用方每轮把观察到的自然尺寸/边界喂给 [`AnimateContentSize::measure`]、
//!   [`BoundsAnimation::updateTargetSize`] / [`BoundsAnimation::updateTargetOffset`]；
//! - 句柄输出动画后的尺寸、偏移与是否空闲，由调用方应用到渲染层。
//!
//! 有意未移植：
//! - `Constraints.constrain`：约束夹紧交给调用方，本层不建模 constraints；
//! - `isLookingAhead` / `lookaheadConstraints` 双轨测量：统一按单轨；
//! - `introducesMotionFrameOfReference` 的滚动祖先补偿（`additionalOffset`）：恒为 `Offset.Zero`；
//! - `TextMeasurer` / `LocalDensity` / `LookaheadAnimationVisualDebugHelper` 等绘制侧依赖。

use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::Rc;

use rustmp_runtime::prelude::{disposableEffectUnit, mutableStateOf, remember, sideEffect};
use rustmp_runtime::runtime::MutableState;

use crate::core::{
    endBlock, spring, AnimationEndReason, AnimationResult, AnimationSpec, Animatable, AnimateAsState,
    Alignment, ConverterRef, DAMPING_RATIO_NO_BOUNCY, IntOffset, IntSize, LayoutDirection, Offset,
    PX_VISIBILITY_THRESHOLD, Rect, RectVectorConverter, Size, STIFFNESS_MEDIUM_LOW,
};
use crate::enter_exit::intSizeConverter;

/// 对齐 `Rect.VisibilityThreshold`：`Rect(Offset.Zero, Size(PxVisibilityThreshold, ...))`。
pub fn rectVisibilityThreshold() -> Rect {
    Rect::new(0.0, 0.0, PX_VISIBILITY_THRESHOLD, PX_VISIBILITY_THRESHOLD)
}

/// 对齐 `IntSize.VisibilityThreshold`。
pub fn intSizeVisibilityThreshold() -> IntSize {
    IntSize::new(1, 1)
}

/// `Rect.VectorConverter`。
pub fn rectConverter() -> ConverterRef<Rect> {
    Rc::new(RectVectorConverter)
}

/// 对齐 `Size.Unspecified`（NaN 分量）。
pub fn unspecifiedSize() -> Size {
    Size::new(f32::NAN, f32::NAN)
}

/// 对齐 `Size.isSpecified`。
pub fn isSpecifiedSize(size: Size) -> bool {
    !size.width.is_nan() && !size.height.is_nan()
}

/// 对齐 `Offset.Unspecified`（NaN 分量）。
pub fn unspecifiedOffset() -> Offset {
    Offset::new(f32::NAN, f32::NAN)
}

/// 对齐 `Offset.isSpecified`。
pub fn isSpecifiedOffset(offset: Offset) -> bool {
    !offset.x.is_nan() && !offset.y.is_nan()
}

/// 对齐 `Size.roundToIntSize()`。
fn roundToIntSize(size: Size) -> IntSize {
    IntSize::new(size.width.round() as i32, size.height.round() as i32)
}

/// 对齐 `Offset.round()`。
fn roundToIntOffset(offset: Offset) -> IntOffset {
    IntOffset::new(offset.x.round() as i32, offset.y.round() as i32)
}

/// 对齐 `Rect(position, size)`。
fn rectOf(position: Offset, size: Size) -> Rect {
    Rect::new(
        position.x,
        position.y,
        position.x + size.width,
        position.y + size.height,
    )
}

/// 对齐 `SharedTransitionDefaults.DefaultSpring` / `DefaultBoundsTransform` 的规格。
///
/// Kotlin 两处取值完全一致（`dampingRatio` 默认为 `DampingRatioNoBouncy`）：
/// `spring(stiffness = StiffnessMediumLow, visibilityThreshold = Rect.VisibilityThreshold)`。
pub fn defaultBoundsAnimationSpec() -> AnimationSpec<Rect> {
    spring(
        DAMPING_RATIO_NO_BOUNCY,
        STIFFNESS_MEDIUM_LOW,
        Some(rectVisibilityThreshold()),
    )
}

/// 对齐 `BoundsTransform`（`fun interface`）。
///
/// 与 [`crate::animated_content::SizeTransform`] 一样做成引用语义句柄，比较按对象身份。
#[derive(Clone)]
pub struct BoundsTransform {
    inner: Rc<BoundsTransformInner>,
}

struct BoundsTransformInner {
    create: Rc<dyn Fn(&Rect, &Rect) -> AnimationSpec<Rect>>,
}

impl BoundsTransform {
    /// 对齐 `BoundsTransform { initialBounds, targetBounds -> ... }`。
    pub fn new<F>(create: F) -> Self
    where
        F: Fn(&Rect, &Rect) -> AnimationSpec<Rect> + 'static,
    {
        Self {
            inner: Rc::new(BoundsTransformInner {
                create: Rc::new(create),
            }),
        }
    }

    /// 对齐 `BoundsTransform.createAnimationSpec(initialBounds, targetBounds)`。
    pub fn createAnimationSpec(&self, initialBounds: &Rect, targetBounds: &Rect) -> AnimationSpec<Rect> {
        (self.inner.create)(initialBounds, targetBounds)
    }

    /// 默认变换，对齐 `DefaultBoundsTransform`。
    pub fn defaults() -> Self {
        Self::new(|_, _| defaultBoundsAnimationSpec())
    }

    /// 实例标识，对齐 Kotlin 的对象引用。
    pub fn token(&self) -> u64 {
        Rc::as_ptr(&self.inner) as *const () as usize as u64
    }
}

impl Default for BoundsTransform {
    fn default() -> Self {
        BoundsTransform::defaults()
    }
}

impl PartialEq for BoundsTransform {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl fmt::Debug for BoundsTransform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BoundsTransform")
            .field("token", &self.token())
            .finish()
    }
}

/// 对齐 `private val DefaultBoundsTransform`。
pub fn defaultBoundsTransform() -> BoundsTransform {
    BoundsTransform::defaults()
}

/// 对齐 `BoundsTransformDeferredAnimation`：把「目标尺寸 + 目标位置」的离散变化
/// 转成一段 `Animatable<Rect>` 动画。
///
/// 与 Kotlin 一致的关键点：
/// - 目标尺寸/位置只在**取整后不同**时才标记 pending（避免亚像素抖动触发动画）；
/// - 首轮没有 current 时直接采用上报值，不触发动画（Kotlin 靠 `isPending` 初始为 false）；
/// - `boundsTransform` 只在动画初始化时调用一次，打断续跑不参与。
#[derive(Clone)]
pub struct BoundsAnimation {
    inner: Rc<BoundsAnimationInner>,
}

struct BoundsAnimationInner {
    boundsTransform: RefCell<BoundsTransform>,
    animatable: RefCell<Option<Animatable<Rect>>>,
    targetSize: Cell<Size>,
    targetOffset: Cell<Offset>,
    currentSize: Cell<Size>,
    currentPosition: Cell<Offset>,
    isPending: Cell<bool>,
    label: String,
}

impl BoundsAnimation {
    /// 对齐 `BoundsTransformDeferredAnimation()` 构造 + 可选的 `boundsTransform`。
    pub fn new(boundsTransform: Option<BoundsTransform>, label: &str) -> Self {
        Self {
            inner: Rc::new(BoundsAnimationInner {
                boundsTransform: RefCell::new(boundsTransform.unwrap_or_default()),
                animatable: RefCell::new(None),
                targetSize: Cell::new(unspecifiedSize()),
                targetOffset: Cell::new(unspecifiedOffset()),
                currentSize: Cell::new(unspecifiedSize()),
                currentPosition: Cell::new(unspecifiedOffset()),
                isPending: Cell::new(false),
                label: label.to_string(),
            }),
        }
    }

    /// 替换 `boundsTransform`（Kotlin 由 node 的 `var boundsTransform` 承担）。
    pub fn setBoundsTransform(&self, boundsTransform: BoundsTransform) {
        let current = self.inner.boundsTransform.borrow().token();
        if current != boundsTransform.token() {
            *self.inner.boundsTransform.borrow_mut() = boundsTransform;
        }
    }

    /// 当前的 `boundsTransform`。
    pub fn boundsTransform(&self) -> BoundsTransform {
        self.inner.boundsTransform.borrow().clone()
    }

    /// 对齐 `updateTargetSize(size)`。
    pub fn updateTargetSize(&self, size: Size) {
        let previous = self.inner.targetSize.get();
        if isSpecifiedSize(previous) && roundToIntSize(previous) != roundToIntSize(size) {
            self.inner.isPending.set(true);
        }
        self.inner.targetSize.set(size);
        if !isSpecifiedSize(self.inner.currentSize.get()) {
            self.inner.currentSize.set(size);
        }
    }

    /// 对齐 `updateTargetOffset(offset)`。
    pub fn updateTargetOffset(&self, offset: Offset) {
        let previous = self.inner.targetOffset.get();
        if isSpecifiedOffset(previous) && roundToIntOffset(previous) != roundToIntOffset(offset) {
            self.inner.isPending.set(true);
        }
        self.inner.targetOffset.set(offset);
        if !isSpecifiedOffset(self.inner.currentPosition.get()) {
            self.inner.currentPosition.set(offset);
        }
    }

    /// 对齐 `updateCurrentBounds(position, size)`：非 lookahead（实际渲染）侧的回报。
    pub fn updateCurrentBounds(&self, position: Offset, size: Size) {
        self.inner.currentPosition.set(position);
        self.inner.currentSize.set(size);
    }

    /// 对齐 `currentBounds`。
    pub fn currentBounds(&self) -> Option<Rect> {
        let position = self.inner.currentPosition.get();
        let size = self.inner.currentSize.get();
        (isSpecifiedOffset(position) && isSpecifiedSize(size)).then(|| rectOf(position, size))
    }

    /// 对齐 `targetSize` / `targetOffset` 合成的目标矩形。
    pub fn targetBounds(&self) -> Option<Rect> {
        let offset = self.inner.targetOffset.get();
        let size = self.inner.targetSize.get();
        (isSpecifiedOffset(offset) && isSpecifiedSize(size)).then(|| rectOf(offset, size))
    }

    /// 对齐 `isIdle`：既没有待启动的动画，也没有在跑的动画。
    pub fn isIdle(&self) -> bool {
        !self.inner.isPending.get() && !self.isRunning()
    }

    /// 动画是否在跑。
    pub fn isRunning(&self) -> bool {
        self.inner
            .animatable
            .borrow()
            .as_ref()
            .map(|animatable| animatable.isRunning())
            .unwrap_or(false)
    }

    /// 对齐 `animate(...)` 的返回值：有动画时给动画值，否则给目标值/零矩形。
    pub fn value(&self) -> Rect {
        self.inner
            .animatable
            .borrow()
            .as_ref()
            .map(|animatable| animatable.value())
            .unwrap_or_else(|| self.targetBounds().unwrap_or_default())
    }

    /// 对齐 `val value: Rect?`：空闲时返回 `None`，表示无需覆盖渲染层。
    pub fn bounds(&self) -> Option<Rect> {
        (!self.isIdle()).then(|| self.value())
    }

    /// 对齐 `private fun animate(coroutineScope, boundsTransform)`。
    ///
    /// 协程 `launch(UNDISPATCHED)` 换成 [`Animatable::animateTo`]：立即启动、逐帧由
    /// [`crate::driver`] 推进。
    pub fn animate(&self) -> Rect {
        let offset = self.inner.targetOffset.get();
        let size = self.inner.targetSize.get();
        if !isSpecifiedOffset(offset) || !isSpecifiedSize(size) {
            return self.value();
        }
        let target = rectOf(offset, size);
        let animatable = self.inner.animatable.borrow().clone().unwrap_or_else(|| {
            Animatable::new(
                target,
                rectConverter(),
                Some(rectVisibilityThreshold()),
                &self.inner.label,
            )
        });
        *self.inner.animatable.borrow_mut() = Some(animatable.clone());

        if self.inner.isPending.get() {
            self.inner.isPending.set(false);
            let current = self.currentBounds().unwrap_or(target);
            let spec = self.boundsTransform().createAnimationSpec(&current, &target);
            animatable.animateTo(target, spec);
        }
        animatable.value()
    }

    /// 对齐 `updateTargetOffsetAndAnimate` 的单轨近似：喂入目标位置后启动动画并返回动画值。
    ///
    /// Kotlin 里这一步要沿 `LayoutCoordinates` 上溯 `lookaheadScope` 求位置，这里由调用方给出。
    pub fn animateAt(&self, targetOffset: Offset) -> Rect {
        self.updateTargetOffset(targetOffset);
        let rect = self.animate();
        // 对齐 `.translate(-additionalOffset)`：本层 additionalOffset 恒为 0。
        rect
    }

    /// 停掉动画（离开组合时调用）。
    pub fn stop(&self) {
        if let Some(animatable) = self.inner.animatable.borrow().as_ref() {
            animatable.stop();
        }
    }

    /// 实例标识，供 effect keys 使用。
    pub fn token(&self) -> u64 {
        Rc::as_ptr(&self.inner) as *const () as usize as u64
    }
}

impl fmt::Debug for BoundsAnimation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BoundsAnimation")
            .field("label", &self.inner.label)
            .field("isIdle", &self.isIdle())
            .finish_non_exhaustive()
    }
}

/// 组合期创建 [`BoundsAnimation`]，近似 `Modifier.animateBounds(lookaheadScope, ..)`。
///
/// `boundsTransform` 传 `None` 表示沿用默认变换；后续轮次传入新的变换会就地替换。
pub fn animateBounds(boundsTransform: Option<BoundsTransform>, label: &str) -> BoundsAnimation {
    let created = Rc::new(Cell::new(false));
    let handle = remember({
        let created = created.clone();
        let transform = boundsTransform.clone();
        let label = label.to_string();
        move || {
            created.set(true);
            BoundsAnimation::new(transform, &label)
        }
    });
    // `boundsTransform` 只是普通 RefCell，组合期直接替换即可（无需 SideEffect）。
    if !created.get() {
        if let Some(transform) = boundsTransform {
            handle.setBoundsTransform(transform);
        }
    }
    let token = handle.token();
    let disposer = handle.clone();
    disposableEffectUnit(&[token], move || disposer.stop());
    handle
}

/// 发射后不管的矩形动画：近似「bounds 变化即动画」，规格来自 `boundsTransform`。
///
/// 与 [`animateBounds`] 的区别是不需要调用方回报 current/target，直接以矩形值驱动。
pub fn animateBoundsAsState(
    targetBounds: Rect,
    boundsTransform: Option<BoundsTransform>,
    label: &str,
) -> AnimateAsState<Rect> {
    let transform = boundsTransform.unwrap_or_else(defaultBoundsTransform);
    let converter = rectConverter();
    let created = Rc::new(Cell::new(false));
    let label = label.to_string();
    let state = remember({
        let created = created.clone();
        let converter = converter.clone();
        let transform = transform.clone();
        let label = label.clone();
        let initialValue = targetBounds;
        move || {
            created.set(true);
            let initialSpec = transform.createAnimationSpec(&initialValue, &initialValue);
            AnimateAsState::new(
                initialValue,
                converter,
                initialSpec,
                Some(rectVisibilityThreshold()),
                &label,
                None,
            )
        }
    });
    if !created.get() {
        let updater = state.clone();
        let converter = converter.clone();
        let transform = transform.clone();
        let label = label.clone();
        let target = targetBounds;
        sideEffect(move || {
            // 规格以「当前动画值 -> 新目标」现算，对齐 boundsTransform 只在初始化时调用的语义。
            let current = updater.value();
            let spec = transform.createAnimationSpec(&current, &target);
            updater.update(
                target,
                converter.clone(),
                spec,
                Some(rectVisibilityThreshold()),
                &label,
                None,
            );
        });
    }
    let token = state.token();
    let disposer = state.clone();
    disposableEffectUnit(&[token], move || disposer.stop());
    state
}

/// 尺寸动画的结束监听，对齐 `((initialValue: IntSize, targetValue: IntSize) -> Unit)?`。
pub type SizeFinishedListener = Rc<dyn Fn(IntSize, IntSize)>;

/// 对齐 `SizeAnimationModifierNode.AnimData`。
#[derive(Clone)]
struct AnimData {
    anim: Animatable<IntSize>,
    startSize: IntSize,
}

/// 对齐 `private class SizeAnimationModifierNode`：内容尺寸变化时对自身尺寸做动画。
///
/// 用法（替代 `Modifier.animateContentSize()`）：
/// 1. 组合期取到 [`animateContentSize`] 句柄；
/// 2. 每轮把内容的自然尺寸喂给 [`AnimateContentSize::measure`]，用返回值作为容器尺寸；
/// 3. 用 [`AnimateContentSize::offset`] 摆放内容（Kotlin 在 placement 阶段做同样的对齐）。
#[derive(Clone)]
pub struct AnimateContentSize {
    inner: Rc<AnimateContentSizeInner>,
}

struct AnimateContentSizeInner {
    animationSpec: RefCell<AnimationSpec<IntSize>>,
    alignment: Cell<Alignment>,
    layoutDirection: Cell<LayoutDirection>,
    listener: RefCell<Option<SizeFinishedListener>>,
    animData: RefCell<Option<AnimData>>,
    animatedSize: MutableState<IntSize>,
    offset: MutableState<IntOffset>,
}

impl AnimateContentSize {
    /// 对齐 `SizeAnimationModifierNode(animationSpec, alignment, listener)`。
    pub fn new(
        animationSpec: AnimationSpec<IntSize>,
        alignment: Alignment,
        finishedListener: Option<SizeFinishedListener>,
    ) -> Self {
        Self {
            inner: Rc::new(AnimateContentSizeInner {
                animationSpec: RefCell::new(animationSpec),
                alignment: Cell::new(alignment),
                layoutDirection: Cell::new(LayoutDirection::Ltr),
                listener: RefCell::new(finishedListener),
                animData: RefCell::new(None),
                animatedSize: mutableStateOf(IntSize::default()),
                offset: mutableStateOf(IntOffset::default()),
            }),
        }
    }

    /// 对齐 `var animationSpec`。
    pub fn setAnimationSpec(&self, animationSpec: AnimationSpec<IntSize>) {
        if *self.inner.animationSpec.borrow() != animationSpec {
            *self.inner.animationSpec.borrow_mut() = animationSpec;
        }
    }

    /// 当前使用的动画规格。
    pub fn animationSpec(&self) -> AnimationSpec<IntSize> {
        self.inner.animationSpec.borrow().clone()
    }

    /// 对齐 `var alignment`。
    pub fn setAlignment(&self, alignment: Alignment) {
        self.inner.alignment.set(alignment);
    }

    /// 对齐 `MeasureScope.layoutDirection`：本层无 CompositionLocal，由调用方写入。
    pub fn setLayoutDirection(&self, direction: LayoutDirection) {
        self.inner.layoutDirection.set(direction);
    }

    /// 对齐 `var listener`。
    pub fn setFinishedListener(&self, listener: Option<SizeFinishedListener>) {
        *self.inner.listener.borrow_mut() = listener;
    }

    /// 对齐 `animateTo(targetSize): IntSize`。
    pub fn animateTo(&self, targetSize: IntSize) -> IntSize {
        let existing = self.inner.animData.borrow().clone();
        let (value, data) = match existing {
            Some(mut data) => {
                // anim.value() 读取会登记依赖，Kotlin 同样如此。
                let interrupted = targetSize != data.anim.value() && !data.anim.isRunning();
                if targetSize != data.anim.targetValue() || interrupted {
                    data.startSize = data.anim.value();
                    self.startAnimation(&data.anim, targetSize, data.startSize);
                }
                (data.anim.value(), data)
            }
            None => {
                let anim = Animatable::new(
                    targetSize,
                    intSizeConverter(),
                    Some(intSizeVisibilityThreshold()),
                    "SizeAnimation",
                );
                (
                    targetSize,
                    AnimData {
                        anim,
                        startSize: targetSize,
                    },
                )
            }
        };
        *self.inner.animData.borrow_mut() = Some(data);
        value
    }

    /// Kotlin 在 `coroutineScope.launch { anim.animateTo(..) }` 之后回调 listener；
    /// 这里挂到 [`Animatable`] 的结束回执上，只认 `Finished`（对齐 `result.endReason`）。
    fn startAnimation(
        &self,
        anim: &Animatable<IntSize>,
        targetSize: IntSize,
        startSize: IntSize,
    ) {
        let listener = self.inner.listener.borrow().clone();
        anim.setEndCallback(endBlock(move |result: AnimationResult<IntSize>, reason| {
            if !matches!(reason, AnimationEndReason::Finished) {
                return;
            }
            if let Some(listener) = listener.as_ref() {
                listener(startSize, result.endState.value());
            }
        }));
        anim.animateTo(targetSize, self.animationSpec());
    }

    /// 对齐 `MeasureScope.measure` 的非 lookahead 分支：返回报告给父级的动画尺寸。
    ///
    /// Kotlin 还会 `constraints.constrain(..)`；本层不建模约束，交由调用方夹紧。
    pub fn measure(&self, naturalSize: IntSize) -> IntSize {
        let animated = self.animateTo(naturalSize);
        let size = IntSize::new(animated.width.max(0), animated.height.max(0));
        let offset = self
            .inner
            .alignment
            .get()
            .align(size, naturalSize, self.inner.layoutDirection.get());
        self.inner.animatedSize.set(size);
        self.inner.offset.set(offset);
        size
    }

    /// 动画中的容器尺寸（可观察）。
    pub fn size(&self) -> IntSize {
        self.inner.animatedSize.get()
    }

    /// 内容相对容器的摆放偏移（可观察）。
    pub fn offset(&self) -> IntOffset {
        self.inner.offset.get()
    }

    /// 本轮动画的起始尺寸，对齐 `AnimData.startSize`。
    pub fn startSize(&self) -> Option<IntSize> {
        self.inner.animData.borrow().as_ref().map(|data| data.startSize)
    }

    /// 是否正在做尺寸动画。
    pub fn isRunning(&self) -> bool {
        self.inner
            .animData
            .borrow()
            .as_ref()
            .map(|data| data.anim.isRunning())
            .unwrap_or(false)
    }

    /// 对齐 `SizeAnimationModifierNode` 的 idle 判定：还没建过动画即 idle。
    pub fn isIdle(&self) -> bool {
        !self.isRunning()
    }

    /// 打断动画并停在当前值（对齐节点被 detach/reset）。
    pub fn stop(&self) {
        if let Some(data) = self.inner.animData.borrow().as_ref() {
            data.anim.stop();
        }
        self.inner.animData.borrow_mut().take();
    }

    /// 实例标识，供 effect keys 使用。
    pub fn token(&self) -> u64 {
        Rc::as_ptr(&self.inner) as *const () as usize as u64
    }
}

impl fmt::Debug for AnimateContentSize {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnimateContentSize")
            .field("alignment", &self.inner.alignment.get())
            .field("isRunning", &self.isRunning())
            .finish_non_exhaustive()
    }
}

/// 对齐 `Modifier.animateContentSize(animationSpec, alignment, finishedListener)` 的默认规格。
pub fn defaultContentSizeSpec() -> AnimationSpec<IntSize> {
    spring(
        DAMPING_RATIO_NO_BOUNCY,
        STIFFNESS_MEDIUM_LOW,
        Some(intSizeVisibilityThreshold()),
    )
}

/// 组合期的 `animateContentSize`：内容自然尺寸变化时动画容器尺寸。
pub fn animateContentSize(contentSize: IntSize) -> AnimateContentSize {
    let handle = remember(|| {
        AnimateContentSize::new(defaultContentSizeSpec(), Alignment::TopStart, None)
    });
    handle.measure(contentSize);
    handle
}

/// 自定义规格/对齐/结束监听的 `animateContentSize`。
pub fn animateContentSizeWith(
    contentSize: IntSize,
    animationSpec: AnimationSpec<IntSize>,
    alignment: Alignment,
    finishedListener: Option<SizeFinishedListener>,
) -> AnimateContentSize {
    let created = Rc::new(Cell::new(false));
    let handle = remember({
        let created = created.clone();
        let spec = animationSpec.clone();
        let listener = finishedListener.clone();
        move || {
            created.set(true);
            AnimateContentSize::new(spec.clone(), alignment, listener.clone())
        }
    });
    if !created.get() {
        handle.setAnimationSpec(animationSpec);
        handle.setAlignment(alignment);
        handle.setFinishedListener(finishedListener);
    }
    let token = handle.token();
    let disposer = handle.clone();
    disposableEffectUnit(&[token], move || disposer.stop());
    handle.measure(contentSize);
    handle
}
