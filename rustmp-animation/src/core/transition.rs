//! 对齐 `Transition.kt`。
//!
//! 本层移植了 `TransitionState` / `MutableTransitionState` / `DeferredTransitionState` /
//! `Transition` / `Transition.Segment` / `Transition.TransitionAnimationState` 的常规路径，
//! 并把 Kotlin 的 `LaunchedEffect + withFrameNanos` 循环改成 [`crate::driver`] 逐帧推进
//! （与 [`crate::core::animatable`] 同一模型）。
//!
//! 有意未移植的部分（依赖 `SnapshotStateObserver` 与协程挂起，与本工程「无协程」约定冲突）：
//! - `SeekableTransitionState`（`snapTo` / `seekTo` / `fraction` 及初始值动画续接）；
//! - `Transition.setPlaytimeAfterInitialAndTargetStateEstablished`（工具链 seek）；
//! - `TransitionAnimationState` 中只在 seeking 路径生效的 `initialValueAnimation` 分支；
//! - `Transition.createDeferredAnimation` 只移植了非 seeking 路径（Kotlin 在 seek 时
//!   会改走 `updateInitialAndTargetValue`），见 [`DeferredAnimation`]。
//! 相应地 `isSeeking` 恒为 `false`，`updateTargetValue` 中等价的早退条件被保留但不会触发。
//! Kotlin 的 `ResetAnimationSnapCurrent` / `ResetAnimationSnapTarget` 只服务于上述 seeking 路径，
//! 因此本层没有定义它们。

use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::{Rc, Weak};

use rustmp_runtime::prelude::{
    disposableEffect, disposableEffectUnit, mutableStateOf, remember, rememberWithKeys,
};
use rustmp_runtime::runtime::MutableState;

use crate::core::animatable::{durationScale, AnimationState};
use crate::core::animation::{Animation, ConverterRef, TargetBasedAnimation, UNSPECIFIED_TIME};
use crate::core::spec::{AnimationSpec, STIFFNESS_MEDIUM, DAMPING_RATIO_NO_BOUNCY};
use crate::core::vector::AnimationVector;
use crate::driver::{cancelAnimationFrame, onAnimationFrame, AnimationHandle};

/// 目标状态与当前状态不一致时需要重置动画（对齐 Kotlin 的 `NoReset`）。
const NO_RESET: f32 = -1.0;
/// 因目标状态更新而重置（对齐 `ResetNoSnap`）。
const RESET_NO_SNAP: f32 = -2.0;
/// 重置并把起止值设为同一值（对齐 `ResetAnimationSnap`）。
const RESET_ANIMATION_SNAP: f32 = -3.0;

/// Kotlin 侧仅供工具链读取的时长系数（`AnimationDebugDurationScale`）。
const ANIMATION_DEBUG_DURATION_SCALE: f64 = 1.0;

/// 指针标识，供 `remember`/`DisposableEffect` 的 keys 与子动画 token 使用。
fn ptrKey<T: ?Sized>(value: &Rc<T>) -> u64 {
    Rc::as_ptr(value) as *const () as usize as u64
}

/// 一段过渡的起止状态，对齐 `Transition.Segment<S>`。
#[derive(Clone, Debug, PartialEq)]
pub struct Segment<S: Clone + PartialEq + 'static> {
    /// 本段过渡的起始状态。
    pub initialState: S,
    /// 本段过渡的目标状态。
    pub targetState: S,
}

impl<S: Clone + PartialEq + 'static> Segment<S> {
    /// 对齐 `infix fun S.isTransitioningTo(targetState: S)`。
    pub fn isTransitioningTo(&self, from: &S, to: &S) -> bool {
        *from == self.initialState && *to == self.targetState
    }
}

/// 过渡状态来源，对齐 `TransitionState<S>`。
pub trait TransitionState<S: Clone + 'static> {
    /// 当前状态。
    fn currentState(&self) -> S;
    /// 写入当前状态（仅 `Transition` 内部使用）。
    fn setCurrentState(&self, value: S);
    /// 目标状态。
    fn targetState(&self) -> S;
    /// 写入目标状态。
    fn setTargetState(&self, value: S);
    /// 过渡是否正在跑。
    fn isRunning(&self) -> bool;
    /// 写入运行标记。
    fn setIsRunning(&self, running: bool);
    /// 延迟目标状态；仅 [`DeferredTransitionState`] 会返回 `Some`。
    fn pendingTargetState(&self) -> Option<S> {
        None
    }
}

/// 可外部改状态的过渡状态，对齐 `MutableTransitionState<S>`。
#[derive(Clone)]
pub struct MutableTransitionState<S: Clone + PartialEq + 'static> {
    inner: Rc<MutableStateInner<S>>,
}

struct MutableStateInner<S: Clone + 'static> {
    currentState: MutableState<S>,
    targetState: MutableState<S>,
    isRunning: MutableState<bool>,
}

impl<S: Clone + PartialEq + 'static> MutableTransitionState<S> {
    /// 对齐 `MutableTransitionState(initialState)`。
    pub fn new(initialState: S) -> Self {
        Self {
            inner: Rc::new(MutableStateInner {
                currentState: mutableStateOf(initialState.clone()),
                targetState: mutableStateOf(initialState),
                isRunning: mutableStateOf(false),
            }),
        }
    }

    /// 对齐 `isIdle`：过渡已结束。
    pub fn isIdle(&self) -> bool {
        self.currentState() == self.targetState() && !self.isRunning()
    }

    /// 实例标识，对齐 Kotlin 的对象引用（`remember(stateObject)` 的 key）。
    pub fn token(&self) -> u64 {
        Rc::as_ptr(&self.inner) as *const () as usize as u64
    }
}

impl<S: Clone + PartialEq + 'static> TransitionState<S> for MutableTransitionState<S> {
    fn currentState(&self) -> S {
        self.inner.currentState.get()
    }

    fn setCurrentState(&self, value: S) {
        self.inner.currentState.set(value);
    }

    fn targetState(&self) -> S {
        self.inner.targetState.get()
    }

    fn setTargetState(&self, value: S) {
        self.inner.targetState.set(value);
    }

    fn isRunning(&self) -> bool {
        self.inner.isRunning.get()
    }

    fn setIsRunning(&self, running: bool) {
        self.inner.isRunning.set(running);
    }
}

/// 支持延迟阶段的过渡状态，对齐 `DeferredTransitionState<S>`。
#[derive(Clone)]
pub struct DeferredTransitionState<S: Clone + PartialEq + 'static> {
    base: MutableTransitionState<S>,
    pendingTargetState: MutableState<Option<S>>,
}

