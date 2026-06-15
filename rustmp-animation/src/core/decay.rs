//! 对齐 `FloatDecayAnimationSpec.kt` / `VectorizedDecayAnimationSpec.kt` /
//! `DecayAnimationSpec.kt`。
//!
//! 衰减（decay）动画与目标型动画的区别：**没有目标值输入**，终点是动画的自然收敛结果，
//! 因而所有计算只需要「初始值 + 初始速度」两个条件（加上播放时间）。
//!
//! Kotlin 侧 `ComposeAnimationCoreFlags.isNanosecondAnimationSpecEnabled` 决定走毫秒还是纳秒
//! 精度路径；本层与 [`super::vectorized`] 保持一致，恒走纳秒路径。

use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

use crate::core::spring::{MILLIS_TO_NANOS, SECONDS_TO_NANOS};
use crate::core::vector::{AnimationVector, TwoWayConverter};

/// `ExponentialDecayFriction`：指数衰减的固有摩擦系数。
pub const EXPONENTIAL_DECAY_FRICTION: f32 = -4.2;

/// `exponentialDecay` 的默认摩擦倍数。
pub const DEFAULT_FRICTION_MULTIPLIER: f32 = 1.0;

/// `exponentialDecay` 的默认速度阈值（低于该速度视为停止）。
pub const DEFAULT_DECAY_ABS_VELOCITY_THRESHOLD: f32 = 0.1;

/// 单维衰减规格，对齐 `FloatDecayAnimationSpec`。
///
/// 该接口无状态：不持有生命周期，只描述「给定初值与初速度时如何随时间衰减」。
pub trait FloatDecayAnimationSpec {
    /// 速度绝对值阈值，低于此值动画视为结束。
    fn absVelocityThreshold(&self) -> f32;

    /// 播放时间（纳秒）对应的值。
    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: f32,
        initialVelocity: f32,
    ) -> f32;

    /// 动画总时长（纳秒）。
    fn getDurationNanos(&self, initialValue: f32, initialVelocity: f32) -> i64;

    /// 播放时间（纳秒）对应的速度。
    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: f32,
        initialVelocity: f32,
    ) -> f32;

    /// 由初始条件推导出的自然停止位置。
    fn getTargetValue(&self, initialValue: f32, initialVelocity: f32) -> f32;

    /// 毫秒路径别名，对齐 `getValueFromNanos(playTimeMillis * MillisToNanos, ..)`。
    fn getValueFromMillis(&self, playTimeMillis: i64, initialValue: f32, initialVelocity: f32) -> f32 {
        self.getValueFromNanos(playTimeMillis * MILLIS_TO_NANOS, initialValue, initialVelocity)
    }

    /// 毫秒路径别名，对齐 `getDurationMillis`。
    fn getDurationMillis(&self, initialValue: f32, initialVelocity: f32) -> i64 {
        self.getDurationNanos(initialValue, initialVelocity) / MILLIS_TO_NANOS
    }
}

/// 摩擦与速度成正比的衰减动画，对齐 `FloatExponentialDecaySpec`。
///
/// `frictionMultiplier` 越大，摩擦越大，动画越早停下、滑行距离越短。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatExponentialDecaySpec {
    absVelocityThreshold: f32,
    friction: f32,
}

impl FloatExponentialDecaySpec {
    /// 对齐 `FloatExponentialDecaySpec(frictionMultiplier = 1f, absVelocityThreshold = 0.1f)`。
    pub fn new(frictionMultiplier: f32, absVelocityThreshold: f32) -> Self {
        Self {
            absVelocityThreshold: ABS_VELOCITY_THRESHOLD_FLOOR.max(absVelocityThreshold.abs()),
            friction: EXPONENTIAL_DECAY_FRICTION * FRICTION_FLOOR.max(frictionMultiplier),
        }
    }

    /// 实际生效的摩擦系数（`EXPONENTIAL_DECAY_FRICTION * frictionMultiplier`）。
    pub fn friction(&self) -> f32 {
        self.friction
    }
}

