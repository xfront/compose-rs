//! 对齐 `InfiniteTransition.kt`。
//!
//! Kotlin 用 `LaunchedEffect` + `withInfiniteAnimationFrameNanos` 的协程循环驱动子动画；
//! 本层按工程约定改为「调用方按帧推进」：[`InfiniteTransition::run`] 向 [`crate::driver`]
//! 注册一个逐帧回调，作用域离开组合时由 `disposableEffect` 注销。
//!
//! 与上游的两处刻意差异：
//! - 未实现 `toolingOverride`（Android Studio 实时预览的时间轴覆盖）；
//! - `durationScale == 0` 时 Kotlin 会挂起等待比例恢复，这里每帧重新判定，效果等价。

use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::{Rc, Weak};

use rustmp_runtime::prelude::{
    disposableEffect, disposableEffectUnit, mutableStateOf, remember, sideEffect,
};
use rustmp_runtime::runtime::MutableState;

use crate::core::animatable::durationScale;
use crate::core::animation::{Animation, ConverterRef, TargetBasedAnimation, UNSPECIFIED_TIME};
use crate::core::spec::AnimationSpec;
use crate::core::vector::AnimationVector;
use crate::core::FloatVectorConverter;
use crate::driver::{cancelAnimationFrame, onAnimationFrame, AnimationHandle};

/// 子动画 token 取 Rc 指针身份，避免进程级自增计数器。
fn ptrKey<T: ?Sized>(value: &Rc<T>) -> u64 {
    Rc::as_ptr(value) as *const () as usize as u64
}

/// 子动画的类型擦除视图，让不同类型的 [`TransitionAnimationState`] 能挂进同一个
/// [`InfiniteTransition`]（对齐 Kotlin 的 `TransitionAnimationState<*, *>`）。
pub trait InfiniteAnimationNode {
    /// 子动画的稳定标识，用于从组合中移除。
    fn token(&self) -> u64;
    /// 是否已跑到终点（无限动画恒为 `false`）。
    fn isFinished(&self) -> bool;
    /// 播放时间变化。
    fn onPlayTimeChanged(&self, playTimeNanos: i64);
    /// 直接跳到终点。
    fn skipToEnd(&self);
    /// 重置到起始播放时间。
    fn reset(&self);
}

/// 无限动画的单个子动画状态，对齐 `InfiniteTransition.TransitionAnimationState`。
///
/// 克隆共享同一份底层状态（与 Kotlin 的对象引用一致）。
#[derive(Clone)]
pub struct TransitionAnimationState<T: Clone + 'static> {
    inner: Rc<ChildInner<T>>,
}

struct ChildInner<T: Clone + 'static> {
    token: u64,
    parent: Weak<TransitionInner>,
    typeConverter: ConverterRef<T>,
    label: String,
    initialValue: RefCell<T>,
    targetValue: RefCell<T>,
    animationSpec: RefCell<AnimationSpec<T>>,
    animation: RefCell<Rc<TargetBasedAnimation<T>>>,
    value: MutableState<T>,
    isFinished: Cell<bool>,
    startOnTheNextFrame: Cell<bool>,
    playTimeNanosOffset: Cell<i64>,
}

