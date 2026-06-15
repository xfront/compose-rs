//! 对齐 `AnimationState.kt` / `Animatable.kt` / `SuspendAnimation.kt` 的帧推进部分。
//!
//! Kotlin 侧 `animateTo` 是 `suspend` 函数，靠 `withFrameNanos` 挂起等待下一帧。
//! 本层按工程约定改为 **调用方按帧推进**：
//! - [`Animatable::animateTo`] / [`Animatable::animateDecay`] 立刻返回一个
//!   [`AnimationHandle`]，并把逐帧逻辑注册进 [`crate::driver`]；
//! - 渲染循环每帧调用 [`crate::driver::animationFrame`] 时推进一格；
//! - 动画自然结束 / 触界 / 被打断时，通过 [`Animatable::setEndCallback`] 的回调交付
//!   [`AnimationResult`] 与 [`AnimationEndReason`]（替代 `CancellationException`）。

use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::Rc;

use rustmp_runtime::prelude::mutableStateOf;
use rustmp_runtime::runtime::{extension, MutableState};

use crate::core::animation::{
    AnimationRef, ConverterRef, DecayAnimation, TargetBasedAnimation, UNSPECIFIED_TIME,
};
use crate::core::decay::DecayAnimationSpec;
use crate::core::spec::{AnimationSpec, SpringSpec, DAMPING_RATIO_NO_BOUNCY, STIFFNESS_MEDIUM};
use crate::core::vector::AnimationVector;
use crate::driver::{cancelAnimationFrame, onAnimationFrame, AnimationHandle};

/// 可能的动画结束原因，对齐 `AnimationEndReason`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationEndReason {
    /// 值触达上下界而提前结束。
    BoundReached,
    /// 正常跑完。
    Finished,
    /// 被新的动画、`snapTo` 或 `stop` 打断。
    ///
    /// Kotlin 侧表现为抛出 `CancellationException`，Rust 没有异常，改为显式回执。
    Cancelled,
}

struct DurationScale(Cell<f32>);

impl DurationScale {
    fn slot() -> std::rc::Rc<std::cell::RefCell<Self>> {
        extension::<Self>()
    }
}

impl Default for DurationScale {
    fn default() -> Self {
        Self(Cell::new(1.0))
    }
}

/// 读取当前动画时长缩放，对齐 `coroutineContext.durationScale`。
///
/// Kotlin 由 `MotionDurationScale` 注入协程上下文；本层挂在 runtime 扩展槽，
/// 便于 desktop 模板在全局设置里一次性调整，同时不另建 thread_local。
pub fn durationScale() -> f32 {
    DurationScale::slot().borrow().0.get()
}

/// 设置动画时长缩放（`0.0` 表示直接跳到终点，与 Android 的「关闭动画」一致）。
pub fn setDurationScale(scale: f32) {
    assert!(scale >= 0.0, "negative scale factor");
    DurationScale::slot().borrow().0.set(scale);
}

/// 含状态的动画值持有者，对齐 `AnimationState<T, V>`。
///
/// 克隆是**共享句柄**语义（与 Kotlin 的对象引用一致）；需要独立副本请用
/// [`AnimationState::copy`]。
pub struct AnimationState<T: Clone + 'static> {
    inner: Rc<StateInner<T>>,
}

struct StateInner<T: Clone + 'static> {
    typeConverter: ConverterRef<T>,
    value: MutableState<T>,
    velocityVector: RefCell<AnimationVector>,
    lastFrameTimeNanos: Cell<i64>,
    finishedTimeNanos: Cell<i64>,
    isRunning: Cell<bool>,
}

