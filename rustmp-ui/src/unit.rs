//! 对齐 `androidx.compose.ui.unit`：Dp / TextUnit / IntOffset / IntSize / IntRect / Density。
//!
//! `Constraints`、`LayoutDirection` 与 `Velocity` 在工程中已由 foundation 实现，这里统一重导出。

use std::ops::{Add, Div, Mul, Neg, Rem, Sub};

use crate::geometry::Rect;
use rustmp_foundation::{Offset, Size};

pub use rustmp_foundation::{Constraints, LayoutDirection, Velocity};

fn fastRoundToInt(value: f32) -> i32 {
    (value + 0.5).floor() as i32
}

fn isFinite(value: f32) -> bool {
    (value.to_bits() & 0x7fff_ffff) < 0x7f80_0000
}

/// 对齐 `Dp`：与像素无关的密度单位。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dp(pub f32);

impl Dp {
    /// Compose 的 `Dp.Hairline`：值为 `0f`，布局不占空间，绘制时由画布解释为 1 像素。
    pub const HAIRLINE: Self = Self(0.0);
    pub const INFINITY: Self = Self(f32::INFINITY);
    pub const UNSPECIFIED: Self = Self(f32::NAN);

    pub const fn value(self) -> f32 {
        self.0
    }

    pub const fn isSpecified(self) -> bool {
        (self.0.to_bits() & 0x7fff_ffff) <= 0x7f80_0000
    }

    pub const fn isUnspecified(self) -> bool {
        (self.0.to_bits() & 0x7fff_ffff) > 0x7f80_0000
    }

    pub fn isFinite(self) -> bool {
        isFinite(self.0)
    }

    pub fn takeOrElse(self, block: impl FnOnce() -> Self) -> Self {
        if self.isSpecified() {
            self
        } else {
            block()
        }
    }

    /// 对齐 `Density.Dp.toPx()`：直接乘 density，Hairline 不会被特殊放大为 1px。
    pub fn toPx(self, density: f32) -> f32 {
        self.0 * density
    }

    /// 对齐 `Density.Dp.roundToPx()`：无限值映射到 `Constraints.Infinity`。
    pub fn roundToPx(self, density: f32) -> i32 {
        let px = self.toPx(density);
        if px.is_infinite() {
            Constraints::INFINITY
        } else {
            fastRoundToInt(px)
        }
    }

    pub fn toPxWithDensity(self, density: Density) -> f32 {
        density.dpToPx(self)
    }

    pub fn roundToPxWithDensity(self, density: Density) -> i32 {
        density.dpRoundToPx(self)
    }
}

impl Add for Dp {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(self.0 + rhs.0)
    }
}

impl Sub for Dp {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0 - rhs.0)
    }
}

impl Mul<f32> for Dp {
    type Output = Self;
    fn mul(self, rhs: f32) -> Self {
        Self(self.0 * rhs)
    }
}

impl Div<f32> for Dp {
    type Output = Self;
    fn div(self, rhs: f32) -> Self {
        Self(self.0 / rhs)
    }
}

/// 对齐 `TextUnitType` 的 SP / EM / Unspecified 三态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextUnitType {
    Unspecified,
    Sp,
    Em,
}

/// 对齐 `TextUnit`：sp/em 与未指定类型分开保存，不再用 `is_sp: bool` 折叠语义。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextUnit {
    pub value: f32,
    pub unitType: TextUnitType,
}

impl TextUnit {
    pub const fn new(value: f32, unitType: TextUnitType) -> Self {
        Self { value, unitType }
    }

    pub const fn sp(value: f32) -> Self {
        Self::new(value, TextUnitType::Sp)
    }

    pub const fn em(value: f32) -> Self {
        Self::new(value, TextUnitType::Em)
    }

    pub const fn unspecified() -> Self {
        Self::new(f32::NAN, TextUnitType::Unspecified)
    }

    pub const fn unitType(self) -> TextUnitType {
        self.unitType
    }