impl<S: Clone + PartialEq + 'static> DeferredTransitionState<S> {
    /// 对齐 `DeferredTransitionState(initialState)`。
    pub fn new(initialState: S) -> Self {
        Self {
            base: MutableTransitionState::new(initialState),
            pendingTargetState: mutableStateOf(None),
        }
    }

    /// 进入延迟阶段：只记录 `pendingTargetState`，不启动自动过渡。
    pub fn defer(&self, targetState: S) {
        if self.targetState() == targetState {
            self.pendingTargetState.set(None);
        } else {
            self.pendingTargetState.set(Some(targetState));
        }
    }

    /// 结束延迟阶段并按 `targetState` 启动自动过渡。
    pub fn animateTo(&self, targetState: S) {
        self.pendingTargetState.set(None);
        self.base.setTargetState(targetState);
    }

    /// 延迟中的目标状态。
    pub fn pending(&self) -> Option<S> {
        self.pendingTargetState.get()
    }

    /// 实例标识（沿用内部 [`MutableTransitionState`] 的身份）。
    pub fn token(&self) -> u64 {
        self.base.token()
    }
}

impl<S: Clone + PartialEq + 'static> TransitionState<S> for DeferredTransitionState<S> {
    fn currentState(&self) -> S {
        self.base.currentState()
    }

    fn setCurrentState(&self, value: S) {
        self.base.setCurrentState(value);
    }

    fn targetState(&self) -> S {
        self.base.targetState()
    }

    fn setTargetState(&self, value: S) {
        self.base.setTargetState(value);
    }

    fn isRunning(&self) -> bool {
        self.base.isRunning()
    }

    fn setIsRunning(&self, running: bool) {
        self.base.setIsRunning(running);
    }

    fn pendingTargetState(&self) -> Option<S> {
        self.pendingTargetState.get()
    }
}

/// 子动画的类型擦除视图，让不同值类型的 [`TransitionAnimationState`] 挂进同一个
/// [`Transition`]（对齐 Kotlin 的 `TransitionAnimationState<*, *>`）。
pub trait TransitionAnimationNode {
    /// 子动画标识。
    fn nodeToken(&self) -> u64;
    /// 是否已到达目标值。
    fn nodeIsFinished(&self) -> bool;
    /// 播放时间变化。
    fn nodeOnPlayTimeChanged(&self, playTimeNanos: i64, scaleToEnd: bool);
    /// 目标状态变化时重置。
    fn nodeResetAnimation(&self);
    /// 本子动画的时长。
    fn nodeDurationNanos(&self) -> i64;
}

/// 子过渡的类型擦除视图，让不同状态类型的 [`Transition`] 挂进同一个父过渡。
pub trait TransitionNode {
    /// 过渡标识。
    fn nodeToken(&self) -> u64;
    /// `targetState != currentState`。
    fn nodeIsTransitioning(&self) -> bool;
    /// 按已缩放好的播放时间推进一帧。
    fn nodeOnFrame(&self, playTimeNanos: i64, scaleToEnd: bool);
    /// 结束过渡。
    fn nodeOnTransitionEnd(&self);
    /// 子过渡的总时长。
    fn nodeTotalDurationNanos(&self) -> i64;
    /// 子过渡读取的播放时间（沿父链上溯）。
    fn nodePlayTimeNanos(&self) -> i64;
    /// 组合后的标签。
    fn nodeLabel(&self) -> Option<String>;
}

struct ChildInner<S: Clone + PartialEq + 'static, T: Clone + 'static> {
    token: u64,
    transition: Weak<TransitionInner<S>>,
    typeConverter: ConverterRef<T>,
    label: String,
    targetValue: MutableState<T>,
    animationSpec: RefCell<AnimationSpec<T>>,
    animation: RefCell<Rc<TargetBasedAnimation<T>>>,
    value: MutableState<T>,
    velocityVector: Cell<AnimationVector>,
    durationNanos: Cell<i64>,
    isFinished: Cell<bool>,
    resetSnapValue: Cell<f32>,
    useOnlyInitialValue: Cell<bool>,
    isSeeking: Cell<bool>,
    interruptionSpec: AnimationSpec<T>,
}

/// `Transition` 的单个子动画状态，对齐 `Transition.TransitionAnimationState`。
///
/// 克隆共享同一份底层状态（与 Kotlin 的对象引用一致）。
pub struct TransitionAnimationState<S: Clone + PartialEq + 'static, T: Clone + 'static> {
    inner: Rc<ChildInner<S, T>>,
}

