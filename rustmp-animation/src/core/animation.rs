//! 对齐 `Animation.kt`：`Animation` / `TargetBasedAnimation` / `DecayAnimation`。
//!
//! `Animation` 是「已知起止条件、只需传播放时间」的查询封装：它不管理生命周期，
//! 只是 [`super::vectorized::VectorizedAnimationSpec`] 与
//! [`super::decay::FloatDecayAnimationSpec`] 的便捷门面。有生命周期的用法请走
//! [`super::animatable::Animatable`] 与 [`super::transition::Transition`]。

use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::Rc;

use crate::core::decay::{
    DecayAnimationSpec, FloatDecayAnimationSpec, VectorizedDecaySpecRef,
    generateDecayAnimationSpec,
};
use crate::core::spec::AnimationSpec;
use crate::core::spring::MILLIS_TO_NANOS;
use crate::core::vector::{AnimationVector, AnimationVector1D, TwoWayConverter};
use crate::core::vectorized::VectorizedSpecRef;

/// `AnimationConstants.UnspecifiedTime`：动画时间尚未确定的哨兵值。
pub const UNSPECIFIED_TIME: i64 = i64::MIN;

/// 共享的类型转换器句柄。
pub type ConverterRef<T> = Rc<dyn TwoWayConverter<T>>;

/// 可查询的动画，对齐 `Animation<T, V>`。
///
/// 泛型 `V` 由 [`AnimationVector`] 的维度承载，因此本 trait 只有一个类型参数。
pub trait Animation<T: Clone + 'static> {
    /// 动画运行结束的时长（纳秒）。
    fn durationNanos(&self) -> i64;

    /// 值/速度所用到的双向转换器。
    fn typeConverter(&self) -> ConverterRef<T>;

    ///  uninterrupted 情况下的终点值。
    fn targetValue(&self) -> T;

    /// 是否为无限动画。
    fn isInfinite(&self) -> bool;

    /// 播放时间对应的值。
    fn getValueFromNanos(&self, playTimeNanos: i64) -> T;

    /// 播放时间对应的速度向量。
    fn getVelocityVectorFromNanos(&self, playTimeNanos: i64) -> AnimationVector;

    /// 播放时间对应的速度。
    fn getVelocityFromNanos(&self, playTimeNanos: i64) -> T {
        self.typeConverter()
            .convertFromVector(&self.getVelocityVectorFromNanos(playTimeNanos))
    }

    /// 动画是否已结束，对齐默认实现 `playTimeNanos >= durationNanos`。
    fn isFinishedFromNanos(&self, playTimeNanos: i64) -> bool {
        playTimeNanos >= self.durationNanos()
    }

    /// 对齐 `Animation.durationMillis`。
    fn durationMillis(&self) -> i64 {
        self.durationNanos() / MILLIS_TO_NANOS
    }
}

/// 动画句柄。
pub type AnimationRef<T> = Rc<dyn Animation<T>>;

/// 有终点的动画，对齐 `TargetBasedAnimation<T, V>`。
///
/// Kotlin 用 `mutableInitialValue` / `mutableTargetValue` 原地替换起止值以复用同一份
/// `VectorizedAnimationSpec`（`Transition` 的子动画合并依赖这一点），这里用内部可变性实现。
pub struct TargetBasedAnimation<T: Clone + 'static> {
    animationSpec: VectorizedSpecRef,
    typeConverter: ConverterRef<T>,
    initialValue: RefCell<T>,
    targetValue: RefCell<T>,
    initialValueVector: RefCell<AnimationVector>,
    targetValueVector: RefCell<AnimationVector>,
    initialVelocityVector: AnimationVector,
    durationNanos: Cell<i64>,
    endVelocity: RefCell<Option<AnimationVector>>,
}