    pub const fn isSp(self) -> bool {
        matches!(self.unitType, TextUnitType::Sp)
    }

    pub const fn isEm(self) -> bool {
        matches!(self.unitType, TextUnitType::Em)
    }

    pub const fn isUnspecified(self) -> bool {
        matches!(self.unitType, TextUnitType::Unspecified)
    }

    pub const fn isSpecified(self) -> bool {
        !self.isUnspecified()
    }

    pub fn takeOrElse(self, block: impl FnOnce() -> Self) -> Self {
        if self.isSpecified() {
            self
        } else {
            block()
        }
    }

    /// 对齐 `Density.TextUnit.toPx()`：非 SP 会 panic（Compose 抛 `IllegalStateException`）。
    pub fn toPx(self, density: f32, fontScale: f32) -> f32 {
        assert!(self.isSp(), "Only Sp can convert to Px");
        self.value * density * fontScale
    }

    pub fn roundToPx(self, density: f32, fontScale: f32) -> i32 {
        fastRoundToInt(self.toPx(density, fontScale))
    }

    pub fn toPxWithDensity(self, density: Density) -> f32 {
        density.textUnitToPx(self)
    }

    /// EM 需要父字号作为比例尺，Compose 在 TextStyle 合并阶段解析。
    pub fn emToPx(self, parentFontSizePx: f32) -> f32 {
        assert!(self.isEm(), "Only Em can be resolved against a parent font size");
        self.value * parentFontSizePx
    }
}

/// 对齐 `IntOffset`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IntOffset {
    pub x: i32,
    pub y: i32,
}

impl IntOffset {
    pub const ZERO: Self = Self { x: 0, y: 0 };
    pub const MAX: Self = Self { x: i32::MAX, y: i32::MAX };

    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    pub const fn zero() -> Self {
        Self::ZERO
    }

    pub const fn component1(self) -> i32 {
        self.x
    }

    pub const fn component2(self) -> i32 {
        self.y
    }

    pub const fn copy(self, x: i32, y: i32) -> Self {
        Self::new(x, y)
    }

    pub fn toOffset(self) -> Offset {
        Offset::new(self.x as f32, self.y as f32)
    }

    pub fn plus(self, other: Self) -> Self {
        self + other
    }

    pub fn minus(self, other: Self) -> Self {
        self - other
    }
}

impl Add for IntOffset {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub for IntOffset {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Neg for IntOffset {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

impl Mul<f32> for IntOffset {
    type Output = Self;
    fn mul(self, rhs: f32) -> Self {
        Self::new(fastRoundToInt(self.x as f32 * rhs), fastRoundToInt(self.y as f32 * rhs))
    }
}

impl Div<f32> for IntOffset {
    type Output = Self;
    fn div(self, rhs: f32) -> Self {
        Self::new(fastRoundToInt(self.x as f32 / rhs), fastRoundToInt(self.y as f32 / rhs))
    }
}

impl Rem<i32> for IntOffset {
    type Output = Self;
    fn rem(self, rhs: i32) -> Self {
        Self::new(self.x % rhs, self.y % rhs)
    }
}

/// 对齐 `IntSize`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IntSize {
    pub width: i32,
    pub height: i32,
}

impl IntSize {
    pub const ZERO: Self = Self { width: 0, height: 0 };

    pub const fn new(width: i32, height: i32) -> Self {
        Self { width, height }
    }

    pub const fn zero() -> Self {
        Self::ZERO
    }

    pub const fn component1(self) -> i32 {
        self.width
    }

    pub const fn component2(self) -> i32 {
        self.height
    }

