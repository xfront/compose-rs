//! 对齐 `AnimationVectors.kt` / `VectorConverters.kt` / `VisibilityThresholds.kt`。
//!
//! Kotlin 侧用 `sealed class AnimationVector` + 泛型 `V : AnimationVector` 表达 1D~4D；
//! Rust 侧改为「维度 + 定长数组」的单值类型，语义等价（`get` 越界读 0、写忽略），
//! 同时避免了全套 API 的二次泛型参数。

use std::marker::PhantomData;

use rustmp_runtime::runtime::Color;

use crate::core::geometry::{Dp, DpOffset, IntOffset, IntSize, Rect};
use crate::core::Offset;
use crate::core::Size;

/// `AnimationVector` 支持的最大维度（对齐 Kotlin 的 `AnimationVector4D`）。
pub const MAX_VECTOR_DIMS: usize = 4;

/// 可动画的向量：把任意数据类型按维度摊平后的表示。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimationVector {
    dims: usize,
    values: [f32; MAX_VECTOR_DIMS],
}

/// 对齐 `AnimationVector1D(v1)`。
pub fn AnimationVector1D(value: f32) -> AnimationVector {
    AnimationVector::new(&[value])
}

/// 对齐 `AnimationVector2D(v1, v2)`。
pub fn AnimationVector2D(v1: f32, v2: f32) -> AnimationVector {
    AnimationVector::new(&[v1, v2])
}

/// 对齐 `AnimationVector3D(v1, v2, v3)`。
pub fn AnimationVector3D(v1: f32, v2: f32, v3: f32) -> AnimationVector {
    AnimationVector::new(&[v1, v2, v3])
}

/// 对齐 `AnimationVector4D(v1, v2, v3, v4)`。
pub fn AnimationVector4D(v1: f32, v2: f32, v3: f32, v4: f32) -> AnimationVector {
    AnimationVector::new(&[v1, v2, v3, v4])
}

/// 对齐 `AnimationVector(v1)` 系列重载：按切片长度决定维度。
pub fn AnimationVectorOf(values: &[f32]) -> AnimationVector {
    AnimationVector::new(values)
}

impl AnimationVector {
    /// 以给定维度创建全零向量；最多 4 维。
    pub fn new(values: &[f32]) -> Self {
        let dims = values.len().min(MAX_VECTOR_DIMS);
        let mut array = [0.0f32; MAX_VECTOR_DIMS];
        array[..dims].copy_from_slice(&values[..dims]);
        Self {
            dims,
            values: array,
        }
    }

    /// 指定维度的零向量，对齐 `newInstance()`。
    pub fn withDims(dims: usize) -> Self {
        Self {
            dims: dims.min(MAX_VECTOR_DIMS),
            values: [0.0f32; MAX_VECTOR_DIMS],
        }
    }

    /// 对齐 `AnimationVector.size`。
    pub fn dimens(&self) -> usize {
        self.dims
    }

    /// 对齐 `get(index)`：越界读回 0。
    pub fn get(&self, index: usize) -> f32 {
        self.values.get(index).copied().unwrap_or(0.0)
    }

    /// 对齐 `set(index, value)`：越界写被忽略。
    pub fn set(&mut self, index: usize, value: f32) {
        if let Some(slot) = self.values.get_mut(index) {
            *slot = value;
        }
    }

    /// 各分量的只读视图，对齐 `FloatArray` 遍历。
    pub fn asSlice(&self) -> &[f32] {
        &self.values[..self.dims]
    }

    /// 各分量的可变视图。
    pub fn asSliceMut(&mut self) -> &mut [f32] {
        let dims = self.dims;
        &mut self.values[..dims]
    }

    /// 第 1 维，对齐 `AnimationVector1D.value` / `AnimationVector.v1`。
    pub fn value(&self) -> f32 {
        self.get(0)
    }

    /// 对齐 `AnimationVector.v1`。
    pub fn v1(&self) -> f32 {
        self.get(0)
    }

    /// 对齐 `AnimationVector.v2`。
    pub fn v2(&self) -> f32 {
        self.get(1)
    }

    /// 对齐 `AnimationVector.v3`。
    pub fn v3(&self) -> f32 {
        self.get(2)
    }

    /// 对齐 `AnimationVector.v4`。
    pub fn v4(&self) -> f32 {
        self.get(3)
    }

    /// 对齐 `AnimationVector.x`。
    pub fn x(&self) -> f32 {
        self.get(0)
    }

