//! 动画层需要的最小几何/单位类型，对齐 `androidx.compose.ui.geometry` 与
//! `androidx.compose.ui.unit` 中被 animation 直接引用的部分。
//!
//! `Offset` / `Size` 直接复用 `rustmp-foundation`，避免工作区里出现重复的几何类型。

pub use rustmp_foundation::{Offset, Size};

/// 整数二维坐标，对齐 `androidx.compose.ui.unit.IntOffset`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IntOffset {
    pub x: i32,
    pub y: i32,
}

impl IntOffset {
    pub fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

impl From<IntOffset> for Offset {
    fn from(value: IntOffset) -> Self {
        Offset::new(value.x as f32, value.y as f32)
    }
}

impl From<Offset> for IntOffset {
    fn from(value: Offset) -> Self {
        IntOffset::new(value.x.round() as i32, value.y.round() as i32)
    }
}

/// 整数二维尺寸，对齐 `androidx.compose.ui.unit.IntSize`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IntSize {
    pub width: i32,
    pub height: i32,
}

impl IntSize {
    pub fn new(width: i32, height: i32) -> Self {
        Self { width, height }
    }
}

/// 浮点矩形，对齐 `androidx.compose.ui.geometry.Rect`。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn width(self) -> f32 {
        self.right - self.left
    }

    pub fn height(self) -> f32 {
        self.bottom - self.top
    }

    pub fn size(self) -> Size {
        Size::new(self.width(), self.height())
    }

    pub fn offset(self, offset: Offset) -> Self {
        Self::new(
            self.left + offset.x,
            self.top + offset.y,
            self.right + offset.x,
            self.bottom + offset.y,
        )
    }
}

/// 密度无关像素，对齐 `androidx.compose.ui.unit.Dp`。
///
/// 本工程没有 density 抽象，`Dp` 仅作为「带阈值的浮点动画类型」使用，
/// 换算到像素由调用方持有 density 完成（见 `toPx`）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dp {
    pub value: f32,
}

/// 对齐 `Dp` 的顶层构造（`5.dp`）。
pub fn dp(value: f32) -> Dp {
    Dp { value }
}

impl Dp {
    pub fn new(value: f32) -> Self {
        Dp { value }
    }

    /// `Dp.toPx(density)`：本层不持有 density，由调用方显式传入。
    pub fn toPx(self, density: f32) -> f32 {
        self.value * density
    }
}

/// 对齐 `androidx.compose.ui.unit.Density`。
///
/// 本工程的动画层只在 fling/decay 换算里用到像素密度，故只保留 `density`；
/// `fontScale` 一并保留以便与 `androidx` 的构造签名对齐。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Density {
    pub density: f32,
    pub fontScale: f32,
}

impl Density {
    pub fn new(density: f32, fontScale: f32) -> Self {
        Self { density, fontScale }
    }

    /// 逻辑像素（1dp == 1px）。
    pub fn identity() -> Self {
        Self { density: 1.0, fontScale: 1.0 }
    }

    /// `Dp.toPx()`。
    pub fn toPx(&self, value: f32) -> f32 {
        value * self.density
    }

    /// `Dp.fromPx()`。
    pub fn fromPx(&self, value: f32) -> f32 {
        value / self.density
    }
}

/// 对齐 `androidx.compose.ui.unit.DpOffset`。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DpOffset {
    pub x: Dp,
    pub y: Dp,
}

impl DpOffset {
    pub fn new(x: Dp, y: Dp) -> Self {
        Self { x, y }
    }
}

/// 对齐 `androidx.compose.ui.graphics.TransformOrigin`：以尺寸分数表示的缩放基准点。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransformOrigin {
    pub pivotFractionX: f32,
    pub pivotFractionY: f32,
}

impl TransformOrigin {
    /// `TransformOrigin(pivotFractionX, pivotFractionY)`。
    pub const fn new(pivotFractionX: f32, pivotFractionY: f32) -> Self {
        Self {
            pivotFractionX,
            pivotFractionY,
        }
    }

    /// `TransformOrigin.Center`。
    pub const CENTER: TransformOrigin = TransformOrigin::new(0.5, 0.5);
}

impl Default for TransformOrigin {
    fn default() -> Self {
        TransformOrigin::CENTER
    }
}

/// 对齐 `androidx.compose.ui.unit.LayoutDirection`。本层只用于 `Alignment` 的水平解析。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayoutDirection {
    /// 从左到右。
    #[default]
    Ltr,
    /// 从右到左。
    Rtl,
}