    pub const fn isEmpty(self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    pub fn center(self) -> IntOffset {
        IntOffset::new(self.width / 2, self.height / 2)
    }

    pub fn toIntRect(self) -> IntRect {
        IntRect::fromOffsetSize(IntOffset::ZERO, self)
    }

    pub fn toSize(self) -> Size {
        Size::new(self.width as f32, self.height as f32)
    }

    pub fn plus(self, other: Self) -> Self {
        Self::new(self.width + other.width, self.height + other.height)
    }

    pub fn minus(self, other: Self) -> Self {
        Self::new(self.width - other.width, self.height - other.height)
    }
}

impl Mul<i32> for IntSize {
    type Output = Self;
    fn mul(self, rhs: i32) -> Self {
        Self::new(self.width * rhs, self.height * rhs)
    }
}

impl Div<i32> for IntSize {
    type Output = Self;
    fn div(self, rhs: i32) -> Self {
        Self::new(self.width / rhs, self.height / rhs)
    }
}

/// 对齐 `IntRect`：整数像素边界，右/下为开边界。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IntRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl IntRect {
    pub const ZERO: Self = Self { left: 0, top: 0, right: 0, bottom: 0 };

    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }

    pub fn fromOffsetSize(offset: IntOffset, size: IntSize) -> Self {
        Self::new(offset.x, offset.y, offset.x + size.width, offset.y + size.height)
    }

    /// Compose 不做非负裁剪，反向边界会得到负宽/高。
    pub const fn width(self) -> i32 {
        self.right - self.left
    }

    pub const fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub const fn size(self) -> IntSize {
        IntSize::new(self.width(), self.height())
    }

    pub const fn isEmpty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    pub const fn copy(self, left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self::new(left, top, right, bottom)
    }

    pub const fn contains(self, point: IntOffset) -> bool {
        point.x >= self.left
            && point.x < self.right
            && point.y >= self.top
            && point.y < self.bottom
    }

    pub const fn overlaps(self, other: Self) -> bool {
        self.right > other.left
            && other.right > self.left
            && self.bottom > other.top
            && other.bottom > self.top
    }

    /// 保留旧调用点的兼容别名；语义与 Compose `overlaps` 一致。
    pub const fn intersects(self, other: Self) -> bool {
        self.overlaps(other)
    }

    /// 对齐 `IntRect.intersect`：不相交时返回负宽/高的矩形，而不是 `None`。
    pub fn intersect(self, other: Self) -> Self {
        Self::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        )
    }

    /// 保留旧调用点的兼容别名。
    pub fn intersection(self, other: Self) -> Option<Self> {
        let rect = self.intersect(other);
        if rect.isEmpty() {
            None
        } else {
            Some(rect)
        }
    }

    pub fn translate(self, offset: IntOffset) -> Self {
        self.translateXY(offset.x, offset.y)
    }

    pub fn translateXY(self, translateX: i32, translateY: i32) -> Self {
        Self::new(
            self.left + translateX,
            self.top + translateY,
            self.right + translateX,
            self.bottom + translateY,
        )
    }

    pub fn inflate(self, delta: i32) -> Self {
        Self::new(self.left - delta, self.top - delta, self.right + delta, self.bottom + delta)
    }

    pub fn deflate(self, delta: i32) -> Self {
        self.inflate(-delta)
    }

    pub fn toRect(self) -> Rect {
        Rect::new(
            self.left as f32,
            self.top as f32,
            self.right as f32,
            self.bottom as f32,
        )
    }
}

/// 对齐 `Density`：像素密度与字体缩放。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Density {
    pub density: f32,
    pub fontScale: f32,
}

impl Density {
    pub const DEFAULT: Self = Self { density: 1.0, fontScale: 1.0 };

    pub const fn new(density: f32, fontScale: f32) -> Self {
        Self { density, fontScale }
    }

    pub fn dpToPx(self, dp: Dp) -> f32 {
        dp.toPx(self.density)
    }

    pub fn dpRoundToPx(self, dp: Dp) -> i32 {
        dp.roundToPx(self.density)
    }

    /// 对齐非 Android 平台 `FontScalingLinear`：`sp -> dp` 乘 fontScale。
    pub fn textUnitToDp(self, unit: TextUnit) -> Dp {
        assert!(unit.isSp(), "Only Sp can convert to Px");
        Dp(unit.value * self.fontScale)
    }