impl<T: Clone + 'static> AnimationState<T> {
    /// 对齐 `AnimationState(typeConverter, initialValue, initialVelocityVector, ...)`。
    pub fn new(
        typeConverter: ConverterRef<T>,
        initialValue: T,
        initialVelocityVector: Option<AnimationVector>,
        lastFrameTimeNanos: i64,
        finishedTimeNanos: i64,
        isRunning: bool,
    ) -> Self {
        let velocity = match initialVelocityVector {
            Some(velocity) => velocity.copy(),
            None => typeConverter.createZeroVectorFrom(&initialValue),
        };
        Self {
            inner: Rc::new(StateInner {
                typeConverter,
                value: mutableStateOf(initialValue),
                velocityVector: RefCell::new(velocity),
                lastFrameTimeNanos: Cell::new(lastFrameTimeNanos),
                finishedTimeNanos: Cell::new(finishedTimeNanos),
                isRunning: Cell::new(isRunning),
            }),
        }
    }

    /// 默认时间字段的构造，对齐 Kotlin 的默认参数。
    pub fn withDefaults(typeConverter: ConverterRef<T>, initialValue: T) -> Self {
        Self::new(typeConverter, initialValue, None, UNSPECIFIED_TIME, UNSPECIFIED_TIME, false)
    }

    /// 带初始速度的构造，对齐 `AnimationState(typeConverter, initialValue, initialVelocity: T)`。
    pub fn withVelocity(
        typeConverter: ConverterRef<T>,
        initialValue: T,
        initialVelocity: &T,
    ) -> Self {
        let velocity = typeConverter.convertToVector(initialVelocity);
        Self::new(
            typeConverter,
            initialValue,
            Some(velocity),
            UNSPECIFIED_TIME,
            UNSPECIFIED_TIME,
            false,
        )
    }

    /// 类型转换器。
    pub fn typeConverter(&self) -> ConverterRef<T> {
        self.inner.typeConverter.clone()
    }

    /// 当前值（读取会登记组合依赖）。
    pub fn value(&self) -> T {
        self.inner.value.get()
    }

    /// 写入当前值（`internal set` 的等价物，供动画层内部使用）。
    pub fn setValue(&self, value: T) {
        self.inner.value.set(value);
    }

    /// 当前速度向量。
    pub fn velocityVector(&self) -> AnimationVector {
        *self.inner.velocityVector.borrow()
    }

    /// 写入速度向量。
    pub fn setVelocityVector(&self, velocity: AnimationVector) {
        *self.inner.velocityVector.borrow_mut() = velocity;
    }

    /// 就地复制速度向量内容，对齐 `velocityVector.copyFrom(...)`。
    pub fn copyVelocityFrom(&self, velocity: &AnimationVector) {
        self.inner.velocityVector.borrow_mut().copyFrom(velocity);
    }

    /// 速度向量的可变借用，便于 `reset()` 之类的原地操作。
    pub fn velocityVectorMut(&self) -> std::cell::RefMut<'_, AnimationVector> {
        self.inner.velocityVector.borrow_mut()
    }

    /// 换算成 `T` 的速度，对齐 `velocity`。
    pub fn velocity(&self) -> T {
        let velocity = self.velocityVector();
        self.inner.typeConverter.convertFromVector(&velocity)
    }

    /// 上一帧时间戳。
    pub fn lastFrameTimeNanos(&self) -> i64 {
        self.inner.lastFrameTimeNanos.get()
    }

    /// 写入上一帧时间戳。
    pub fn setLastFrameTimeNanos(&self, nanos: i64) {
        self.inner.lastFrameTimeNanos.set(nanos);
    }

    /// 动画成功结束的时间戳。
    pub fn finishedTimeNanos(&self) -> i64 {
        self.inner.finishedTimeNanos.get()
    }

    /// 写入结束时间戳。
    pub fn setFinishedTimeNanos(&self, nanos: i64) {
        self.inner.finishedTimeNanos.set(nanos);
    }

    /// 是否正在被动画驱动。
    pub fn isRunning(&self) -> bool {
        self.inner.isRunning.get()
    }

    /// 写入运行标记。
    pub fn setIsRunning(&self, running: bool) {
        self.inner.isRunning.set(running);
    }

    /// 对齐 `AnimationState.isFinished`。
    pub fn isFinished(&self) -> bool {
        self.finishedTimeNanos() != UNSPECIFIED_TIME
    }

    /// 可观察的值状态，对齐 `asState()` 返回的 `State<T>`。
    pub fn valueState(&self) -> MutableState<T> {
        self.inner.value
    }

    /// 对齐 `AnimationState.copy(...)`：`None` 表示沿用原字段。
    pub fn copy(
        &self,
        value: Option<T>,
        velocityVector: Option<AnimationVector>,
        lastFrameTimeNanos: Option<i64>,
        finishedTimeNanos: Option<i64>,
        isRunning: Option<bool>,
    ) -> AnimationState<T> {
        AnimationState::new(
            self.typeConverter(),
            value.unwrap_or_else(|| self.value()),
            Some(velocityVector.unwrap_or_else(|| self.velocityVector())),
            lastFrameTimeNanos.unwrap_or_else(|| self.lastFrameTimeNanos()),
            finishedTimeNanos.unwrap_or_else(|| self.finishedTimeNanos()),
            isRunning.unwrap_or_else(|| self.isRunning()),
        )
    }
}

impl<T: Clone + 'static> Clone for AnimationState<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T: Clone + 'static> PartialEq for AnimationState<T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl<T: Clone + 'static> fmt::Debug for AnimationState<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnimationState")
            .field("velocityVector", &self.velocityVector())
            .field("isRunning", &self.isRunning())
            .field("lastFrameTimeNanos", &self.lastFrameTimeNanos())
            .field("finishedTimeNanos", &self.finishedTimeNanos())
            .finish_non_exhaustive()
    }
}