impl<T: Clone + 'static> TargetBasedAnimation<T> {
    /// 对齐主构造函数：直接把已向量化的规格传进来。
    pub fn withVectorizedSpec(
        animationSpec: VectorizedSpecRef,
        typeConverter: ConverterRef<T>,
        initialValue: T,
        targetValue: T,
        initialVelocityVector: Option<AnimationVector>,
    ) -> Self {
        let initialValueVector = typeConverter.convertToVector(&initialValue);
        let targetValueVector = typeConverter.convertToVector(&targetValue);
        let initialVelocityVector = match initialVelocityVector {
            Some(velocity) => velocity.copy(),
            None => typeConverter.convertToVector(&initialValue).newInstance(),
        };
        Self {
            animationSpec,
            typeConverter,
            initialValue: RefCell::new(initialValue),
            targetValue: RefCell::new(targetValue),
            initialValueVector: RefCell::new(initialValueVector),
            targetValueVector: RefCell::new(targetValueVector),
            initialVelocityVector,
            durationNanos: Cell::new(-1),
            endVelocity: RefCell::new(None),
        }
    }

    /// 对齐 `TargetBasedAnimation(animationSpec, typeConverter, initialValue, targetValue,
    /// initialVelocityVector)`，速度以向量形式给出。
    pub fn new(
        animationSpec: &AnimationSpec<T>,
        typeConverter: ConverterRef<T>,
        initialValue: T,
        targetValue: T,
        initialVelocityVector: Option<AnimationVector>,
    ) -> Self {
        let vectorized = animationSpec.vectorize(typeConverter.as_ref());
        Self::withVectorizedSpec(
            vectorized,
            typeConverter,
            initialValue,
            targetValue,
            initialVelocityVector,
        )
    }

    /// 对齐公开重载 `TargetBasedAnimation(..., initialVelocity: T)`：速度取类型形式。
    pub fn withVelocity(
        animationSpec: &AnimationSpec<T>,
        typeConverter: ConverterRef<T>,
        initialValue: T,
        targetValue: T,
        initialVelocity: &T,
    ) -> Self {
        let velocity = typeConverter.convertToVector(initialVelocity);
        Self::new(
            animationSpec,
            typeConverter,
            initialValue,
            targetValue,
            Some(velocity),
        )
    }

    /// 初始速度向量（只读副本）。
    pub fn initialVelocityVector(&self) -> AnimationVector {
        self.initialVelocityVector
    }

    /// 底层向量化规格。
    pub fn animationSpec(&self) -> &VectorizedSpecRef {
        &self.animationSpec
    }

    /// 当前起点值。
    pub fn initialValue(&self) -> T {
        self.initialValue.borrow().clone()
    }

    /// 对齐 `mutableInitialValue` 的 setter：仅在变化时刷新向量并失效缓存。
    ///
    /// Kotlin 直接比较 `T`；本层的 `T` 不要求 `PartialEq`，故改成比较转换后的向量。
    pub fn setInitialValue(&self, value: T) {
        let vector = self.typeConverter.convertToVector(&value);
        if vector != *self.initialValueVector.borrow() {
            *self.initialValue.borrow_mut() = value;
            *self.initialValueVector.borrow_mut() = vector;
            *self.endVelocity.borrow_mut() = None;
            self.durationNanos.set(-1);
        }
    }

    /// 当前终点值。
    pub fn target(&self) -> T {
        self.targetValue.borrow().clone()
    }

    /// 对齐 `mutableTargetValue` 的 setter。
    pub fn setTargetValue(&self, value: T) {
        let vector = self.typeConverter.convertToVector(&value);
        if vector != *self.targetValueVector.borrow() {
            *self.targetValue.borrow_mut() = value;
            *self.targetValueVector.borrow_mut() = vector;
            *self.endVelocity.borrow_mut() = None;
            self.durationNanos.set(-1);
        }
    }

    fn initialValueVector(&self) -> AnimationVector {
        *self.initialValueVector.borrow()
    }

    fn targetValueVector(&self) -> AnimationVector {
        *self.targetValueVector.borrow()
    }

    fn endVelocity(&self) -> AnimationVector {
        if let Some(velocity) = *self.endVelocity.borrow() {
            return velocity;
        }
        let velocity = self.animationSpec.getEndVelocity(
            &self.initialValueVector(),
            &self.targetValueVector(),
            &self.initialVelocityVector,
        );
        *self.endVelocity.borrow_mut() = Some(velocity);
        velocity
    }
}