    pub fn dpToSp(self, dp: Dp) -> TextUnit {
        TextUnit::sp(dp.value() / self.fontScale)
    }

    pub fn textUnitToPx(self, unit: TextUnit) -> f32 {
        self.textUnitToDp(unit).toPx(self.density)
    }

    pub fn textUnitRoundToPx(self, unit: TextUnit) -> i32 {
        fastRoundToInt(self.textUnitToPx(unit))
    }

    pub fn spToPx(self, unit: TextUnit) -> f32 {
        self.textUnitToPx(unit)
    }

    pub fn intToDp(self, px: i32) -> Dp {
        Dp(px as f32 / self.density)
    }

    pub fn floatToDp(self, px: f32) -> Dp {
        Dp(px / self.density)
    }

    pub fn intToSp(self, px: i32) -> TextUnit {
        self.dpToSp(self.intToDp(px))
    }

    pub fn floatToSp(self, px: f32) -> TextUnit {
        self.dpToSp(self.floatToDp(px))
    }
}

impl Default for Density {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dp_matches_compose_special_values() {
        assert_eq!(Dp::HAIRLINE.value(), 0.0);
        assert!(Dp::UNSPECIFIED.toPx(2.0).is_nan());
        assert_eq!(Dp::INFINITY.roundToPx(2.0), Constraints::INFINITY);
        assert_eq!(Dp(0.5).roundToPx(1.0), 1);
        assert_eq!(Dp(-0.5).roundToPx(1.0), 0);
        assert_eq!(Dp(8.0).roundToPxWithDensity(Density::DEFAULT), 8);
        assert!(!Dp::INFINITY.isFinite());
    }

    #[test]
    fn text_unit_keeps_sp_em_and_unspecified_distinct() {
        let density = Density::new(2.0, 1.5);
        assert_eq!(TextUnit::sp(10.0).toPx(density.density, density.fontScale), 30.0);
        assert_eq!(density.textUnitToPx(TextUnit::sp(10.0)), 30.0);
        assert_eq!(TextUnit::em(1.5).emToPx(20.0), 30.0);
        assert!(TextUnit::unspecified().isUnspecified());
        assert_eq!(TextUnit::unspecified().takeOrElse(|| TextUnit::sp(12.0)).value, 12.0);
    }

    #[test]
    #[should_panic(expected = "Only Sp can convert to Px")]
    fn text_unit_em_cannot_convert_directly_to_px() {
        Density::DEFAULT.textUnitToPx(TextUnit::em(2.0));
    }

    #[test]
    fn int_offset_and_size_operators_match_compose() {
        let offset = IntOffset::new(3, -5);
        assert_eq!(-offset, IntOffset::new(-3, 5));
        assert_eq!(offset * 1.5, IntOffset::new(5, -7));
        assert_eq!(offset / 2.0, IntOffset::new(2, -2));
        assert_eq!(offset % 2, IntOffset::new(1, -1));
        assert_eq!(offset.toOffset(), Offset::new(3.0, -5.0));
        assert_eq!(IntSize::new(10, 20).center(), IntOffset::new(5, 10));
        assert_eq!(IntSize::new(10, 20) * 2, IntSize::new(20, 40));
    }

    #[test]
    fn int_rect_intersect_uses_compose_empty_semantics() {
        let a = IntRect::new(0, 0, 10, 10);
        let b = IntRect::new(5, 5, 15, 15);
        assert_eq!(a.intersect(b), IntRect::new(5, 5, 10, 10));
        assert_eq!(a.intersection(b), Some(IntRect::new(5, 5, 10, 10)));
        assert!(a.overlaps(b));
        let miss = a.intersect(IntRect::new(20, 20, 30, 30));
        assert!(miss.isEmpty());
        assert_eq!(miss.width(), -10);
        assert_eq!(a.intersection(IntRect::new(20, 20, 30, 30)), None);
        assert_eq!(a.inflate(2).deflate(2), a);
    }
}