/// 单次动画运行期间的作用域，对齐 `AnimationScope<T, V>`。
///
/// 字段刻意做成私有一样的处理：外部只能通过 `setXxx` 改写，与 Kotlin 的
/// `internal set` 保持同一约束强度。
pub struct AnimationScope<T: Clone + 'static> {
    typeConverter: ConverterRef<T>,
    value: T,
    velocityVector: AnimationVector,
    lastFrameTimeNanos: i64,
    finishedTimeNanos: i64,
    targetValue: T,
    startTimeNanos: i64,
    isRunning: bool,
}

impl<T: Clone + 'static> AnimationScope<T> {
    /// 对齐 `AnimationScope(...)`。Kotlin 的 `onCancel` 闭包只把外部状态标记为未运行，
    /// 这里由 [`Animatable`] 的驱动循环等价完成。
    pub fn new(
        initialValue: T,
        typeConverter: ConverterRef<T>,
        initialVelocityVector: AnimationVector,
        lastFrameTimeNanos: i64,
        targetValue: T,
        startTimeNanos: i64,
        isRunning: bool,
    ) -> Self {
        Self {
            typeConverter,
            value: initialValue,
            velocityVector: initialVelocityVector.copy(),
            lastFrameTimeNanos,
            finishedTimeNanos: UNSPECIFIED_TIME,
            targetValue,
            startTimeNanos,
            isRunning,
        }
    }

    /// 当前值。
    pub fn value(&self) -> &T {
        &self.value
    }

    /// 改写当前值（对应 `internal set`）。
    pub fn setValue(&mut self, value: T) {
        self.value = value;
    }

    /// 速度向量。
    pub fn velocityVector(&self) -> AnimationVector {
        self.velocityVector
    }

    /// 改写速度向量。
    pub fn setVelocityVector(&mut self, velocity: AnimationVector) {
        self.velocityVector = velocity;
    }

    /// 换算成 `T` 的速度。
    pub fn velocity(&self) -> T {
        self.typeConverter.convertFromVector(&self.velocityVector)
    }

    /// 类型转换器。
    pub fn typeConverter(&self) -> ConverterRef<T> {
        self.typeConverter.clone()
    }

    /// 上一帧时间。
    pub fn lastFrameTimeNanos(&self) -> i64 {
        self.lastFrameTimeNanos
    }

    /// 改写上一帧时间。
    pub fn setLastFrameTimeNanos(&mut self, nanos: i64) {
        self.lastFrameTimeNanos = nanos;
    }

    /// 结束时间。
    pub fn finishedTimeNanos(&self) -> i64 {
        self.finishedTimeNanos
    }

    /// 改写结束时间。
    pub fn setFinishedTimeNanos(&mut self, nanos: i64) {
        self.finishedTimeNanos = nanos;
    }

    /// 动画目标值。
    pub fn targetValue(&self) -> &T {
        &self.targetValue
    }

    /// 起始时间。
    pub fn startTimeNanos(&self) -> i64 {
        self.startTimeNanos
    }

    /// 改写起始时间（首帧补齐时用）。
    pub fn setStartTimeNanos(&mut self, nanos: i64) {
        self.startTimeNanos = nanos;
    }

    /// 是否仍在运行。
    pub fn isRunning(&self) -> bool {
        self.isRunning
    }

    /// 取消本次动画；后续不再更新作用域。
    pub fn cancelAnimation(&mut self) {
        self.isRunning = false;
    }

    /// 对齐 `toAnimationState()`。
    pub fn toAnimationState(&self) -> AnimationState<T> {
        AnimationState::new(
            self.typeConverter.clone(),
            self.value.clone(),
            Some(self.velocityVector),
            self.lastFrameTimeNanos,
            self.finishedTimeNanos,
            self.isRunning,
        )
    }

    /// 由帧时间算出播放时间，对齐 `doAnimationFrameWithScale`。
    pub fn playTimeNanos(&self, frameTimeNanos: i64, animation: &AnimationRef<T>) -> i64 {
        let scale = durationScale();
        if scale == 0.0 {
            animation.durationNanos()
        } else {
            ((frameTimeNanos - self.startTimeNanos) as f64 / scale as f64) as i64
        }
    }

    /// 推进一帧，对齐 `doAnimationFrame`（不含外部 `block`）。返回是否为最后一帧。
    pub fn doAnimationFrame(
        &mut self,
        frameTimeNanos: i64,
        playTimeNanos: i64,
        animation: &AnimationRef<T>,
    ) -> bool {
        self.lastFrameTimeNanos = frameTimeNanos;
        self.value = animation.getValueFromNanos(playTimeNanos);
        self.velocityVector = animation.getVelocityVectorFromNanos(playTimeNanos);
        let isLastFrame = animation.isFinishedFromNanos(playTimeNanos);
        if isLastFrame {
            self.finishedTimeNanos = self.lastFrameTimeNanos;
            self.isRunning = false;
        }
        isLastFrame
    }

    /// 把作用域快照回写入 [`AnimationState`]，对齐 `updateState`。
    pub fn updateState(&self, state: &AnimationState<T>) {
        state.setValue(self.value.clone());
        state.copyVelocityFrom(&self.velocityVector);
        state.setFinishedTimeNanos(self.finishedTimeNanos);
        state.setLastFrameTimeNanos(self.lastFrameTimeNanos);
        state.setIsRunning(self.isRunning);
    }
}