    /// 对齐 `AnimationVector.y`。
    pub fn y(&self) -> f32 {
        self.get(1)
    }

    /// 对齐 `AnimationVector.z`。
    pub fn z(&self) -> f32 {
        self.get(2)
    }

    /// 对齐 `AnimationVector.w`。
    pub fn w(&self) -> f32 {
        self.get(3)
    }

    /// 对齐 `newInstance()`：同维度零向量。
    pub fn newInstance(&self) -> AnimationVector {
        Self::withDims(self.dims)
    }

    /// 对齐 `copy()`。
    pub fn copy(&self) -> AnimationVector {
        *self
    }

    /// 对齐 `copyFrom(source)`。
    pub fn copyFrom(&mut self, source: &AnimationVector) {
        self.dims = source.dims;
        self.values = source.values;
    }

    /// 对齐 `reset()`：清零但保留维度。
    pub fn reset(&mut self) {
        self.values = [0.0f32; MAX_VECTOR_DIMS];
    }

    /// 逐维 `lerp`，对齐 `VectorizedMonoSplineKeyframesSpec` 里的插值写法。
    pub fn lerp(&self, other: &AnimationVector, fraction: f32) -> AnimationVector {
        let dims = self.dims.max(other.dims);
        let mut result = Self::withDims(dims);
        for index in 0..dims {
            result.set(index, lerp(self.get(index), other.get(index), fraction));
        }
        result
    }

    /// 逐维取最大值，用于 `Animatable.updateBounds` 的向量上界。
    pub fn clampBetween(&self, lower: &AnimationVector, upper: &AnimationVector) -> AnimationVector {
        let dims = self.dims;
        let mut result = *self;
        for index in 0..dims {
            let clamped = self
                .get(index)
                .max(lower.get(index))
                .min(upper.get(index));
            result.set(index, clamped);
        }
        result
    }

    /// 逐维判断是否全部 `<=`，对齐 `runAnimation` 的越界检测。
    pub fn allWithin(&self, lower: &AnimationVector, upper: &AnimationVector) -> bool {
        (0..self.dims).all(|index| {
            self.get(index) >= lower.get(index) && self.get(index) <= upper.get(index)
        })
    }
}

impl Default for AnimationVector {
    fn default() -> Self {
        Self::withDims(1)
    }
}

/// 对齐 `lerp(start, stop, fraction) = start * (1 - fraction) + stop * fraction`。
///
/// 注意与常见 `start + (stop - start) * f` 形式在浮点上略有差异，这里保持与 Kotlin 一致。
pub fn lerp(start: f32, stop: f32, fraction: f32) -> f32 {
    start * (1.0 - fraction) + stop * fraction
}

/// 值类型与 `AnimationVector` 的双向转换，对齐 `TwoWayConverter<T, V>`。
pub trait TwoWayConverter<T: Clone + 'static> {
    /// 对齐 `convertToVector`。
    fn convertToVector(&self, value: &T) -> AnimationVector;

    /// 对齐 `convertFromVector`。
    fn convertFromVector(&self, vector: &AnimationVector) -> T;

    /// 对齐 `createZeroVectorFrom`。
    fn createZeroVectorFrom(&self, value: &T) -> AnimationVector {
        self.convertToVector(value).newInstance()
    }

    /// 对齐 `defaultVisibilityThresholdFor(converter)`：无内置阈值时返回 `None`。
    fn defaultVisibilityThreshold(&self) -> Option<f32> {
        None
    }

    /// 按维度展开的默认可见性阈值向量。
    fn visibilityThresholdVector(&self, value: &T) -> Option<AnimationVector> {
        let threshold = self.defaultVisibilityThreshold()?;
        Some(AnimationVector::new(
            &vec![threshold; self.convertToVector(value).dimens()],
        ))
    }
}

/// 闭包型转换器，对齐 `TwoWayConverter(convertToVector, convertFromVector)`。
pub struct ConverterFn<T, F, G>
where
    T: Clone + 'static,
    F: Fn(&T) -> AnimationVector,
    G: Fn(&AnimationVector) -> T,
{
    toVector: F,
    fromVector: G,
    threshold: Option<f32>,
    marker: PhantomData<T>,
}