/// `max(0.0000001f, abs(absVelocityThreshold))` 的下界。
const ABS_VELOCITY_THRESHOLD_FLOOR: f32 = 0.0000001;

/// `max(0.0001f, frictionMultiplier)` 的下界。
const FRICTION_FLOOR: f32 = 0.0001;

impl Default for FloatExponentialDecaySpec {
    fn default() -> Self {
        Self::new(DEFAULT_FRICTION_MULTIPLIER, DEFAULT_DECAY_ABS_VELOCITY_THRESHOLD)
    }
}

impl FloatDecayAnimationSpec for FloatExponentialDecaySpec {
    fn absVelocityThreshold(&self) -> f32 {
        self.absVelocityThreshold
    }

    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: f32,
        initialVelocity: f32,
    ) -> f32 {
        let deltaT = (playTimeNanos as f64 / SECONDS_TO_NANOS) as f32;
        let friction = self.friction;
        initialValue - initialVelocity / friction
            + initialVelocity / friction * (friction * deltaT).exp()
    }

    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        _initialValue: f32,
        initialVelocity: f32,
    ) -> f32 {
        let deltaT = (playTimeNanos as f64 / SECONDS_TO_NANOS) as f32;
        initialVelocity * (deltaT * self.friction).exp()
    }

    fn getDurationNanos(&self, _initialValue: f32, initialVelocity: f32) -> i64 {
        // `getVelocity` 的逆运算：`v(t) = v0 * e^(friction * t) == threshold`。
        let ratio = (self.absVelocityThreshold / initialVelocity.abs()) as f64;
        let seconds = SECONDS_TO_NANOS * ratio.ln() / self.friction as f64;
        (seconds as i64).max(0)
    }

    fn getTargetValue(&self, initialValue: f32, initialVelocity: f32) -> f32 {
        if initialVelocity.abs() <= self.absVelocityThreshold {
            return initialValue;
        }
        // Kotlin 侧这段以 Double 求 `duration` 与 `exp`，最后 `toFloat()` 再参与 Float 运算。
        let duration: f64 = ((self.absVelocityThreshold / initialVelocity).abs() as f64)
            .ln()
            / self.friction as f64
            * 1000.0;
        let friction = self.friction;
        let decayed = (friction as f64 * duration / 1000.0).exp() as f32;
        initialValue - initialVelocity / friction + initialVelocity / friction * decayed
    }
}

/// 向量化衰减规格，对齐 `VectorizedDecayAnimationSpec<V>`。
///
/// Kotlin 的泛型 `V` 在本层由 [`AnimationVector`] 的 `dims` 承担，因此 trait 是 object-safe 的。
pub trait VectorizedDecayAnimationSpec {
    /// 速度绝对值阈值。
    fn absVelocityThreshold(&self) -> f32;

    /// 播放时间（纳秒）对应的向量值。
    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector;