impl<S: Clone + PartialEq + 'static, T: Clone + 'static> TransitionAnimationState<S, T> {
    /// 对齐 `TransitionAnimationState(initialValue, initialVelocityVector, typeConverter, label)`。
    pub fn new(
        transition: &Transition<S>,
        initialValue: T,
        initialVelocityVector: AnimationVector,
        typeConverter: ConverterRef<T>,
        label: &str,
    ) -> Self {
        let targetValue = initialValue.clone();
        let defaultSpring = crate::core::springDefaults();
        let animation = Rc::new(TargetBasedAnimation::new(
            &defaultSpring,
            typeConverter.clone(),
            initialValue.clone(),
            targetValue.clone(),
            Some(initialVelocityVector),
        ));
        let durationNanos = animation.durationNanos();
        let interruptionSpec = {
            let threshold = typeConverter.defaultVisibilityThreshold().map(|threshold| {
                let mut vector = typeConverter.convertToVector(&initialValue);
                for index in 0..vector.dimens() {
                    vector.set(index, threshold);
                }
                typeConverter.convertFromVector(&vector)
            });
            AnimationSpec::Spring(crate::core::SpringSpec {
                dampingRatio: DAMPING_RATIO_NO_BOUNCY,
                stiffness: STIFFNESS_MEDIUM,
                visibilityThreshold: threshold,
            })
        };
        let mut inner = Rc::new(ChildInner {
            token: 0,
            transition: Rc::downgrade(&transition.inner),
            typeConverter,
            label: label.to_string(),
            targetValue: mutableStateOf(targetValue),
            animationSpec: RefCell::new(defaultSpring),
            animation: RefCell::new(animation),
            value: mutableStateOf(initialValue),
            velocityVector: Cell::new(initialVelocityVector),
            durationNanos: Cell::new(durationNanos),
            isFinished: Cell::new(true),
            resetSnapValue: Cell::new(NO_RESET),
            useOnlyInitialValue: Cell::new(false),
            isSeeking: Cell::new(false),
            interruptionSpec,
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

    /// 可观察的值状态。
    pub fn asState(&self) -> MutableState<T> {
        self.inner.value
    }

    /// 本轮使用的规格（目标状态变化时可能改变）。
    pub fn animationSpec(&self) -> AnimationSpec<T> {
        self.inner.animationSpec.borrow().clone()
    }

    /// 当前动画配置。
    pub fn animation(&self) -> Rc<TargetBasedAnimation<T>> {
        self.inner.animation.borrow().clone()
    }

    /// 当前动画目标值。
    pub fn targetValue(&self) -> T {
        self.inner.targetValue.get()
    }

    /// 当前速度向量。
    pub fn velocityVector(&self) -> AnimationVector {
        self.inner.velocityVector.get()
    }

    /// 本动画时长。
    pub fn durationNanos(&self) -> i64 {
        self.inner.durationNanos.get()
    }

    /// 是否已到达目标值。
    pub fn isFinished(&self) -> bool {
        self.inner.isFinished.get()
    }

    /// 子动画标识。
    pub fn token(&self) -> u64 {
        self.inner.token
    }

    /// 转成类型擦除句柄，供 [`Transition`] 登记。
    pub fn node(&self) -> Rc<dyn TransitionAnimationNode> {
        Rc::new(ChildHandle(self.clone()))
    }

    /// 结束时的状态快照，便于上层接续动量。
    pub fn toAnimationState(&self) -> AnimationState<T> {
        AnimationState::new(
            self.typeConverter(),
            self.value(),
            Some(self.velocityVector()),
            UNSPECIFIED_TIME,
            UNSPECIFIED_TIME,
            false,
        )
    }

    fn sameTarget(&self, value: &T) -> bool {
        let current = self.inner.targetValue.get();
        self.inner.typeConverter.convertToVector(value)
            == self.inner.typeConverter.convertToVector(&current)
    }

    fn sameValue(a: &T, b: &T, converter: &ConverterRef<T>) -> bool {
        converter.convertToVector(a) == converter.convertToVector(b)
    }

    fn playTimeOf(&self) -> i64 {
        match self.inner.transition.upgrade() {
            Some(transition) => transition.playTimeResolved(),
            None => 0,
        }
    }

    /// 对齐 `onPlayTimeChanged(playTimeNanos, scaleToEnd)`。
    pub fn onPlayTimeChanged(&self, playTimeNanos: i64, scaleToEnd: bool) {
        let animation = self.inner.animation.borrow().clone();
        let playTime = if scaleToEnd {
            animation.durationNanos()
        } else {
            playTimeNanos
        };
        let value = animation.getValueFromNanos(playTime);
        let velocity = animation.getVelocityVectorFromNanos(playTime);
        let finished = animation.isFinishedFromNanos(playTime);
        self.inner.value.set(value);
        self.inner.velocityVector.set(velocity);
        if finished {
            self.inner.isFinished.set(true);
        }
    }

    /// 对齐 `resetAnimation()`：目标状态变化后于下一帧重建动画。
    pub fn resetAnimation(&self) {
        self.inner.resetSnapValue.set(RESET_NO_SNAP);
    }

    /// 对齐 `updateTargetValue(targetValue, animationSpec, forcedInitialValue,
    /// forcedInitialVelocity)`；组合期调用。
    pub fn updateTargetValue(
        &self,
        targetValue: T,
        animationSpec: AnimationSpec<T>,
        forcedInitialValue: Option<T>,
        forcedInitialVelocity: Option<AnimationVector>,
    ) {
        if self.inner.useOnlyInitialValue.get() {
            // 未移植 seeking：initialValueAnimation 恒为空，此处等价于早退。
            return;
        }
        let resetSnap = self.inner.resetSnapValue.get();
        if self.sameTarget(&targetValue)
            && resetSnap == NO_RESET
            && (forcedInitialValue.is_none()
                || {
                    let animation = self.inner.animation.borrow();
                    forcedInitialValue.as_ref().is_some_and(|value| {
                        Self::sameValue(
                            value,
                            &animation.initialValue(),
                            &self.inner.typeConverter,
                        )
                    })
                })
        {
            return;
        }
        self.inner.targetValue.set(targetValue.clone());
        *self.inner.animationSpec.borrow_mut() = animationSpec;

        let initialValue = match forcedInitialValue.clone() {
            Some(value) => value,
            None => {
                if self.inner.resetSnapValue.get() == RESET_ANIMATION_SNAP {
                    targetValue.clone()
                } else {
                    self.inner.value.get()
                }
            }
        };
        if forcedInitialValue.is_some() {
            self.inner.value.set(initialValue.clone());
            if let Some(velocity) = forcedInitialVelocity {
                self.inner.velocityVector.set(velocity);
            }
        }
        let isInterrupted = forcedInitialValue.is_none() && !self.inner.isFinished.get();
        self.updateAnimation(initialValue, isInterrupted);
        self.inner
            .isFinished
            .set(self.inner.resetSnapValue.get() == RESET_ANIMATION_SNAP);

        let resetSnap = self.inner.resetSnapValue.get();
        if resetSnap >= 0.0 {
            let animation = self.inner.animation.borrow().clone();
            let duration = animation.durationNanos();
            let playTime = (duration as f64 * resetSnap as f64) as i64;
            self.inner.value.set(animation.getValueFromNanos(playTime));
        } else if resetSnap == RESET_ANIMATION_SNAP {
            self.inner.value.set(targetValue);
        }
        self.inner.useOnlyInitialValue.set(false);
        self.inner.resetSnapValue.set(NO_RESET);
    }

    /// 对齐 `updateInitialAndTargetValue(initialValue, targetValue, animationSpec)`。
    pub fn updateInitialAndTargetValue(
        &self,
        initialValue: T,
        targetValue: T,
        animationSpec: AnimationSpec<T>,
    ) {
        self.inner.targetValue.set(targetValue.clone());
        *self.inner.animationSpec.borrow_mut() = animationSpec;
        let converter = self.inner.typeConverter.clone();
        let animation = self.inner.animation.borrow().clone();
        if Self::sameValue(&animation.initialValue(), &initialValue, &converter)
            && Self::sameValue(&animation.target(), &targetValue, &converter)
        {
            return;
        }
        self.updateAnimation(initialValue, false);
    }

    /// 对齐 `private fun updateAnimation(initialValue, isInterrupted)`。
    fn updateAnimation(&self, initialValue: T, isInterrupted: bool) {
        let currentSpec = self.inner.animationSpec.borrow().clone();
        let specWithoutDelay = if isInterrupted && !self.inner.isSeeking.get() {
            match &currentSpec {
                AnimationSpec::Spring(_) => currentSpec.clone(),
                AnimationSpec::InterruptionAware(aware) => aware.interruptionSpec.clone(),
                _ => self.inner.interruptionSpec.clone(),
            }
        } else {
            currentSpec.clone()
        };
        let playTime = self.playTimeOf();
        let spec = if playTime <= 0 {
            specWithoutDelay
        } else {
            crate::core::delayed(specWithoutDelay, playTime)
        };
        let targetValue = self.inner.targetValue.get();
        let velocity = self.inner.velocityVector.get();
        let animation = Rc::new(TargetBasedAnimation::new(
            &spec,
            self.inner.typeConverter.clone(),
            initialValue,
            targetValue,
            Some(velocity),
        ));
        let duration = animation.durationNanos();
        *self.inner.animation.borrow_mut() = animation;
        self.inner.durationNanos.set(duration);
        self.inner.useOnlyInitialValue.set(false);
        if let Some(transition) = self.inner.transition.upgrade() {
            transition.onChildAnimationUpdated();
        }
    }
}

impl<S: Clone + PartialEq + 'static, T: Clone + 'static> Clone for TransitionAnimationState<S, T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<S: Clone + PartialEq + 'static, T: Clone + 'static> PartialEq for TransitionAnimationState<S, T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl<S: Clone + PartialEq + 'static, T: Clone + 'static> fmt::Debug for TransitionAnimationState<S, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransitionAnimationState")
            .field("label", &self.inner.label)
            .field("isFinished", &self.inner.isFinished.get())
            .field("durationNanos", &self.inner.durationNanos.get())
            .finish_non_exhaustive()
    }
}

impl<S: Clone + PartialEq + 'static, T: Clone + 'static> TransitionAnimationNode
    for TransitionAnimationState<S, T>
{
    fn nodeToken(&self) -> u64 {
        self.inner.token
    }

    fn nodeIsFinished(&self) -> bool {
        self.inner.isFinished.get()
    }

    fn nodeOnPlayTimeChanged(&self, playTimeNanos: i64, scaleToEnd: bool) {
        TransitionAnimationState::onPlayTimeChanged(self, playTimeNanos, scaleToEnd);
    }

    fn nodeResetAnimation(&self) {
        TransitionAnimationState::resetAnimation(self);
    }

    fn nodeDurationNanos(&self) -> i64 {
        self.inner.durationNanos.get()
    }
}

/// 泛型子动画的擦除适配器（`TransitionAnimationState` 自身已实现 trait，这里仅为
/// 拿到 `Rc<dyn Trait>` 而做的薄包装）。
struct ChildHandle<S: Clone + PartialEq + 'static, T: Clone + 'static>(
    TransitionAnimationState<S, T>,
);

impl<S: Clone + PartialEq + 'static, T: Clone + 'static> TransitionAnimationNode for ChildHandle<S, T> {
    fn nodeToken(&self) -> u64 {
        self.0.nodeToken()
    }