impl<T: Clone + 'static> fmt::Debug for AnimationScope<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnimationScope")
            .field("velocityVector", &self.velocityVector)
            .field("lastFrameTimeNanos", &self.lastFrameTimeNanos)
            .field("finishedTimeNanos", &self.finishedTimeNanos)
            .field("startTimeNanos", &self.startTimeNanos)
            .field("isRunning", &self.isRunning)
            .finish_non_exhaustive()
    }
}

/// 逐帧回调，对齐 Kotlin 的 `block`。
pub type FrameBlock<T> = Rc<RefCell<dyn FnMut(&mut AnimationScope<T>)>>;

/// 结束回执回调，替代 Kotlin 的 `suspend` 返回值 / `CancellationException`。
pub type EndBlock<T> = Rc<RefCell<dyn FnMut(AnimationResult<T>, AnimationEndReason)>>;

/// 一次动画结束时的状态快照，对齐 `AnimationResult`。
pub struct AnimationResult<T: Clone + 'static> {
    /// 最后一帧的动画状态，可用于延续动量。
    pub endState: AnimationState<T>,
}

impl<T: Clone + 'static> fmt::Debug for AnimationResult<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnimationResult")
            .field("endState", &self.endState)
            .finish()
    }
}

/// 把闭包包装成可共享的逐帧回调。
pub fn frameBlock<T: Clone + 'static>(
    block: impl FnMut(&mut AnimationScope<T>) + 'static,
) -> FrameBlock<T> {
    Rc::new(RefCell::new(block))
}

/// 把闭包包装成可共享的结束回调。
pub fn endBlock<T: Clone + 'static>(
    block: impl FnMut(AnimationResult<T>, AnimationEndReason) + 'static,
) -> EndBlock<T> {
    Rc::new(RefCell::new(block))
}

/// 正在运行的动画实例。
struct ActiveAnimation<T: Clone + 'static> {
    handle: AnimationHandle,
    animation: AnimationRef<T>,
    scope: AnimationScope<T>,
    endState: AnimationState<T>,
    onFrame: Option<FrameBlock<T>>,
    clampingNeeded: bool,
    mutatorIndex: u64,
}

/// 自动动画值容器，对齐 `Animatable<T, V>`。
///
/// 克隆共享同一份底层状态（与 Kotlin 的对象引用一致）。
#[derive(Clone)]
pub struct Animatable<T: Clone + 'static> {
    inner: Rc<AnimatableInner<T>>,
}

struct AnimatableInner<T: Clone + 'static> {
    typeConverter: ConverterRef<T>,
    label: RefCell<String>,
    state: AnimationState<T>,
    isRunning: MutableState<bool>,
    targetValue: MutableState<T>,
    lowerBound: RefCell<Option<T>>,
    upperBound: RefCell<Option<T>>,
    lowerBoundVector: Cell<AnimationVector>,
    upperBoundVector: Cell<AnimationVector>,
    negativeInfinityBounds: AnimationVector,
    positiveInfinityBounds: AnimationVector,
    defaultSpringSpec: RefCell<AnimationSpec<T>>,
    visibilityThreshold: RefCell<Option<T>>,
    active: RefCell<Option<ActiveAnimation<T>>>,
    onEnd: RefCell<Option<EndBlock<T>>>,
    mutatorIndex: Cell<u64>,
}