impl<T: Clone + 'static> fmt::Debug for TargetBasedAnimation<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TargetBasedAnimation")
            .field("initialVelocity", &self.initialVelocityVector)
            .field("durationMillis", &self.durationMillis())
            .finish_non_exhaustive()
    }
}

impl<T: Clone + 'static> Animation<T> for TargetBasedAnimation<T> {
    fn durationNanos(&self) -> i64 {
        let cached = self.durationNanos.get();
        if cached < 0 {
            let computed = self.animationSpec.getDurationNanos(
                &self.initialValueVector(),
                &self.targetValueVector(),
                &self.initialVelocityVector,
            );
            self.durationNanos.set(computed);
            computed
        } else {
            cached
        }
    }

    fn typeConverter(&self) -> ConverterRef<T> {
        self.typeConverter.clone()
    }

    fn targetValue(&self) -> T {
        self.target()
    }

    fn isInfinite(&self) -> bool {
        self.animationSpec.isInfinite()
    }

    fn getValueFromNanos(&self, playTimeNanos: i64) -> T {
        if !self.isFinishedFromNanos(playTimeNanos) {
            let value = self.animationSpec.getValueFromNanos(
                playTimeNanos,
                &self.initialValueVector(),
                &self.targetValueVector(),
                &self.initialVelocityVector,
            );
            // androidx 在此处逐维断言非 NaN（b/232030217 的临时校验），
            // 本工程保留 debug_assert 级别，release 不做额外分支。
            debug_assert!(
                (0..value.dimens()).all(|index| !value.get(index).is_nan()),
                "AnimationVector cannot contain a NaN: {:?}",
                value
            );
            self.typeConverter.convertFromVector(&value)
        } else {
            self.target()
        }
    }

    fn getVelocityVectorFromNanos(&self, playTimeNanos: i64) -> AnimationVector {
        if !self.isFinishedFromNanos(playTimeNanos) {
            self.animationSpec.getVelocityFromNanos(
                playTimeNanos,
                &self.initialValueVector(),
                &self.targetValueVector(),
                &self.initialVelocityVector,
            )
        } else {
            self.endVelocity()
        }
    }
}

/// 衰减动画，对齐 `DecayAnimation<T, V>`。
pub struct DecayAnimation<T: Clone + 'static> {
    animationSpec: VectorizedDecaySpecRef,
    typeConverter: ConverterRef<T>,
    initialValue: T,
    initialVelocityVector: AnimationVector,
    initialValueVector: AnimationVector,
    endVelocity: AnimationVector,
    targetValue: T,
    durationNanos: i64,
}

impl<T: Clone + 'static> DecayAnimation<T> {
    /// 对齐主构造函数（速度以向量给出）。
    pub fn withVectorizedSpec(
        animationSpec: VectorizedDecaySpecRef,
        typeConverter: ConverterRef<T>,
        initialValue: T,
        initialVelocityVector: AnimationVector,
    ) -> Self {
        let initialValueVector = typeConverter.convertToVector(&initialValue);
        let velocity = initialVelocityVector.copy();
        let targetVector = animationSpec.getTargetValue(&initialValueVector, &velocity);
        let targetValue = typeConverter.convertFromVector(&targetVector);
        let durationNanos = animationSpec.getDurationNanos(&initialValueVector, &velocity);
        let threshold = animationSpec.absVelocityThreshold();
        let mut endVelocity = animationSpec
            .getVelocityFromNanos(durationNanos, &initialValueVector, &velocity)
            .copy();
        for index in 0..endVelocity.dimens() {
            let clamped = endVelocity.get(index).clamp(-threshold, threshold);
            endVelocity.set(index, clamped);
        }
        Self {
            animationSpec,
            typeConverter,
            initialValue,
            initialVelocityVector: velocity,
            initialValueVector,
            endVelocity,
            targetValue,
            durationNanos,
        }
    }

    /// 对齐 `DecayAnimation(animationSpec, typeConverter, initialValue, initialVelocityVector)`。
    pub fn new(
        animationSpec: &DecayAnimationSpec<T>,
        typeConverter: ConverterRef<T>,
        initialValue: T,
        initialVelocityVector: AnimationVector,
    ) -> Self {
        let vectorized = animationSpec.vectorize(typeConverter.as_ref());
        Self::withVectorizedSpec(
            vectorized,
            typeConverter,
            initialValue,
            initialVelocityVector,
        )
    }

    /// 对齐 `DecayAnimation(animationSpec, typeConverter, initialValue, initialVelocity: T)`。
    pub fn withVelocity(
        animationSpec: &DecayAnimationSpec<T>,
        typeConverter: ConverterRef<T>,
        initialValue: T,
        initialVelocity: &T,
    ) -> Self {
        let velocity = typeConverter.convertToVector(initialVelocity);
        Self::new(animationSpec, typeConverter, initialValue, velocity)
    }

    /// 起点值。
    pub fn initialValue(&self) -> T {
        self.initialValue.clone()
    }

    /// 初始速度向量。
    pub fn initialVelocityVector(&self) -> AnimationVector {
        self.initialVelocityVector
    }

    /// 底层向量化衰减规格。
    pub fn animationSpec(&self) -> &VectorizedDecaySpecRef {
        &self.animationSpec
    }
}