impl<T: Clone + 'static> TransitionAnimationState<T> {
    /// 对齐 `TransitionAnimationState(initialValue, targetValue, typeConverter,
    /// animationSpec, label)`。
    pub fn new(
        parent: &InfiniteTransition,
        initialValue: T,
        targetValue: T,
        typeConverter: ConverterRef<T>,
        animationSpec: AnimationSpec<T>,
        label: &str,
    ) -> Self {
        let animation = Rc::new(TargetBasedAnimation::new(
            &animationSpec,
            typeConverter.clone(),
            initialValue.clone(),
            targetValue.clone(),
            None,
        ));
        let mut inner = Rc::new(ChildInner {
            token: 0,
            parent: Rc::downgrade(&parent.inner),
            typeConverter,
            label: label.to_string(),
            initialValue: RefCell::new(initialValue.clone()),
            targetValue: RefCell::new(targetValue),
            animationSpec: RefCell::new(animationSpec),
            animation: RefCell::new(animation),
            value: mutableStateOf(initialValue),
            isFinished: Cell::new(false),
            startOnTheNextFrame: Cell::new(false),
            playTimeNanosOffset: Cell::new(0),
        });
        let token = ptrKey(&inner);
        Rc::get_mut(&mut inner).expect("fresh Rc").token = token;
        Self { inner }
    }

    /// 值类型转换器。
    pub fn typeConverter(&self) -> ConverterRef<T> {
        self.inner.typeConverter.clone()
    }

    /// 子动画标签。
    pub fn label(&self) -> &str {
        &self.inner.label
    }

    /// 当前值（读取会登记组合依赖）。
    pub fn value(&self) -> T {
        self.inner.value.get()
    }

    /// 可观察的值状态，对齐 Kotlin 里 `TransitionAnimationState` 本身就是 `State<T>`。
    pub fn asState(&self) -> MutableState<T> {
        self.inner.value
    }

    /// 本轮使用的规格。
    pub fn animationSpec(&self) -> AnimationSpec<T> {
        self.inner.animationSpec.borrow().clone()
    }

    /// 当前动画配置（起止值 / 速度 / 时长都在其中）。
    pub fn animation(&self) -> Rc<TargetBasedAnimation<T>> {
        self.inner.animation.borrow().clone()
    }

    /// 起点值。
    pub fn initialValue(&self) -> T {
        self.inner.initialValue.borrow().clone()
    }

    /// 终点值。
    pub fn targetValue(&self) -> T {
        self.inner.targetValue.borrow().clone()
    }

    /// 子动画标识。
    pub fn token(&self) -> u64 {
        self.inner.token
    }

    /// 是否已结束。
    pub fn isFinished(&self) -> bool {
        self.inner.isFinished.get()
    }

    /// 起点值是否与给定值等价（按向量比较，因为本层的 `T` 不要求 `PartialEq`）。
    pub fn sameInitial(&self, value: &T) -> bool {
        let stored = self.inner.initialValue.borrow();
        self.toVector(value) == self.toVector(&stored)
    }

    /// 终点值是否与给定值等价。
    pub fn sameTarget(&self, value: &T) -> bool {
        let stored = self.inner.targetValue.borrow();
        self.toVector(value) == self.toVector(&stored)
    }

    fn toVector(&self, value: &T) -> AnimationVector {
        self.inner.typeConverter.convertToVector(value)
    }

    /// 转成类型擦除句柄，供 [`InfiniteTransition`] 登记。
    pub fn node(&self) -> Rc<dyn InfiniteAnimationNode> {
        Rc::new(ChildNode(self.clone()))
    }

    /// 对齐 `updateValues`：起止值或规格变化时重建动画。
    pub fn updateValues(&self, initialValue: T, targetValue: T, animationSpec: AnimationSpec<T>) {
        *self.inner.initialValue.borrow_mut() = initialValue.clone();
        *self.inner.targetValue.borrow_mut() = targetValue.clone();
        *self.inner.animationSpec.borrow_mut() = animationSpec.clone();
        let animation = Rc::new(TargetBasedAnimation::new(
            &animationSpec,
            self.inner.typeConverter.clone(),
            initialValue,
            targetValue,
            None,
        ));
        *self.inner.animation.borrow_mut() = animation;
        if let Some(parent) = self.inner.parent.upgrade() {
            parent.refreshChildNeeded.set(true);
        }
        self.inner.isFinished.set(false);
        self.inner.startOnTheNextFrame.set(true);
    }

    /// 对齐 `reset()`。
    pub fn reset(&self) {
        self.inner.startOnTheNextFrame.set(true);
    }

    /// 对齐 `skipToEnd()`。
    pub fn skipToEnd(&self) {
        let target = self.inner.animation.borrow().targetValue();
        self.inner.value.set(target);
        self.inner.startOnTheNextFrame.set(true);
    }

    /// 对齐 `onPlayTimeChanged(playTimeNanos)`。
    pub fn onPlayTimeChanged(&self, playTimeNanos: i64) {
        if let Some(parent) = self.inner.parent.upgrade() {
            parent.refreshChildNeeded.set(false);
        }
        if self.inner.startOnTheNextFrame.get() {
            self.inner.startOnTheNextFrame.set(false);
            self.inner.playTimeNanosOffset.set(playTimeNanos);
        }
        let playTime = playTimeNanos - self.inner.playTimeNanosOffset.get();
        let animation = self.inner.animation.borrow().clone();
        self.inner.value.set(animation.getValueFromNanos(playTime));
        self.inner.isFinished.set(animation.isFinishedFromNanos(playTime));
    }
}