    fn nodeIsFinished(&self) -> bool {
        self.0.nodeIsFinished()
    }

    fn nodeOnPlayTimeChanged(&self, playTimeNanos: i64, scaleToEnd: bool) {
        self.0.nodeOnPlayTimeChanged(playTimeNanos, scaleToEnd);
    }

    fn nodeResetAnimation(&self) {
        self.0.nodeResetAnimation();
    }

    fn nodeDurationNanos(&self) -> i64 {
        self.0.nodeDurationNanos()
    }
}

/// 分段 -> 规格、状态 -> 目标值的擦除函数类型。
type DeferredSpecFn<S, T> = Rc<dyn Fn(&Segment<S>) -> AnimationSpec<T>>;
type DeferredValueFn<S, T> = Rc<dyn Fn(&S) -> T>;

/// 对齐 `Transition.DeferredAnimation.DeferredAnimationData`：首次 `animate` 后才存在。
#[derive(Clone)]
struct DeferredData<S: Clone + PartialEq + 'static, T: Clone + 'static> {
    animation: TransitionAnimationState<S, T>,
    transitionSpec: DeferredSpecFn<S, T>,
    targetValueByState: DeferredValueFn<S, T>,
}

struct DeferredInner<S: Clone + PartialEq + 'static, T: Clone + 'static> {
    token: u64,
    host: Transition<S>,
    typeConverter: ConverterRef<T>,
    label: String,
    data: RefCell<Option<DeferredData<S, T>>>,
}

/// [`Transition`] 的「延迟动画」槽位，对齐 `Transition.DeferredAnimation`。
///
/// 组合期只创建槽位（不占动画列表），等到布局/测量拿到真实目标值后再用
/// [`Self::animate`] 建立动画；之后每帧读取 [`Self::value`] 会自动按当前 segment
/// 刷新目标值与规格。`EnterExitTransition` 的 size / offset / slide 三路就依赖它。
pub struct DeferredAnimation<S: Clone + PartialEq + 'static, T: Clone + 'static> {
    inner: Rc<DeferredInner<S, T>>,
}

impl<S: Clone + PartialEq + 'static, T: Clone + 'static> DeferredAnimation<S, T> {
    fn new(host: &Transition<S>, typeConverter: ConverterRef<T>, label: &str) -> Self {
        let mut inner = Rc::new(DeferredInner {
            token: 0,
            host: host.clone(),
            typeConverter,
            label: label.to_string(),
            data: RefCell::new(None),
        });
        let token = ptrKey(&inner);
        Rc::get_mut(&mut inner).expect("fresh Rc").token = token;
        Self { inner }
    }

    /// 槽位标识（用于组合期注册/反注册）。
    pub fn token(&self) -> u64 {
        self.inner.token
    }

    /// 标签，对齐 Kotlin 的 `label`。
    pub fn label(&self) -> &str {
        &self.inner.label
    }

    /// 值类型转换器。
    pub fn typeConverter(&self) -> ConverterRef<T> {
        self.inner.typeConverter.clone()
    }

    /// 是否已经通过 [`Self::animate`] 建立过动画。
    pub fn isInitialized(&self) -> bool {
        self.inner.data.borrow().is_some()
    }

    /// 已建立的子动画；未初始化时为 `None`。
    pub fn animation(&self) -> Option<TransitionAnimationState<S, T>> {
        self.inner.data.borrow().as_ref().map(|data| data.animation.clone())
    }

    /// 对齐 `DeferredAnimationData.updateAnimationStates(segment, forcedInitialValue,
    /// forcedInitialVelocity)`。
    ///
    /// Kotlin 在 seeking 分支会改走 `updateInitialAndTargetValue`，本层未移植 seeking，
    /// 因此只保留常规路径。
    fn updateAnimationStates(
        &self,
        forcedInitialValue: Option<T>,
        forcedInitialVelocity: Option<AnimationVector>,
    ) {
        let Some(data) = self.inner.data.borrow().clone() else {
            return;
        };
        let segment = self.inner.host.segment();
        let targetValue = (data.targetValueByState)(&segment.targetState);
        let spec = (data.transitionSpec)(&segment);
        data.animation
            .updateTargetValue(targetValue, spec, forcedInitialValue, forcedInitialVelocity);
    }

    /// 对齐 `DeferredAnimation.animate(transitionSpec, targetValueByState)`。
    pub fn animate<Spec, Val>(
        &self,
        transitionSpec: Spec,
        targetValueByState: Val,
    ) -> TransitionAnimationState<S, T>
    where
        Spec: Fn(&Segment<S>) -> AnimationSpec<T> + 'static,
        Val: Fn(&S) -> T + 'static,
    {
        self.animateWith(transitionSpec, None, None, targetValueByState)
    }

    /// 对齐带 `forcedInitialValue` / `forcedInitialVelocity` 的 `animate` 重载：
    /// 允许从手动阶段平滑交接到自动过渡阶段。
    pub fn animateWith<Spec, Val>(
        &self,
        transitionSpec: Spec,
        forcedInitialValue: Option<T>,
        forcedInitialVelocity: Option<AnimationVector>,
        targetValueByState: Val,
    ) -> TransitionAnimationState<S, T>
    where
        Spec: Fn(&Segment<S>) -> AnimationSpec<T> + 'static,
        Val: Fn(&S) -> T + 'static,
    {
        let specRef: DeferredSpecFn<S, T> = Rc::new(transitionSpec);
        let valueRef: DeferredValueFn<S, T> = Rc::new(targetValueByState);
        let (data, created) = self.ensureData(specRef, valueRef);
        if created {
            self.inner.host.addAnimation(data.animation.node());
        }
        self.updateAnimationStates(forcedInitialValue, forcedInitialVelocity);
        data.animation
    }