    /// 各维时长取最大值，对齐 Kotlin 默认语义。
    fn getDurationNanos(
        &self,
        initialValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> i64;

    /// 播放时间（纳秒）对应的向量速度。
    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector;

    /// 由初始条件推导出的目标向量。
    fn getTargetValue(
        &self,
        initialValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector;

    /// 对齐 `getValueFromMillis`。
    fn getValueFromMillis(
        &self,
        playTimeMillis: i64,
        initialValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        self.getValueFromNanos(
            playTimeMillis * MILLIS_TO_NANOS,
            initialValue,
            initialVelocity,
        )
    }

    /// 对齐 `getDurationMillis`。
    fn getDurationMillis(
        &self,
        initialValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> i64 {
        self.getDurationNanos(initialValue, initialVelocity) / MILLIS_TO_NANOS
    }
}

/// 向量化衰减规格的共享句柄。
pub type VectorizedDecaySpecRef = Rc<dyn VectorizedDecayAnimationSpec>;

/// 把单维衰减规格逐维应用，对齐 `VectorizedFloatDecaySpec`。
pub struct VectorizedFloatDecaySpec {
    floatDecaySpec: Rc<dyn FloatDecayAnimationSpec>,
    absVelocityThreshold: f32,
}

impl VectorizedFloatDecaySpec {
    /// 对齐 `VectorizedFloatDecaySpec(floatDecaySpec)`。
    pub fn new(floatDecaySpec: Rc<dyn FloatDecayAnimationSpec>) -> Self {
        let absVelocityThreshold = floatDecaySpec.absVelocityThreshold();
        Self {
            floatDecaySpec,
            absVelocityThreshold,
        }
    }
}

impl VectorizedDecayAnimationSpec for VectorizedFloatDecaySpec {
    fn absVelocityThreshold(&self) -> f32 {
        self.absVelocityThreshold
    }

    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        let mut result = initialValue.newInstance();
        for index in 0..result.dimens() {
            let value = self.floatDecaySpec.getValueFromNanos(
                playTimeNanos,
                initialValue.get(index),
                initialVelocity.get(index),
            );
            result.set(index, value);
        }
        result
    }

    fn getDurationNanos(
        &self,
        initialValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> i64 {
        let mut maxDuration = 0i64;
        for index in 0..initialValue.dimens() {
            let duration = self
                .floatDecaySpec
                .getDurationNanos(initialValue.get(index), initialVelocity.get(index));
            maxDuration = maxDuration.max(duration);
        }
        maxDuration
    }

    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        let mut result = initialValue.newInstance();
        for index in 0..result.dimens() {
            let velocity = self.floatDecaySpec.getVelocityFromNanos(
                playTimeNanos,
                initialValue.get(index),
                initialVelocity.get(index),
            );
            result.set(index, velocity);
        }
        result
    }

    fn getTargetValue(
        &self,
        initialValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        let mut result = initialValue.newInstance();
        for index in 0..result.dimens() {
            let value = self
                .floatDecaySpec
                .getTargetValue(initialValue.get(index), initialVelocity.get(index));
            result.set(index, value);
        }
        result
    }
}

/// 衰减规格的内部表示。
enum DecaySpecKind {
    /// 逐维应用某个单维衰减规格，对齐 `DecayAnimationSpecImpl`。
    Float(Rc<dyn FloatDecayAnimationSpec>),
    /// 直接持有向量化规格。
    Vectorized(VectorizedDecaySpecRef),
    /// 自定义工厂，对齐 Kotlin 里自行实现 `DecayAnimationSpec<T>` 的写法。
    Custom(Rc<dyn Fn() -> VectorizedDecaySpecRef>),
}

/// 衰减动画配置，对齐 `DecayAnimationSpec<T>`。
///
/// `T` 只用于类型约束：本层的 [`VectorizedDecayAnimationSpec`] 不区分泛型维度，
/// 所以 [`Self::vectorize`] 收到的转换器不会被使用（与 Kotlin 的
/// `DecayAnimationSpecImpl` 行为一致）。
pub struct DecayAnimationSpec<T: Clone + 'static> {
    kind: DecaySpecKind,
    marker: PhantomData<T>,
}

impl<T: Clone + 'static> Clone for DecayAnimationSpec<T> {
    fn clone(&self) -> Self {
        Self {
            kind: match &self.kind {
                DecaySpecKind::Float(spec) => DecaySpecKind::Float(spec.clone()),
                DecaySpecKind::Vectorized(spec) => DecaySpecKind::Vectorized(spec.clone()),
                DecaySpecKind::Custom(factory) => DecaySpecKind::Custom(factory.clone()),
            },
            marker: PhantomData,
        }
    }
}

impl<T: Clone + 'static> fmt::Debug for DecayAnimationSpec<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match &self.kind {
            DecaySpecKind::Float(_) => "Float",
            DecaySpecKind::Vectorized(_) => "Vectorized",
            DecaySpecKind::Custom(_) => "Custom",
        };
        f.debug_struct("DecayAnimationSpec")
            .field("kind", &kind)
            .finish()
    }
}