impl<T: Clone + 'static> fmt::Debug for TransitionAnimationState<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransitionAnimationState")
            .field("label", &self.inner.label)
            .field("isFinished", &self.inner.isFinished.get())
            .finish_non_exhaustive()
    }
}

impl<T: Clone + 'static> PartialEq for TransitionAnimationState<T> {
    fn eq(&self, other: &Self) -> bool {
        self.inner.token == other.inner.token
    }
}

/// 把泛型子动画适配到 [`InfiniteAnimationNode`]。
struct ChildNode<T: Clone + 'static>(TransitionAnimationState<T>);

impl<T: Clone + 'static> InfiniteAnimationNode for ChildNode<T> {
    fn token(&self) -> u64 {
        self.0.token()
    }

    fn isFinished(&self) -> bool {
        self.0.isFinished()
    }

    fn onPlayTimeChanged(&self, playTimeNanos: i64) {
        self.0.onPlayTimeChanged(playTimeNanos);
    }

    fn skipToEnd(&self) {
        self.0.skipToEnd();
    }

    fn reset(&self) {
        self.0.reset();
    }
}

struct TransitionInner {
    animations: RefCell<Vec<Rc<dyn InfiniteAnimationNode>>>,
    refreshChildNeeded: MutableState<bool>,
    isRunning: MutableState<bool>,
    startTimeNanos: Cell<i64>,
    durationScaleCache: Cell<f32>,
    handle: RefCell<Option<AnimationHandle>>,
}

/// 无限动画容器，对齐 `InfiniteTransition`。
///
/// 克隆共享同一份底层状态（与 Kotlin 的对象引用一致）。
#[derive(Clone)]
pub struct InfiniteTransition {
    label: String,
    inner: Rc<TransitionInner>,
}

impl InfiniteTransition {
    /// 对齐 `internal constructor InfiniteTransition(label)`。
    pub fn new(label: &str) -> Self {
        Self {
            label: label.to_string(),
            inner: Rc::new(TransitionInner {
                animations: RefCell::new(Vec::new()),
                refreshChildNeeded: mutableStateOf(false),
                isRunning: mutableStateOf(true),
                startTimeNanos: Cell::new(UNSPECIFIED_TIME),
                durationScaleCache: Cell::new(1.0),
                handle: RefCell::new(None),
            }),
        }
    }

    /// 容器标签。
    pub fn label(&self) -> &str {
        &self.label
    }

    /// 当前挂载的子动画列表。
    pub fn animations(&self) -> Vec<Rc<dyn InfiniteAnimationNode>> {
        self.inner.animations.borrow().clone()
    }

    /// 是否仍有子动画在跑。
    pub fn isRunning(&self) -> bool {
        self.inner.isRunning.get()
    }

    /// 登记子动画，对齐 `addAnimation`。
    pub fn addAnimation(&self, animation: Rc<dyn InfiniteAnimationNode>) {
        self.inner.animations.borrow_mut().push(animation);
        self.inner.refreshChildNeeded.set(true);
    }

    /// 按标识移除子动画，对齐 `removeAnimation`。
    pub fn removeAnimation(&self, token: u64) {
        self.inner
            .animations
            .borrow_mut()
            .retain(|animation| animation.token() != token);
    }