    /// 建立或刷新动画数据；返回 `(数据, 是否新建)`，新建后需要登记到 [`Transition`]。
    fn ensureData(
        &self,
        transitionSpec: DeferredSpecFn<S, T>,
        targetValueByState: DeferredValueFn<S, T>,
    ) -> (DeferredData<S, T>, bool) {
        if let Some(existing) = self.inner.data.borrow_mut().as_mut() {
            existing.transitionSpec = transitionSpec;
            existing.targetValueByState = targetValueByState;
            return (existing.clone(), false);
        }
        // 对齐 Kotlin：以 currentState 的目标值与零速度作为初始值。
        let initialState = self.inner.host.currentState();
        let initialValue = (targetValueByState)(&initialState);
        let zeroVelocity = self.inner.typeConverter.createZeroVectorFrom(&initialValue);
        let animation = TransitionAnimationState::new(
            &self.inner.host,
            initialValue,
            zeroVelocity,
            self.inner.typeConverter.clone(),
            &self.inner.label,
        );
        let data = DeferredData {
            animation,
            transitionSpec,
            targetValueByState,
        };
        *self.inner.data.borrow_mut() = Some(data.clone());
        (data, true)
    }

    /// 读取当前值：先按最新 segment 刷新动画，再取子动画的值。
    /// 未初始化时返回 `None`（对应 Kotlin 里 `value` 只在 `animate` 之后被访问）。
    pub fn value(&self) -> Option<T> {
        self.updateAnimationStates(None, None);
        self.inner
            .data
            .borrow()
            .as_ref()
            .map(|data| data.animation.value())
    }

    /// 子动画的可观察状态；未初始化时为 `None`。
    pub fn asState(&self) -> Option<MutableState<T>> {
        self.inner
            .data
            .borrow()
            .as_ref()
            .map(|data| data.animation.asState())
    }

    /// 从宿主过渡上摘除内部子动画，对齐 `Transition.removeAnimation(deferredAnimation)`。
    fn removeFromHost(&self) {
        if let Some(data) = self.inner.data.borrow().as_ref() {
            let token = data.animation.token();
            self.inner.host.removeAnimation(token);
        }
    }
}

impl<S: Clone + PartialEq + 'static, T: Clone + 'static> Clone for DeferredAnimation<S, T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<S: Clone + PartialEq + 'static, T: Clone + 'static> PartialEq for DeferredAnimation<S, T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl<S: Clone + PartialEq + 'static, T: Clone + 'static> fmt::Debug for DeferredAnimation<S, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeferredAnimation")
            .field("label", &self.inner.label)
            .field("isInitialized", &self.inner.data.borrow().is_some())
            .finish_non_exhaustive()
    }
}

/// [`Transition`] 的底层状态。
pub struct TransitionInner<S: Clone + PartialEq + 'static> {
    token: u64,
    state: Rc<dyn TransitionState<S>>,
    rawLabel: Option<String>,
    parent: RefCell<Option<Rc<dyn TransitionNode>>>,
    targetState: MutableState<S>,
    pendingTargetState: MutableState<Option<S>>,
    segment: MutableState<Segment<S>>,
    startTimeNanos: MutableState<i64>,
    playTimeNanos: MutableState<i64>,
    updateChildrenNeeded: MutableState<bool>,
    animations: RefCell<Vec<Rc<dyn TransitionAnimationNode>>>,
    transitions: RefCell<Vec<Rc<dyn TransitionNode>>>,
    isSeeking: Cell<bool>,
    handle: RefCell<Option<AnimationHandle>>,
}

impl<S: Clone + PartialEq + 'static> TransitionInner<S> {
    fn new(
        state: Rc<dyn TransitionState<S>>,
        parent: Option<Rc<dyn TransitionNode>>,
        label: Option<&str>,
    ) -> Rc<Self> {
        // 对齐 Kotlin：`targetState` 与 `segment` 均以 `currentState` 初始化。
        let current = state.currentState();
        let mut inner = Rc::new(Self {
            token: 0,
            rawLabel: label.map(|value| value.to_string()),
            state,
            parent: RefCell::new(parent),
            targetState: mutableStateOf(current.clone()),
            pendingTargetState: mutableStateOf(None),
            segment: mutableStateOf(Segment {
                initialState: current.clone(),
                targetState: current,
            }),
            startTimeNanos: mutableStateOf(UNSPECIFIED_TIME),
            playTimeNanos: mutableStateOf(0),
            updateChildrenNeeded: mutableStateOf(false),
            animations: RefCell::new(Vec::new()),
            transitions: RefCell::new(Vec::new()),
            isSeeking: Cell::new(false),
            handle: RefCell::new(None),
        });
        let token = ptrKey(&inner);
        Rc::get_mut(&mut inner).expect("fresh Rc").token = token;
        inner
    }

    fn playTimeResolved(&self) -> i64 {
        match &*self.parent.borrow() {
            Some(parent) => parent.nodePlayTimeNanos(),
            None => self.playTimeNanos.get(),
        }
    }

    fn setPlayTime(&self, value: i64) {
        if self.parent.borrow().is_none() {
            self.playTimeNanos.set(value);
        }
    }

    fn composedLabel(&self) -> Option<String> {
        let parentLabel = match &*self.parent.borrow() {
            Some(parent) => parent.nodeLabel(),
            None => None,
        };
        match (parentLabel, &self.rawLabel) {
            (Some(parent), Some(raw)) => Some(format!("{} > {}", parent, raw)),
            (Some(parent), None) => Some(parent),
            (None, raw) => raw.clone(),
        }
    }

    fn onChildAnimationUpdated(&self) {
        self.updateChildrenNeeded.set(true);
    }

    fn onTransitionStart(&self, frameTimeNanos: i64) {
        self.startTimeNanos.set(frameTimeNanos);
        self.state.setIsRunning(true);
    }

    fn onTransitionEndInner(&self) {
        self.startTimeNanos.set(UNSPECIFIED_TIME);
        let target = self.targetState.get();
        self.state.setCurrentState(target);
        self.setPlayTime(0);
        self.state.setIsRunning(false);
        for child in self.transitions.borrow().clone().iter() {
            child.nodeOnTransitionEnd();
        }
    }

    fn onFrameScaled(&self, scaledPlayTimeNanos: i64, scaleToEnd: bool) {
        if self.startTimeNanos.get() == UNSPECIFIED_TIME {
            self.onTransitionStart(scaledPlayTimeNanos);
        } else if !self.state.isRunning() {
            self.state.setIsRunning(true);
        }
        self.updateChildrenNeeded.set(false);

        let mut allFinished = true;
        for animation in self.animations.borrow().clone().iter() {
            if !animation.nodeIsFinished() {
                animation.nodeOnPlayTimeChanged(scaledPlayTimeNanos, scaleToEnd);
            }
            if !animation.nodeIsFinished() {
                allFinished = false;
            }
        }
        for child in self.transitions.borrow().clone().iter() {
            if child.nodeIsTransitioning() {
                child.nodeOnFrame(scaledPlayTimeNanos, scaleToEnd);
            }
            if child.nodeIsTransitioning() {
                allFinished = false;
            }
        }
        if allFinished {
            self.onTransitionEndInner();
        }
    }

    fn calculateTotalDurationNanosInner(&self) -> i64 {
        let mut maxDurationNanos = 0i64;
        for animation in self.animations.borrow().iter() {
            maxDurationNanos = maxDurationNanos.max(animation.nodeDurationNanos());
        }
        for child in self.transitions.borrow().iter() {
            maxDurationNanos = maxDurationNanos.max(child.nodeTotalDurationNanos());
        }
        maxDurationNanos
    }
}