impl<T: Clone + 'static> DecayAnimationSpec<T> {
    /// 由单维衰减规格构造，对齐 `FloatDecayAnimationSpec.generateDecayAnimationSpec()`。
    pub fn fromFloat(floatDecaySpec: Rc<dyn FloatDecayAnimationSpec>) -> Self {
        Self {
            kind: DecaySpecKind::Float(floatDecaySpec),
            marker: PhantomData,
        }
    }

    /// 由向量化衰减规格构造。
    pub fn fromVectorized(spec: VectorizedDecaySpecRef) -> Self {
        Self {
            kind: DecaySpecKind::Vectorized(spec),
            marker: PhantomData,
        }
    }

    /// 由工厂闭包构造，用于自定义衰减曲线。
    pub fn fromFactory(factory: impl Fn() -> VectorizedDecaySpecRef + 'static) -> Self {
        Self {
            kind: DecaySpecKind::Custom(Rc::new(factory)),
            marker: PhantomData,
        }
    }

    /// 对齐 `DecayAnimationSpec.vectorize(typeConverter)`。
    pub fn vectorize(&self, _converter: &dyn TwoWayConverter<T>) -> VectorizedDecaySpecRef {
        match &self.kind {
            DecaySpecKind::Float(spec) => Rc::new(VectorizedFloatDecaySpec::new(spec.clone())),
            DecaySpecKind::Vectorized(spec) => spec.clone(),
            DecaySpecKind::Custom(factory) => factory(),
        }
    }

    /// 无需转换器的向量化入口，便于在纯向量场景下复用同一规格。
    pub fn vectorizeVector(&self) -> VectorizedDecaySpecRef {
        match &self.kind {
            DecaySpecKind::Float(spec) => Rc::new(VectorizedFloatDecaySpec::new(spec.clone())),
            DecaySpecKind::Vectorized(spec) => spec.clone(),
            DecaySpecKind::Custom(factory) => factory(),
        }
    }

    /// 对齐 `DecayAnimationSpec<T>.calculateTargetValue(typeConverter, initialValue, initialVelocity)`。
    pub fn calculateTargetValue(
        &self,
        converter: &dyn TwoWayConverter<T>,
        initialValue: &T,
        initialVelocity: &T,
    ) -> T {
        let vectorized = self.vectorize(converter);
        let target = vectorized.getTargetValue(
            &converter.convertToVector(initialValue),
            &converter.convertToVector(initialVelocity),
        );
        converter.convertFromVector(&target)
    }
}

/// 对齐 `exponentialDecay(frictionMultiplier, absVelocityThreshold)`。
pub fn exponentialDecay<T: Clone + 'static>(
    frictionMultiplier: f32,
    absVelocityThreshold: f32,
) -> DecayAnimationSpec<T> {
    DecayAnimationSpec::fromFloat(Rc::new(FloatExponentialDecaySpec::new(
        frictionMultiplier,
        absVelocityThreshold,
    )))
}

/// `exponentialDecay()` 的默认参数版本。
pub fn exponentialDecayDefaults<T: Clone + 'static>() -> DecayAnimationSpec<T> {
    exponentialDecay(DEFAULT_FRICTION_MULTIPLIER, DEFAULT_DECAY_ABS_VELOCITY_THRESHOLD)
}

/// 把某个单维衰减规格包装成 `DecayAnimationSpec<T>`，
/// 对齐 `FloatDecayAnimationSpec.generateDecayAnimationSpec()`。
pub fn generateDecayAnimationSpec<T: Clone + 'static>(
    floatDecaySpec: Rc<dyn FloatDecayAnimationSpec>,
) -> DecayAnimationSpec<T> {
    DecayAnimationSpec::fromFloat(floatDecaySpec)
}

/// 包装一个向量化衰减规格，便于跨模块共享。
pub fn vectorizedDecay(spec: impl VectorizedDecayAnimationSpec + 'static) -> VectorizedDecaySpecRef {
    Rc::new(spec)
}