impl<T, F, G> ConverterFn<T, F, G>
where
    T: Clone + 'static,
    F: Fn(&T) -> AnimationVector,
    G: Fn(&AnimationVector) -> T,
{
    /// 对齐 `TwoWayConverter(...)` 工厂。
    pub fn new(convertToVector: F, convertFromVector: G) -> Self {
        Self {
            toVector: convertToVector,
            fromVector: convertFromVector,
            threshold: None,
            marker: PhantomData,
        }
    }

    /// 附带默认可见性阈值。
    pub fn withThreshold(mut self, threshold: f32) -> Self {
        self.threshold = Some(threshold);
        self
    }
}

impl<T, F, G> TwoWayConverter<T> for ConverterFn<T, F, G>
where
    T: Clone + 'static,
    F: Fn(&T) -> AnimationVector,
    G: Fn(&AnimationVector) -> T,
{
    fn convertToVector(&self, value: &T) -> AnimationVector {
        (self.toVector)(value)
    }

    fn convertFromVector(&self, vector: &AnimationVector) -> T {
        (self.fromVector)(vector)
    }

    fn defaultVisibilityThreshold(&self) -> Option<f32> {
        self.threshold
    }
}

/// 对齐 `fun <T, V : AnimationVector> TwoWayConverter(to, from)`。
pub fn twoWayConverter<T, F, G>(convertToVector: F, convertFromVector: G) -> ConverterFn<T, F, G>
where
    T: Clone + 'static,
    F: Fn(&T) -> AnimationVector,
    G: Fn(&AnimationVector) -> T,
{
    ConverterFn::new(convertToVector, convertFromVector)
}

/// `Float.VectorConverter`：1 维。
#[derive(Clone, Copy, Debug, Default)]
pub struct FloatVectorConverter;

impl TwoWayConverter<f32> for FloatVectorConverter {
    fn convertToVector(&self, value: &f32) -> AnimationVector {
        AnimationVector1D(*value)
    }

    fn convertFromVector(&self, vector: &AnimationVector) -> f32 {
        vector.value()
    }

    fn defaultVisibilityThreshold(&self) -> Option<f32> {
        Some(FLOAT_VISIBILITY_THRESHOLD)
    }
}

/// `Int.VectorConverter`：1 维，阈值 1。
#[derive(Clone, Copy, Debug, Default)]
pub struct IntVectorConverter;

impl TwoWayConverter<i32> for IntVectorConverter {
    fn convertToVector(&self, value: &i32) -> AnimationVector {
        AnimationVector1D(*value as f32)
    }

    fn convertFromVector(&self, vector: &AnimationVector) -> i32 {
        vector.value().round() as i32
    }

    fn defaultVisibilityThreshold(&self) -> Option<f32> {
        Some(INT_VISIBILITY_THRESHOLD)
    }
}

/// `Color.VectorConverter`：4 维（r/g/b/a），阈值 1e-6。
#[derive(Clone, Copy, Debug, Default)]
pub struct ColorVectorConverter;

impl TwoWayConverter<Color> for ColorVectorConverter {
    fn convertToVector(&self, value: &Color) -> AnimationVector {
        AnimationVector4D(value[0], value[1], value[2], value[3])
    }

    fn convertFromVector(&self, vector: &AnimationVector) -> Color {
        [vector.get(0), vector.get(1), vector.get(2), vector.get(3)]
    }

    fn defaultVisibilityThreshold(&self) -> Option<f32> {
        Some(COLOR_VISIBILITY_THRESHOLD)
    }
}

/// `Offset.VectorConverter`：2 维，阈值 1px。
#[derive(Clone, Copy, Debug, Default)]
pub struct OffsetVectorConverter;

impl TwoWayConverter<Offset> for OffsetVectorConverter {
    fn convertToVector(&self, value: &Offset) -> AnimationVector {
        AnimationVector2D(value.x, value.y)
    }

    fn convertFromVector(&self, vector: &AnimationVector) -> Offset {
        Offset::new(vector.v1(), vector.v2())
    }

    fn defaultVisibilityThreshold(&self) -> Option<f32> {
        Some(PX_VISIBILITY_THRESHOLD)
    }
}

/// `Size.VectorConverter`：2 维，阈值 1px，且不小于 0。
#[derive(Clone, Copy, Debug, Default)]
pub struct SizeVectorConverter;

impl TwoWayConverter<Size> for SizeVectorConverter {
    fn convertToVector(&self, value: &Size) -> AnimationVector {
        AnimationVector2D(value.width, value.height)
    }

    fn convertFromVector(&self, vector: &AnimationVector) -> Size {
        Size::new(vector.v1().max(0.0), vector.v2().max(0.0))
    }