/// 状态级动画容器，对齐 `Transition<S>`。
///
/// 克隆共享同一份底层状态（与 Kotlin 的对象引用一致）。
pub struct Transition<S: Clone + PartialEq + 'static> {
    inner: Rc<TransitionInner<S>>,
}

impl<S: Clone + PartialEq + 'static> Transition<S> {
    /// 对齐 `Transition(transitionState, parentTransition, label)`。
    pub fn new(
        transitionState: Rc<dyn TransitionState<S>>,
        parentTransition: Option<Rc<dyn TransitionNode>>,
        label: Option<&str>,
    ) -> Self {
        Self {
            inner: TransitionInner::new(transitionState, parentTransition, label),
        }
    }

    /// 以内部可变的 [`MutableTransitionState`] 创建过渡。
    pub fn withMutableState(
        initialState: S,
        parentTransition: Option<Rc<dyn TransitionNode>>,
        label: Option<&str>,
    ) -> Self {
        let state: Rc<dyn TransitionState<S>> = Rc::new(MutableTransitionState::new(initialState));
        Self::new(state, parentTransition, label)
    }

    /// 过渡标识，供 `remember` / `DisposableEffect` 的 keys 使用。
    pub fn token(&self) -> u64 {
        self.inner.token
    }

    /// 组合后的标签（父标签以 `" > "` 连接）。
    pub fn label(&self) -> Option<String> {
        self.inner.composedLabel()
    }

    /// 当前状态；过渡结束前不会等于 [`Transition::targetState`]。
    pub fn currentState(&self) -> S {
        self.inner.state.currentState()
    }

    /// 目标状态，所有子动画据此取自己的目标值。
    pub fn targetState(&self) -> S {
        self.inner.targetState.get()
    }

    /// 延迟阶段的目标状态。
    pub fn pendingTargetState(&self) -> Option<S> {
        self.inner.pendingTargetState.get()
    }

    /// 当前过渡段（起止状态）。
    pub fn segment(&self) -> Segment<S> {
        self.inner.segment.get()
    }

    /// 是否有子动画仍在跑。
    pub fn isRunning(&self) -> bool {
        self.inner.startTimeNanos.get() != UNSPECIFIED_TIME
    }

    /// 播放时间（纳秒），沿父链上溯。
    pub fn playTimeNanos(&self) -> i64 {
        self.inner.playTimeResolved()
    }

    /// 是否处于 seeking 模式；本层未移植 seeking，恒为 `false`。
    pub fn isSeeking(&self) -> bool {
        self.inner.isSeeking.get()
    }

    /// 对齐 `Transition.hasInitialValueAnimations`。
    ///
    /// Kotlin 用它判定「SeekableTransitionState 是否正在补动画初始值」；本层未移植
    /// `initialValueState`，因此恒为 `false`，保留接口只为与 Kotlin 的判定式一一对应。
    pub fn hasInitialValueAnimations(&self) -> bool {
        false
    }

    /// 子动画列表。
    pub fn animations(&self) -> Vec<Rc<dyn TransitionAnimationNode>> {
        self.inner.animations.borrow().clone()
    }

    /// 子过渡列表。
    pub fn transitions(&self) -> Vec<Rc<dyn TransitionNode>> {
        self.inner.transitions.borrow().clone()
    }

    /// 全部子动画与子过渡的总时长。
    pub fn totalDurationNanos(&self) -> i64 {
        self.inner.calculateTotalDurationNanosInner()
    }

    /// 登记子动画。
    pub fn addAnimation(&self, animation: Rc<dyn TransitionAnimationNode>) {
        self.inner.animations.borrow_mut().push(animation);
    }

    /// 按标识移除子动画。
    pub fn removeAnimation(&self, token: u64) {
        self.inner
            .animations
            .borrow_mut()
            .retain(|animation| animation.nodeToken() != token);
    }

    /// 登记子过渡。
    pub fn addTransition(&self, transition: Rc<dyn TransitionNode>) {
        self.inner.transitions.borrow_mut().push(transition);
    }

    /// 按标识移除子过渡。
    pub fn removeTransition(&self, token: u64) {
        self.inner
            .transitions
            .borrow_mut()
            .retain(|transition| transition.nodeToken() != token);
    }

    /// 对齐 `internal fun updatePendingTarget(value)`。
    pub fn updatePendingTarget(&self, value: Option<S>) {
        let previousPending = self.inner.pendingTargetState.get();
        let wasPendingCleared = previousPending.is_some()
            && value.is_none()
            && self.inner.targetState.get() == self.inner.state.currentState();
        self.inner.pendingTargetState.set(value);
        if wasPendingCleared {
            let previous = previousPending.expect("checked above");
            let target = self.inner.targetState.get();
            self.inner.segment.set(Segment {
                initialState: previous.clone(),
                targetState: target,
            });
            self.inner.state.setCurrentState(previous);
            if !self.isRunning() {
                self.inner.updateChildrenNeeded.set(true);
            }
            for animation in self.inner.animations.borrow().clone().iter() {
                animation.nodeResetAnimation();
            }
        }
    }

    /// 对齐 `internal fun updateTarget(targetState)`。
    pub fn updateTarget(&self, targetState: S) {
        let currentTargetState = self.inner.targetState.get();
        if currentTargetState != targetState {
            self.inner.segment.set(Segment {
                initialState: currentTargetState.clone(),
                targetState: targetState.clone(),
            });
            self.inner.state.setCurrentState(currentTargetState.clone());
            self.inner.targetState.set(targetState);
            if !self.isRunning() {
                self.inner.updateChildrenNeeded.set(true);
            }
            for animation in self.inner.animations.borrow().clone().iter() {
                animation.nodeResetAnimation();
            }
        }
    }

    /// 对齐 `internal fun onFrame(frameTimeNanos, durationScale)`。
    pub fn onFrame(&self, frameTimeNanos: i64, durationScale: f32) {
        if self.inner.startTimeNanos.get() == UNSPECIFIED_TIME {
            self.inner.onTransitionStart(frameTimeNanos);
        }
        let deltaT = frameTimeNanos - self.inner.startTimeNanos.get();
        let unscaled = durationScale <= 0.0 || durationScale.is_nan();
        let scaled = if unscaled {
            deltaT
        } else {
            (deltaT as f64 / durationScale as f64).round() as i64
        };
        self.inner.setPlayTime(scaled);
        self.inner.onFrameScaled(scaled, unscaled);
    }

    /// 对齐 `internal fun onFrame(scaledPlayTimeNanos, scaleToEnd)`。
    pub fn onFrameScaled(&self, scaledPlayTimeNanos: i64, scaleToEnd: bool) {
        self.inner.onFrameScaled(scaledPlayTimeNanos, scaleToEnd);
    }

    /// 对齐 `internal fun onTransitionEnd()`。
    pub fn onTransitionEnd(&self) {
        self.inner.onTransitionEndInner();
    }

    /// 对齐 `internal fun onDisposed()`。
    pub fn onDisposed(&self) {
        self.onTransitionEnd();
        self.stopFrameLoop();
    }

    /// 对齐 `@Composable internal fun animateTo(targetState)` 中的帧循环注册。
    ///
    /// 与 Kotlin 的 `if (runFrameLoop) DisposableEffect(..)` 等价：需要跑时保证回调在册，
    /// 不需要时注销。
    pub fn animateTo(&self, targetState: S) {
        if self.isSeeking() {
            return;
        }
        self.updateTarget(targetState);
        let shouldRun = self.inner.targetState.get() != self.inner.state.currentState()
            || self.isRunning()
            || self.inner.updateChildrenNeeded.get();
        if shouldRun {
            self.ensureFrameLoop();
        } else {
            self.stopFrameLoop();
        }
    }

    fn ensureFrameLoop(&self) {
        if self.inner.handle.borrow().is_some() {
            return;
        }
        let ticking = self.clone();
        let handle = onAnimationFrame(move |frameTimeNanos| {
            if ticking.isSeeking() {
                return;
            }
            let scale = durationScale();
            ticking.onFrame(
                (frameTimeNanos as f64 / ANIMATION_DEBUG_DURATION_SCALE) as i64,
                scale,
            );
        });
        *self.inner.handle.borrow_mut() = Some(handle);
    }

    fn stopFrameLoop(&self) {
        if let Some(handle) = self.inner.handle.borrow_mut().take() {
            cancelAnimationFrame(handle);
        }
    }

    /// 对齐 `createTransitionAnimation(initialValue, targetValue, animationSpec,
    /// typeConverter, label)`。
    pub fn createTransitionAnimation<T: Clone + 'static>(
        &self,
        initialValue: T,
        targetValue: T,
        animationSpec: AnimationSpec<T>,
        typeConverter: ConverterRef<T>,
        label: &str,
    ) -> TransitionAnimationState<S, T> {
        let host = self.clone();
        let zeroVelocity = typeConverter.createZeroVectorFrom(&targetValue);
        let initialForSlot = initialValue.clone();
        let animation = rememberWithKeys(
            &[host.token()],
            move || {
                TransitionAnimationState::new(
                    &host,
                    initialForSlot,
                    zeroVelocity,
                    typeConverter,
                    label,
                )
            },
        );
        if self.isSeeking() {
            animation.updateInitialAndTargetValue(initialValue, targetValue, animationSpec);
        } else {
            animation.updateTargetValue(targetValue, animationSpec, None, None);
        }

        let token = animation.token();
        let node = animation.node();
        let adder = self.clone();
        let remover = self.clone();
        disposableEffect(&[token], move || {
            adder.addAnimation(node);
            Box::new(move || remover.removeAnimation(token)) as Box<dyn FnOnce()>
        });
        animation
    }

    /// 对齐 `Transition.animateValue(typeConverter, transitionSpec, label, targetValueByState)`。
    pub fn animateValue<T: Clone + 'static>(
        &self,
        typeConverter: ConverterRef<T>,
        transitionSpec: impl Fn(&Segment<S>) -> AnimationSpec<T>,
        label: &str,
        targetValueByState: impl Fn(&S) -> T,
    ) -> TransitionAnimationState<S, T> {
        let initialState = if self.isSeeking() {
            self.currentState()
        } else {
            rememberWithKeys(&[self.token()], {
                let current = self.currentState();
                move || current
            })
        };
        let initialValue = targetValueByState(&initialState);
        let targetValue = targetValueByState(&self.inner.targetState.get());
        let animationSpec = transitionSpec(&self.inner.segment.get());
        self.createTransitionAnimation(
            initialValue,
            targetValue,
            animationSpec,
            typeConverter,
            label,
        )
    }

    /// 对齐 `Transition.animateFloat(transitionSpec, label, targetValueByState)`。
    pub fn animateFloat(
        &self,
        transitionSpec: impl Fn(&Segment<S>) -> AnimationSpec<f32>,
        label: &str,
        targetValueByState: impl Fn(&S) -> f32,
    ) -> TransitionAnimationState<S, f32> {
        let converter = self.floatConverter();
        self.animateValue(converter, transitionSpec, label, targetValueByState)
    }

    /// 对齐 `Transition.animateInt(transitionSpec, label, targetValueByState)`。
    pub fn animateInt(
        &self,
        transitionSpec: impl Fn(&Segment<S>) -> AnimationSpec<i32>,
        label: &str,
        targetValueByState: impl Fn(&S) -> i32,
    ) -> TransitionAnimationState<S, i32> {
        let converter: ConverterRef<i32> = Rc::new(crate::core::IntVectorConverter);
        self.animateValue(converter, transitionSpec, label, targetValueByState)
    }

    fn floatConverter(&self) -> ConverterRef<f32> {
        Rc::new(crate::core::FloatVectorConverter)
    }

    /// 对齐 `Transition<S>.createDeferredAnimation(typeConverter, label)`：
    /// 组合期创建一个不会自动播放的动画槽位，等 [`DeferredAnimation::animate`] 被
    /// 调用后才登记进过渡。
    pub fn createDeferredAnimation<T: Clone + 'static>(
        &self,
        typeConverter: ConverterRef<T>,
        label: &str,
    ) -> DeferredAnimation<S, T> {
        let host = self.clone();
        let deferred = rememberWithKeys(&[host.token()], {
            let label = label.to_string();
            move || DeferredAnimation::new(&host, typeConverter, &label)
        });
        let token = deferred.token();
        let slot = deferred.clone();
        disposableEffect(&[token], move || {
            Box::new(move || slot.removeFromHost()) as Box<dyn FnOnce()>
        });
        deferred
    }

    /// 对齐 `Transition<S>.createChildTransition(label, transformToChildState)`。
    pub fn createChildTransition<T: Clone + PartialEq + 'static>(
        &self,
        label: &str,
        transformToChildState: impl Fn(&S) -> T,
    ) -> Transition<T> {
        self.createChildTransitionKeyed(label, &[], transformToChildState)
    }

    /// [`createChildTransition`] 的变体：额外并入一组 key。
    ///
    /// `AnimatedContent` 会拿同一个父过渡为多个可见状态各建一个子过渡；本工程
    /// 的 remember 槽是按调用顺序的一维扁平数组，条目数量变化会让位置发生漂移，
    /// 因此需要调用方传入能区分条目的 key（比如 contentKey）。
    pub fn createChildTransitionKeyed<T: Clone + PartialEq + 'static>(
        &self,
        label: &str,
        extraKeys: &[u64],
        transformToChildState: impl Fn(&S) -> T,
    ) -> Transition<T> {
        let initialParentState = rememberWithKeys(&self.keyWith(extraKeys), {
            let current = self.currentState();
            move || current
        });
        let initialStateSource = if self.isSeeking() {
            self.currentState()
        } else {
            initialParentState
        };
        let initialState = transformToChildState(&initialStateSource);
        let targetState = transformToChildState(&self.inner.targetState.get());
        let child =
            self.createChildTransitionInternal(initialState, targetState.clone(), label, extraKeys);
        if !self.isSeeking() {
            let pending = self
                .inner
                .pendingTargetState
                .get()
                .map(|state| transformToChildState(&state));
            child.updatePendingTarget(pending);
        }
        child
    }

    /// 把 transition 标识与额外 key 拼成 remember 的 keys。
    fn keyWith(&self, extraKeys: &[u64]) -> Vec<u64> {
        let mut keys = vec![self.token()];
        keys.extend_from_slice(extraKeys);
        keys
    }

    fn createChildTransitionInternal<T: Clone + PartialEq + 'static>(
        &self,
        initialState: T,
        targetState: T,
        childLabel: &str,
        extraKeys: &[u64],
    ) -> Transition<T> {
        let node: Rc<dyn TransitionNode> = Rc::new(self.clone());
        let parentToken = self.token();
        let keys: Vec<u64> = extraKeys.iter().fold(vec![parentToken], |mut acc, key| {
            acc.push(*key);
            acc
        });
        let child: Transition<T> = rememberWithKeys(&keys, {
            let label = childLabel.to_string();
            move || {
                let state: Rc<dyn TransitionState<T>> =
                    Rc::new(MutableTransitionState::new(initialState));
                Transition::new(state, Some(node), Some(label.as_str()))
            }
        });
        let host = self.clone();
        let childNode = Rc::new(child.clone()) as Rc<dyn TransitionNode>;
        let childToken = child.token();
        let register = host.clone();
        let unregister = host.clone();
        disposableEffect(&[childToken], move || {
            register.addTransition(childNode);
            Box::new(move || unregister.removeTransition(childToken)) as Box<dyn FnOnce()>
        });
        // 对齐 Kotlin：子过渡的播放时间来自父过渡，因此只 `updateTarget`，
        // 不能调用 `animateTo`（否则会与父的 `onFrameScaled` 双重驱动）。
        if !self.isSeeking() {
            child.updateTarget(targetState);
            child.inner.isSeeking.set(false);
        }
        child
    }
}