impl<T: Clone + 'static> Animatable<T> {
    /// 对齐 `Animatable(initialValue, typeConverter, visibilityThreshold, label)`。
    pub fn new(
        initialValue: T,
        typeConverter: ConverterRef<T>,
        visibilityThreshold: Option<T>,
        label: &str,
    ) -> Self {
        let zeroVector = typeConverter.createZeroVectorFrom(&initialValue);
        let dims = zeroVector.dimens().max(1);
        let negativeInfinityBounds = infinityVector(f32::NEG_INFINITY, dims);
        let positiveInfinityBounds = infinityVector(f32::INFINITY, dims);
        let state = AnimationState::new(
            typeConverter.clone(),
            initialValue.clone(),
            Some(zeroVector),
            UNSPECIFIED_TIME,
            UNSPECIFIED_TIME,
            false,
        );
        let defaultSpringSpec = AnimationSpec::Spring(SpringSpec {
            dampingRatio: DAMPING_RATIO_NO_BOUNCY,
            stiffness: STIFFNESS_MEDIUM,
            visibilityThreshold: visibilityThreshold.clone(),
        });
        Self {
            inner: Rc::new(AnimatableInner {
                typeConverter,
                label: RefCell::new(label.to_string()),
                state,
                isRunning: mutableStateOf(false),
                targetValue: mutableStateOf(initialValue),
                lowerBound: RefCell::new(None),
                upperBound: RefCell::new(None),
                lowerBoundVector: Cell::new(negativeInfinityBounds),
                upperBoundVector: Cell::new(positiveInfinityBounds),
                negativeInfinityBounds,
                positiveInfinityBounds,
                defaultSpringSpec: RefCell::new(defaultSpringSpec),
                visibilityThreshold: RefCell::new(visibilityThreshold),
                active: RefCell::new(None),
                onEnd: RefCell::new(None),
                mutatorIndex: Cell::new(0),
            }),
        }
    }

    /// 无可见性阈值的常用构造。
    pub fn withDefaults(initialValue: T, typeConverter: ConverterRef<T>) -> Self {
        Self::new(initialValue, typeConverter, None, "Animatable")
    }

    /// 值类型转换器。
    pub fn typeConverter(&self) -> ConverterRef<T> {
        self.inner.typeConverter.clone()
    }

    /// 动画标签。
    pub fn label(&self) -> String {
        self.inner.label.borrow().clone()
    }

    /// 设置标签。
    pub fn setLabel(&self, label: &str) {
        *self.inner.label.borrow_mut() = label.to_string();
    }

    /// 当前值（读取会登记组合依赖）。
    pub fn value(&self) -> T {
        self.inner.state.value()
    }

    /// 当前速度向量。
    pub fn velocityVector(&self) -> AnimationVector {
        self.inner.state.velocityVector()
    }

    /// 当前速度。
    pub fn velocity(&self) -> T {
        self.inner.state.velocity()
    }

    /// 是否正在动画。
    pub fn isRunning(&self) -> bool {
        self.inner.isRunning.get()
    }

    /// 当前动画的目标值。
    pub fn targetValue(&self) -> T {
        self.inner.targetValue.get()
    }

    /// 下界。
    pub fn lowerBound(&self) -> Option<T> {
        self.inner.lowerBound.borrow().clone()
    }

    /// 上界。
    pub fn upperBound(&self) -> Option<T> {
        self.inner.upperBound.borrow().clone()
    }

    /// 默认弹簧规格（已带入 `visibilityThreshold`）。
    pub fn defaultSpringSpec(&self) -> AnimationSpec<T> {
        self.inner.defaultSpringSpec.borrow().clone()
    }

    /// 可见性阈值。
    pub fn visibilityThreshold(&self) -> Option<T> {
        self.inner.visibilityThreshold.borrow().clone()
    }

    /// 内部动画状态，对齐 `internalState`。
    pub fn state(&self) -> AnimationState<T> {
        self.inner.state.clone()
    }

    /// 可观察值状态，对齐 `asState()`。
    pub fn asState(&self) -> MutableState<T> {
        self.inner.state.valueState()
    }

    /// 设置动画结束回执。
    pub fn setEndCallback(&self, onEnd: EndBlock<T>) {
        *self.inner.onEnd.borrow_mut() = Some(onEnd);
    }

    /// 对齐 `updateBounds(lowerBound, upperBound)`；`None` 表示沿用当前值。
    pub fn updateBounds(&self, lowerBound: Option<T>, upperBound: Option<T>) {
        let lower = lowerBound.or_else(|| self.lowerBound());
        let upper = upperBound.or_else(|| self.upperBound());
        let lowerVector = match &lower {
            Some(value) => self.inner.typeConverter.convertToVector(value),
            None => self.inner.negativeInfinityBounds,
        };
        let upperVector = match &upper {
            Some(value) => self.inner.typeConverter.convertToVector(value),
            None => self.inner.positiveInfinityBounds,
        };
        for index in 0..lowerVector.dimens() {
            assert!(
                lowerVector.get(index) <= upperVector.get(index),
                "Lower bound must be no greater than upper bound on *all* dimensions. \
                 lower bound is greater than upper bound on index {}",
                index
            );
        }
        self.inner.lowerBoundVector.set(lowerVector);
        self.inner.upperBoundVector.set(upperVector);
        *self.inner.lowerBound.borrow_mut() = lower;
        *self.inner.upperBound.borrow_mut() = upper;

        if !self.isRunning() {
            let value = self.value();
            let vector = self.inner.typeConverter.convertToVector(&value);
            if let Some(clampedVector) = clampVectorWith(&self.inner, &vector) {
                let clamped = self.inner.typeConverter.convertFromVector(&clampedVector);
                self.inner.state.setValue(clamped.clone());
                self.inner.targetValue.set(clamped);
            }
        }
    }

    /// 向量形式的上下界快照，供上层复用。
    pub fn bounds(&self) -> (AnimationVector, AnimationVector) {
        (
            self.inner.lowerBoundVector.get(),
            self.inner.upperBoundVector.get(),
        )
    }

    /// 逐维夹紧，对齐 `clampToBounds`。
    fn clampToBounds(&self, value: &T) -> T {
        let vector = self.inner.typeConverter.convertToVector(value);
        let clamped = self.clampVector(&vector);
        match clamped {
            Some(vector) => self.inner.typeConverter.convertFromVector(&vector),
            None => value.clone(),
        }
    }

    /// 返回 `Some` 表示夹紧后确实发生了变化。
    fn clampVector(&self, vector: &AnimationVector) -> Option<AnimationVector> {
        let lower = self.inner.lowerBoundVector.get();
        let upper = self.inner.upperBoundVector.get();
        if lower == self.inner.negativeInfinityBounds && upper == self.inner.positiveInfinityBounds
        {
            return None;
        }
        let mut result = *vector;
        let mut clamped = false;
        for index in 0..result.dimens() {
            let current = result.get(index);
            if current < lower.get(index) || current > upper.get(index) {
                clamped = true;
                result.set(index, current.clamp(lower.get(index), upper.get(index)));
            }
        }
        clamped.then_some(result)
    }

    /// 对齐 `animateTo(targetValue, animationSpec, initialVelocity, block)`。
    ///
    /// 立即返回句柄；逐帧推进由 [`crate::driver`] 负责。
    pub fn animateTo(&self, targetValue: T, animationSpec: AnimationSpec<T>) -> AnimationHandle {
        let velocity = self.velocity();
        self.animateToWith(targetValue, animationSpec, Some(velocity), None)
    }

    /// 使用默认弹簧的 `animateTo`。
    pub fn animateToDefault(&self, targetValue: T) -> AnimationHandle {
        let spec = self.defaultSpringSpec();
        self.animateTo(targetValue, spec)
    }

    /// 带初始速度与逐帧回调的 `animateTo`。
    pub fn animateToWith(
        &self,
        targetValue: T,
        animationSpec: AnimationSpec<T>,
        initialVelocity: Option<T>,
        onFrame: Option<FrameBlock<T>>,
    ) -> AnimationHandle {
        // InterruptionAwareAnimationSpec：正在运行时切换到打断规格。
        let specToUse = match &animationSpec {
            AnimationSpec::InterruptionAware(aware) => {
                if self.isRunning() {
                    aware.interruptionSpec.clone()
                } else {
                    aware.animationSpec.clone()
                }
            }
            other => other.clone(),
        };
        let converter = self.typeConverter();
        let velocity = initialVelocity.unwrap_or_else(|| self.velocity());
        let velocityVector = converter.convertToVector(&velocity);
        let animation: AnimationRef<T> = Rc::new(TargetBasedAnimation::new(
            &specToUse,
            converter,
            self.value(),
            targetValue,
            Some(velocityVector),
        ));
        self.runAnimation(animation, velocityVector, onFrame)
    }

    /// 对齐 `animateDecay(initialVelocity, animationSpec, block)`。
    pub fn animateDecay(
        &self,
        initialVelocity: T,
        animationSpec: DecayAnimationSpec<T>,
    ) -> AnimationHandle {
        self.animateDecayWith(initialVelocity, animationSpec, None)
    }

    /// 带逐帧回调的 `animateDecay`。
    pub fn animateDecayWith(
        &self,
        initialVelocity: T,
        animationSpec: DecayAnimationSpec<T>,
        onFrame: Option<FrameBlock<T>>,
    ) -> AnimationHandle {
        let converter = self.typeConverter();
        let velocityVector = converter.convertToVector(&initialVelocity);
        let animation: AnimationRef<T> = Rc::new(DecayAnimation::new(
            &animationSpec,
            converter,
            self.value(),
            velocityVector,
        ));
        self.runAnimation(animation, velocityVector, onFrame)
    }

    /// 所有动画路径的共同入口，对齐 `runAnimation`。
    fn runAnimation(
        &self,
        animation: AnimationRef<T>,
        initialVelocityVector: AnimationVector,
        onFrame: Option<FrameBlock<T>>,
    ) -> AnimationHandle {
        // 先结束在跑的动画（Kotlin 靠 mutatorMutex + CancellationException）。
        self.cancelActive(AnimationEndReason::Cancelled);
        self.inner.mutatorIndex.set(self.inner.mutatorIndex.get() + 1);
        let mutatorIndex = self.inner.mutatorIndex.get();

        let state = self.inner.state.clone();
        // 存储起始时间，避免被取消流程重置。
        let startTime = state.lastFrameTimeNanos();
        state.setVelocityVector(initialVelocityVector.copy());
        self.inner.targetValue.set(animation.targetValue());
        self.inner.isRunning.set(true);

        let endState = state.copy(None, None, None, Some(UNSPECIFIED_TIME), None);
        let scope = AnimationScope::new(
            animation.getValueFromNanos(0),
            animation.typeConverter(),
            animation.getVelocityVectorFromNanos(0),
            startTime,
            animation.targetValue(),
            startTime,
            true,
        );

        let inner = self.inner.clone();
        let handle = onAnimationFrame(move |frameTime| Self::stepWith(&inner, frameTime));

        *self.inner.active.borrow_mut() = Some(ActiveAnimation {
            handle,
            animation,
            scope,
            endState,
            onFrame,
            clampingNeeded: false,
            mutatorIndex,
        });

        if startTime != UNSPECIFIED_TIME {
            // 已知起始时间时立刻跑「第一帧」，对齐 Kotlin 的 `.apply { doAnimationFrame(..) }`。
            Self::stepWith(&self.inner, startTime);
        }

        handle
    }

    /// 单帧推进：完整复刻 `runAnimation` 里那段 `block` 的时序。
    fn stepWith(inner: &Rc<AnimatableInner<T>>, frameTimeNanos: i64) {
        let Some(mut entry) = inner.active.borrow_mut().take() else {
            return;
        };
        if !entry.scope.isRunning() {
            return;
        }
        if entry.scope.startTimeNanos() == UNSPECIFIED_TIME {
            entry.scope.setLastFrameTimeNanos(frameTimeNanos);
            entry.scope.setStartTimeNanos(frameTimeNanos);
        }
        let playTime = entry.scope.playTimeNanos(frameTimeNanos, &entry.animation);
        entry
            .scope
            .doAnimationFrame(frameTimeNanos, playTime, &entry.animation);
        entry.scope.updateState(&entry.endState);

        // 以下对应 Kotlin 传入 `animate` 的 block。
        entry.scope.updateState(&inner.state);
        let valueVector = inner.typeConverter.convertToVector(entry.scope.value());
        if let Some(vector) = clampVectorWith(inner, &valueVector) {
            let clamped = inner.typeConverter.convertFromVector(&vector);
            inner.state.setValue(clamped.clone());
            entry.endState.setValue(clamped);
            invokeFrameBlock(&mut entry.scope, &entry.onFrame);
            entry.scope.cancelAnimation();
            entry.clampingNeeded = true;
        } else {
            invokeFrameBlock(&mut entry.scope, &entry.onFrame);
        }

        // 逐帧回调里可能又启动了新动画：此时丢弃本次实例。
        if inner.mutatorIndex.get() != entry.mutatorIndex {
            return;
        }

        if entry.scope.isRunning() {
            *inner.active.borrow_mut() = Some(entry);
            return;
        }

        let reason = if entry.clampingNeeded {
            AnimationEndReason::BoundReached
        } else {
            AnimationEndReason::Finished
        };
        let handle = entry.handle;
        let endState = entry.endState.clone();
        drop(entry);
        cancelAnimationFrame(handle);
        endAnimationWith(inner);
        notifyEnd(inner, endState, reason);
    }

    /// 结束/打断当前动画。
    fn cancelActive(&self, reason: AnimationEndReason) {
        if let Some(entry) = self.inner.active.borrow_mut().take() {
            cancelAnimationFrame(entry.handle);
            if reason == AnimationEndReason::Cancelled {
                notifyEnd(&self.inner, entry.endState.clone(), reason);
            }
        }
    }

    /// 对齐 `snapTo(targetValue)`：瞬移到目标值并打断在跑的动画。
    pub fn snapTo(&self, targetValue: T) {
        self.cancelActive(AnimationEndReason::Cancelled);
        let clamped = self.clampToBounds(&targetValue);
        self.inner.state.setValue(clamped.clone());
        self.inner.targetValue.set(clamped);
        endAnimationWith(&self.inner);
    }

    /// 对齐 `stop()`：原地停下，不跳到目标值。
    pub fn stop(&self) {
        self.cancelActive(AnimationEndReason::Cancelled);
        endAnimationWith(&self.inner);
    }

    /// 打断在跑的动画：保留当前值与当前速度，让紧随其后的 [`Self::animateTo`]
    /// 能延续动量（对齐 Kotlin 里取消协程后重新开始 `animateTo` 的中断路径）。
    ///
    /// 与 [`Self::stop`] 的差别在于不清零速度向量。
    pub fn interrupt(&self) {
        self.cancelActive(AnimationEndReason::Cancelled);
        self.inner.state.setLastFrameTimeNanos(UNSPECIFIED_TIME);
        self.inner.state.setIsRunning(false);
        self.inner.isRunning.set(false);
    }

    /// 当前是否挂着未完成的动画。
    pub fn hasActiveAnimation(&self) -> bool {
        self.inner.active.borrow().is_some()
    }

    /// 让在跑的动画直接跳到终点（不触发逐帧回调），用于 `durationScale == 0` 或测试收尾。
    pub fn finishNow(&self) {
        let Some(mut entry) = self.inner.active.borrow_mut().take() else {
            return;
        };
        let duration = entry.animation.durationNanos();
        let frameTime = entry.scope.lastFrameTimeNanos();
        entry
            .scope
            .doAnimationFrame(frameTime, duration, &entry.animation);
        entry.scope.updateState(&entry.endState);
        entry.scope.updateState(&self.inner.state);
        let handle = entry.handle;
        let endState = entry.endState.clone();
        drop(entry);
        cancelAnimationFrame(handle);
        endAnimationWith(&self.inner);
        notifyEnd(&self.inner, endState, AnimationEndReason::Finished);
    }
}