    /// 对齐 `animateValue(initialValue, targetValue, typeConverter, animationSpec, label)`。
    ///
    /// Kotlin 侧是 `@Composable`，这里依赖组合期可调用的 `remember` / `SideEffect` /
    /// `DisposableEffect` 达成同样效果，因此同样只能在组合函数内调用。
    /// `animationSpec` 需为无限规格（通常由 [`crate::core::infiniteRepeatable`] 构造）。
    pub fn animateValue<T: Clone + 'static>(
        &self,
        initialValue: T,
        targetValue: T,
        typeConverter: ConverterRef<T>,
        animationSpec: AnimationSpec<T>,
        label: &str,
    ) -> TransitionAnimationState<T> {
        let transition = self.clone();
        let initialClone = initialValue.clone();
        let targetClone = targetValue.clone();
        let specClone = animationSpec.clone();
        let converterClone = typeConverter.clone();
        let state = remember(move || {
            TransitionAnimationState::new(
                &transition,
                initialValue,
                targetValue,
                converterClone,
                animationSpec,
                label,
            )
        });

        let watched = state.clone();
        sideEffect(move || {
            if !watched.sameInitial(&initialClone) || !watched.sameTarget(&targetClone) {
                watched.updateValues(initialClone.clone(), targetClone.clone(), specClone.clone());
            }
        });

        let token = state.token();
        let node = state.node();
        let adder = self.clone();
        let remover = self.clone();
        disposableEffect(&[token], move || {
            adder.addAnimation(node);
            Box::new(move || remover.removeAnimation(token)) as Box<dyn FnOnce()>
        });
        state
    }

    /// 对齐 `animateFloat(initialValue, targetValue, animationSpec, label)`。
    pub fn animateFloat(
        &self,
        initialValue: f32,
        targetValue: f32,
        animationSpec: AnimationSpec<f32>,
        label: &str,
    ) -> TransitionAnimationState<f32> {
        let converter: ConverterRef<f32> = Rc::new(FloatVectorConverter);
        self.animateValue(initialValue, targetValue, converter, animationSpec, label)
    }

    /// 对齐 `internal fun run()`：注册逐帧回调（幂等）。
    pub fn run(&self) {
        if self.inner.handle.borrow().is_some() {
            return;
        }
        let ticking = self.clone();
        let handle = onAnimationFrame(move |frameTimeNanos| ticking.stepFrame(frameTimeNanos));
        *self.inner.handle.borrow_mut() = Some(handle);
    }

    /// 注销逐帧回调；由 `rememberInfiniteTransition` 的 `DisposableEffect` 调用。
    pub fn dispose(&self) {
        if let Some(handle) = self.inner.handle.borrow_mut().take() {
            cancelAnimationFrame(handle);
        }
    }

    /// 单帧推进，对齐 Kotlin `LaunchedEffect` 里那段 `while (true)` 循环体。
    fn stepFrame(&self, frameTimeNanos: i64) {
        let scale = durationScale();
        if self.inner.startTimeNanos.get() == UNSPECIFIED_TIME
            || self.inner.durationScaleCache.get() != scale
        {
            self.inner.startTimeNanos.set(frameTimeNanos);
            for animation in self.inner.animations.borrow().iter() {
                animation.reset();
            }
            self.inner.durationScaleCache.set(scale);
        }
        if scale == 0.0 {
            for animation in self.inner.animations.borrow().iter() {
                animation.skipToEnd();
            }
            return;
        }
        let playTimeNanos =
            ((frameTimeNanos - self.inner.startTimeNanos.get()) as f64 / scale as f64) as i64;
        self.onFrame(playTimeNanos);
    }

    /// 对齐 `private fun onFrame(playTimeNanos)`。
    pub fn onFrame(&self, playTimeNanos: i64) {
        let mut allFinished = true;
        let animations = self.inner.animations.borrow().clone();
        for animation in animations.iter() {
            if !animation.isFinished() {
                animation.onPlayTimeChanged(playTimeNanos);
            }
            if !animation.isFinished() {
                allFinished = false;
            }
        }
        self.inner.isRunning.set(!allFinished);
    }
}

impl fmt::Debug for InfiniteTransition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InfiniteTransition")
            .field("label", &self.label)
            .field("animationCount", &self.inner.animations.borrow().len())
            .finish_non_exhaustive()
    }
}

/// 对齐 `rememberInfiniteTransition(label)`。
pub fn rememberInfiniteTransition(label: &str) -> InfiniteTransition {
    let transition = remember(move || InfiniteTransition::new(label));
    transition.run();
    let token = Rc::as_ptr(&transition.inner) as usize as u64;
    let disposer = transition.clone();
    disposableEffectUnit(&[token], move || disposer.dispose());
    transition
}

/// 无标签版本，对齐 Kotlin 被标记为 hidden 的 `rememberInfiniteTransition()`。
pub fn rememberInfiniteTransitionDefault() -> InfiniteTransition {
    rememberInfiniteTransition("InfiniteTransition")
}