/// 对齐 `androidx.compose.ui.unit.Alignment.Horizontal`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlignmentHorizontal {
    /// 起始边（LTR 为左）。
    #[default]
    Start,
    /// 水平居中。
    CenterHorizontally,
    /// 结束边（LTR 为右）。
    End,
}

impl AlignmentHorizontal {
    /// 对齐 `Alignment.Horizontal.toAlignment()`：与垂直方向组合为九宫格对齐。
    pub fn toAlignment(self) -> Alignment {
        match self {
            AlignmentHorizontal::Start => Alignment::CenterStart,
            AlignmentHorizontal::End => Alignment::CenterEnd,
            AlignmentHorizontal::CenterHorizontally => Alignment::Center,
        }
    }

    /// 水平偏移比例（0 为贴起始边，1 为贴结束边）。
    fn fraction(self, direction: LayoutDirection) -> f32 {
        match self {
            AlignmentHorizontal::Start => match direction {
                LayoutDirection::Ltr => 0.0,
                LayoutDirection::Rtl => 1.0,
            },
            AlignmentHorizontal::End => match direction {
                LayoutDirection::Ltr => 1.0,
                LayoutDirection::Rtl => 0.0,
            },
            AlignmentHorizontal::CenterHorizontally => 0.5,
        }
    }
}

/// 对齐 `androidx.compose.ui.unit.Alignment.Vertical`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlignmentVertical {
    /// 顶部。
    #[default]
    Top,
    /// 垂直居中。
    CenterVertically,
    /// 底部。
    Bottom,
}

impl AlignmentVertical {
    /// 对齐 `Alignment.Vertical.toAlignment()`。
    pub fn toAlignment(self) -> Alignment {
        match self {
            AlignmentVertical::Top => Alignment::TopCenter,
            AlignmentVertical::Bottom => Alignment::BottomCenter,
            AlignmentVertical::CenterVertically => Alignment::Center,
        }
    }

    /// 垂直偏移比例。
    fn fraction(self) -> f32 {
        match self {
            AlignmentVertical::Top => 0.0,
            AlignmentVertical::Bottom => 1.0,
            AlignmentVertical::CenterVertically => 0.5,
        }
    }
}

/// 对齐 `androidx.compose.ui.unit.Alignment` 的九宫格子集。
///
/// Kotlin 的 `Alignment` 是接口，这里用枚举覆盖 animation 层实际用到的常量，
/// 以便 `EnterExitTransition` 的 expand/shrink 能算出偏移。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alignment {
    /// 左上（`TopStart`）。
    #[default]
    TopStart,
    /// 上中。
    TopCenter,
    /// 右上（`TopEnd`）。
    TopEnd,
    /// 左中。
    CenterStart,
    /// 居中。
    Center,
    /// 右中。
    CenterEnd,
    /// 左下。
    BottomStart,
    /// 下中。
    BottomCenter,
    /// 右下。
    BottomEnd,
}

impl Alignment {
    /// 水平分量。
    pub fn horizontal(self) -> AlignmentHorizontal {
        match self {
            Alignment::TopStart | Alignment::CenterStart | Alignment::BottomStart => {
                AlignmentHorizontal::Start
            }
            Alignment::TopEnd | Alignment::CenterEnd | Alignment::BottomEnd => {
                AlignmentHorizontal::End
            }
            _ => AlignmentHorizontal::CenterHorizontally,
        }
    }

    /// 垂直分量。
    pub fn vertical(self) -> AlignmentVertical {
        match self {
            Alignment::TopStart | Alignment::TopCenter | Alignment::TopEnd => AlignmentVertical::Top,
            Alignment::BottomStart | Alignment::BottomCenter | Alignment::BottomEnd => {
                AlignmentVertical::Bottom
            }
            _ => AlignmentVertical::CenterVertically,
        }
    }

    /// 对齐 `Alignment.align(size, offset, layoutDirection)`：返回子元素在容器内的偏移。
    pub fn align(
        self,
        space: IntSize,
        element: IntSize,
        direction: LayoutDirection,
    ) -> IntOffset {
        let fx = self.horizontal().fraction(direction);
        let fy = self.vertical().fraction();
        let x = ((space.width - element.width) as f32 * fx).round() as i32;
        let y = ((space.height - element.height) as f32 * fy).round() as i32;
        IntOffset::new(x, y)
    }
}