impl<S: Clone + PartialEq + 'static> Clone for Transition<S> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<S: Clone + PartialEq + 'static> PartialEq for Transition<S> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl<S: Clone + PartialEq + 'static> fmt::Debug for Transition<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Transition")
            .field("label", &self.inner.rawLabel)
            .field("animationCount", &self.inner.animations.borrow().len())
            .field("transitionCount", &self.inner.transitions.borrow().len())
            .finish_non_exhaustive()
    }
}

impl<S: Clone + PartialEq + 'static> TransitionNode for Transition<S> {
    fn nodeToken(&self) -> u64 {
        self.inner.token
    }

    fn nodeIsTransitioning(&self) -> bool {
        self.inner.targetState.get() != self.inner.state.currentState()
    }

    fn nodeOnFrame(&self, playTimeNanos: i64, scaleToEnd: bool) {
        self.inner.onFrameScaled(playTimeNanos, scaleToEnd);
    }

    fn nodeOnTransitionEnd(&self) {
        self.inner.onTransitionEndInner();
    }

    fn nodeTotalDurationNanos(&self) -> i64 {
        self.inner.calculateTotalDurationNanosInner()
    }

    fn nodePlayTimeNanos(&self) -> i64 {
        self.inner.playTimeResolved()
    }

    fn nodeLabel(&self) -> Option<String> {
        self.inner.composedLabel()
    }
}