/// 调用用户逐帧回调；借用冲突（回调内反过来驱动动画）时本次跳过，与
/// [`crate::driver`] 的 `try_borrow_mut` 策略一致。
fn invokeFrameBlock<T: Clone + 'static>(
    scope: &mut AnimationScope<T>,
    onFrame: &Option<FrameBlock<T>>,
) {
    if let Some(block) = onFrame {
        if let Ok(mut block) = block.try_borrow_mut() {
            block(scope);
        }
    }
}

/// 对齐 `endAnimation()`。
fn endAnimationWith<T: Clone + 'static>(inner: &AnimatableInner<T>) {
    inner.state.velocityVectorMut().reset();
    inner.state.setLastFrameTimeNanos(UNSPECIFIED_TIME);
    inner.state.setIsRunning(false);
    inner.isRunning.set(false);
}

fn notifyEnd<T: Clone + 'static>(
    inner: &Rc<AnimatableInner<T>>,
    endState: AnimationState<T>,
    reason: AnimationEndReason,
) {
    if let Some(onEnd) = &*inner.onEnd.borrow() {
        if let Ok(mut onEnd) = onEnd.try_borrow_mut() {
            onEnd(AnimationResult { endState }, reason);
        }
    }
}

fn clampVectorWith<T: Clone + 'static>(
    inner: &AnimatableInner<T>,
    vector: &AnimationVector,
) -> Option<AnimationVector> {
    let lower = inner.lowerBoundVector.get();
    let upper = inner.upperBoundVector.get();
    if lower == inner.negativeInfinityBounds && upper == inner.positiveInfinityBounds {
        return None;
    }
    let mut result = *vector;
    let mut clamped = false;
    for index in 0..result.dimens() {
        let current = result.get(index);
        if current < lower.get(index) || current > upper.get(index) {
            clamped = true;
            result.set(index, current.clamp(lower.get(index), upper.get(index)));
        }
    }
    clamped.then_some(result)
}

impl<T: Clone + 'static> PartialEq for Animatable<T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl<T: Clone + 'static> fmt::Debug for Animatable<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Animatable")
            .field("label", &self.inner.label.borrow())
            .field("isRunning", &self.isRunning())
            .field("velocityVector", &self.velocityVector())
            .finish_non_exhaustive()
    }
}

/// 构造各维同值的边界向量。
fn infinityVector(value: f32, dims: usize) -> AnimationVector {
    AnimationVector::new(&vec![value; dims])
}