    fn defaultVisibilityThreshold(&self) -> Option<f32> {
        Some(PX_VISIBILITY_THRESHOLD)
    }
}

/// `Rect.VectorConverter`：4 维 `[left, top, right, bottom]`。
#[derive(Clone, Copy, Debug, Default)]
pub struct RectVectorConverter;

impl TwoWayConverter<Rect> for RectVectorConverter {
    fn convertToVector(&self, value: &Rect) -> AnimationVector {
        AnimationVector4D(value.left, value.top, value.right, value.bottom)
    }

    fn convertFromVector(&self, vector: &AnimationVector) -> Rect {
        Rect::new(vector.v1(), vector.v2(), vector.v3(), vector.v4())
    }

    fn defaultVisibilityThreshold(&self) -> Option<f32> {
        Some(PX_VISIBILITY_THRESHOLD)
    }
}

/// `IntOffset.VectorConverter`：2 维，阈值 1。
#[derive(Clone, Copy, Debug, Default)]
pub struct IntOffsetVectorConverter;

impl TwoWayConverter<IntOffset> for IntOffsetVectorConverter {
    fn convertToVector(&self, value: &IntOffset) -> AnimationVector {
        AnimationVector2D(value.x as f32, value.y as f32)
    }

    fn convertFromVector(&self, vector: &AnimationVector) -> IntOffset {
        IntOffset::new(vector.v1().round() as i32, vector.v2().round() as i32)
    }

    fn defaultVisibilityThreshold(&self) -> Option<f32> {
        Some(INT_VISIBILITY_THRESHOLD)
    }
}

/// `IntSize.VectorConverter`：2 维，阈值 1，且不小于 0。
#[derive(Clone, Copy, Debug, Default)]
pub struct IntSizeVectorConverter;

impl TwoWayConverter<IntSize> for IntSizeVectorConverter {
    fn convertToVector(&self, value: &IntSize) -> AnimationVector {
        AnimationVector2D(value.width as f32, value.height as f32)
    }

    fn convertFromVector(&self, vector: &AnimationVector) -> IntSize {
        IntSize::new(
            vector.v1().round().max(0.0) as i32,
            vector.v2().round().max(0.0) as i32,
        )
    }

    fn defaultVisibilityThreshold(&self) -> Option<f32> {
        Some(INT_VISIBILITY_THRESHOLD)
    }
}

/// `Dp.VectorConverter`：1 维，阈值 0.4dp。
#[derive(Clone, Copy, Debug, Default)]
pub struct DpVectorConverter;

impl TwoWayConverter<Dp> for DpVectorConverter {
    fn convertToVector(&self, value: &Dp) -> AnimationVector {
        AnimationVector1D(value.value)
    }

    fn convertFromVector(&self, vector: &AnimationVector) -> Dp {
        Dp::new(vector.value())
    }

    fn defaultVisibilityThreshold(&self) -> Option<f32> {
        Some(DP_VISIBILITY_THRESHOLD)
    }
}

/// `DpOffset.VectorConverter`：2 维，阈值 0.4dp。
#[derive(Clone, Copy, Debug, Default)]
pub struct DpOffsetVectorConverter;

impl TwoWayConverter<DpOffset> for DpOffsetVectorConverter {
    fn convertToVector(&self, value: &DpOffset) -> AnimationVector {
        AnimationVector2D(value.x.value, value.y.value)
    }

    fn convertFromVector(&self, vector: &AnimationVector) -> DpOffset {
        DpOffset::new(Dp::new(vector.v1()), Dp::new(vector.v2()))
    }

    fn defaultVisibilityThreshold(&self) -> Option<f32> {
        Some(DP_VISIBILITY_THRESHOLD)
    }
}

/// 对齐 `PxVisibilityThreshold`。
pub const PX_VISIBILITY_THRESHOLD: f32 = 1.0;

/// 对齐 `DpVisibilityThreshold`。
pub const DP_VISIBILITY_THRESHOLD: f32 = 0.4;

/// 对齐 `Int.VisibilityThreshold`。
pub const INT_VISIBILITY_THRESHOLD: f32 = 1.0;

/// 对齐 `Float.VisibilityThreshold`（即 `Spring.DefaultDisplacementThreshold`）。
pub const FLOAT_VISIBILITY_THRESHOLD: f32 = 0.01;

/// 对齐 `Color` 动画的浮点阈值。
pub const COLOR_VISIBILITY_THRESHOLD: f32 = 1e-6;