impl<T: Clone + 'static> fmt::Debug for DecayAnimation<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DecayAnimation")
            .field("durationMillis", &self.durationMillis())
            .finish_non_exhaustive()
    }
}

impl<T: Clone + 'static> Animation<T> for DecayAnimation<T> {
    fn durationNanos(&self) -> i64 {
        self.durationNanos
    }

    fn typeConverter(&self) -> ConverterRef<T> {
        self.typeConverter.clone()
    }

    fn targetValue(&self) -> T {
        self.targetValue.clone()
    }

    fn isInfinite(&self) -> bool {
        false
    }

    fn getValueFromNanos(&self, playTimeNanos: i64) -> T {
        if self.isFinishedFromNanos(playTimeNanos) {
            return self.targetValue.clone();
        }
        let value = self.animationSpec.getValueFromNanos(
            playTimeNanos,
            &self.initialValueVector,
            &self.initialVelocityVector,
        );
        self.typeConverter.convertFromVector(&value)
    }

    fn getVelocityVectorFromNanos(&self, playTimeNanos: i64) -> AnimationVector {
        if self.isFinishedFromNanos(playTimeNanos) {
            return self.endVelocity;
        }
        self.animationSpec.getVelocityFromNanos(
            playTimeNanos,
            &self.initialValueVector,
            &self.initialVelocityVector,
        )
    }
}

/// 对齐 `fun DecayAnimation(animationSpec: FloatDecayAnimationSpec, initialValue, initialVelocity)`
/// 的单维便捷构造。
pub fn decayAnimationOfFloat(
    animationSpec: Rc<dyn FloatDecayAnimationSpec>,
    initialValue: f32,
    initialVelocity: f32,
) -> DecayAnimation<f32> {
    use crate::core::vector::FloatVectorConverter;

    let spec: DecayAnimationSpec<f32> = generateDecayAnimationSpec(animationSpec);
    let converter: ConverterRef<f32> = Rc::new(FloatVectorConverter);
    let velocity = AnimationVector1D(initialVelocity);
    DecayAnimation::withVectorizedSpec(
        spec.vectorize(converter.as_ref()),
        converter,
        initialValue,
        velocity,
    )
}

/// 对齐 `VectorizedAnimationSpec<V>.createAnimation(initialValue, targetValue, initialVelocity)`：
/// 纯向量场景下的快捷入口（`T == AnimationVector`）。
pub fn createAnimation(
    animationSpec: VectorizedSpecRef,
    initialValue: AnimationVector,
    targetValue: AnimationVector,
    initialVelocity: AnimationVector,
) -> AnimationRef<AnimationVector> {
    let animation = TargetBasedAnimation::withVectorizedSpec(
        animationSpec,
        identityConverter(),
        initialValue,
        targetValue,
        Some(initialVelocity),
    );
    Rc::new(animation)
}

/// `AnimationVector` 自身的恒等转换器，对齐 `TwoWayConverter({ it }, { it })`。
pub fn identityConverter() -> ConverterRef<AnimationVector> {
    use crate::core::vector::ConverterFn;

    Rc::new(ConverterFn::new(
        |value: &AnimationVector| *value,
        |vector: &AnimationVector| *vector,
    ))
}