/// 对齐 `updateTransition(targetState, label)`。
pub fn updateTransition<S: Clone + PartialEq + 'static>(
    targetState: S,
    label: Option<&str>,
) -> Transition<S> {
    let transition = remember({
        let label = label.map(|value| value.to_string());
        let initialState = targetState.clone();
        move || Transition::withMutableState(initialState, None, label.as_deref())
    });
    transition.animateTo(targetState);
    let token = transition.token();
    let disposer = transition.clone();
    disposableEffectUnit(&[token], move || disposer.onDisposed());
    transition
}

/// 对齐 `rememberTransition(transitionState, label)`。
///
/// `SeekableTransitionState` 分支未移植，因此这里不区分状态实现类型。
pub fn rememberTransition<S: Clone + PartialEq + 'static>(
    transitionState: Rc<dyn TransitionState<S>>,
    label: Option<&str>,
) -> Transition<S> {
    let key = ptrKey(&transitionState);
    rememberTransitionWithKey(key, transitionState, label)
}

/// 与 [`rememberTransition`] 同义，但显式指定 remember key。
///
/// Rust 侧每次 `Rc::new(..)` 都会产生新地址，直接用指针作 key 会导致过渡每轮重建；
/// [`rememberMutableTransition`] 就靠这个入口把 key 换成了状态对象的稳定标识。
fn rememberTransitionWithKey<S: Clone + PartialEq + 'static>(
    key: u64,
    transitionState: Rc<dyn TransitionState<S>>,
    label: Option<&str>,
) -> Transition<S> {
    let transition: Transition<S> = rememberWithKeys(&[key], {
        let label = label.map(|value| value.to_string());
        let state = transitionState.clone();
        move || Transition::new(state, None, label.as_deref())
    });
    let target = transitionState.targetState();
    transition.animateTo(target);
    let pending = transitionState.pendingTargetState();
    transition.updatePendingTarget(pending);
    let token = transition.token();
    let disposer = transition.clone();
    disposableEffectUnit(&[token], move || disposer.onDisposed());
    transition
}

/// 对齐 `rememberTransition(MutableTransitionState, label)`：以状态对象的实例标识作 key。
pub fn rememberMutableTransition<S: Clone + PartialEq + 'static>(
    transitionState: &MutableTransitionState<S>,
    label: Option<&str>,
) -> Transition<S> {
    let key = transitionState.token();
    let state: Rc<dyn TransitionState<S>> = Rc::new(transitionState.clone());
    rememberTransitionWithKey(key, state, label)
}

/// 对齐 `rememberTransition(DeferredTransitionState, label)`。
pub fn rememberDeferredMutableTransition<S: Clone + PartialEq + 'static>(
    transitionState: &DeferredTransitionState<S>,
    label: Option<&str>,
) -> Transition<S> {
    let key = transitionState.token();
    let state: Rc<dyn TransitionState<S>> = Rc::new(transitionState.clone());
    rememberTransitionWithKey(key, state, label)
}

/// 便捷别名：以内部可变状态创建一个独立过渡（非组合期使用）。
pub fn transitionOf<S: Clone + PartialEq + 'static>(initialState: S) -> Transition<S> {
    Transition::withMutableState(initialState, None, None)
}

/// 对齐 `rememberDeferredTransition(transitionState, label)`。
///
/// Kotlin 返回的 `DeferredTransition` 只是 `Transition` 的薄壳，这里直接返回
/// [`Transition`]；延迟目标通过 [`TransitionState::pendingTargetState`] 参与
/// [`Transition::updatePendingTarget`]。
pub fn rememberDeferredTransition<S: Clone + PartialEq + 'static>(
    transitionState: &DeferredTransitionState<S>,
    label: Option<&str>,
) -> Transition<S> {
    rememberDeferredMutableTransition(transitionState, label)
}