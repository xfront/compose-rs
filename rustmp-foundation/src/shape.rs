//! 对齐 `androidx.compose.foundation.shape`：CornerSize / CornerBasedShape / RoundedCornerShape。
//!
//! 仅保留可独立于 UI 节点树的几何计算：角尺寸解析、相邻角缩放、圆角矩形 outline 生成。

/// 布局方向，用于 start/end 到 left/right 的映射。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutDirection {
    Ltr,
    Rtl,
}

/// 二维尺寸（对应 Compose `Size`）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }

    pub fn minDimension(self) -> f32 {
        self.width.min(self.height)
    }
}

/// 圆角半径（x/y 可不同）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CornerRadius {
    pub x: f32,
    pub y: f32,
}

impl CornerRadius {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn isZero(self) -> bool {
        self.x == 0.0 && self.y == 0.0
    }

    /// 对齐 `CornerRadius.shrink`：各分量减去 value 后不低于 0。
    pub fn shrink(self, value: f32) -> Self {
        Self {
            x: (self.x - value).max(0.0),
            y: (self.y - value).max(0.0),
        }
    }
}

/// 圆角矩形（对应 Compose `RoundRect`）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoundRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub topLeft: CornerRadius,
    pub topRight: CornerRadius,
    pub bottomRight: CornerRadius,
    pub bottomLeft: CornerRadius,
}

impl RoundRect {
    pub fn new(left: f32, top: f32, right: f32, bottom: f32, radius: CornerRadius) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
            topLeft: radius,
            topRight: radius,
            bottomRight: radius,
            bottomLeft: radius,
        }
    }

    pub fn width(self) -> f32 {
        self.right - self.left
    }

    pub fn height(self) -> f32 {
        self.bottom - self.top
    }

    /// 四角相同且为圆弧（对齐 `RoundRect.isSimple` 的简化判定）。
    pub fn isSimple(self) -> bool {
        self.topLeft == self.topRight
            && self.topRight == self.bottomRight
            && self.bottomRight == self.bottomLeft
    }
}

/// 形状轮廓（对应 Compose `Outline`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outline {
    Rectangle,
    Rounded(RoundRect),
}

/// 角尺寸：像素、Dp（这里以 px 传入 density 已解析后的值）、百分比、零。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CornerSize {
    /// 固定像素，对齐 `PxCornerSize`。
    Px(f32),
    /// Dp 值 + density（px/dp），对齐 `DpCornerSize.toPx`。
    Dp(f32, f32),
    /// 百分比（0..=100），按 `size.minDimension` 取比例。
    Percent(f32),
    /// 恒为 0。
    Zero,
}

impl CornerSize {
    pub fn percent(value: f32) -> Self {
        assert!(
            (0.0..=100.0).contains(&value),
            "The percent should be in the range of [0, 100]"
        );
        Self::Percent(value)
    }

    pub fn toPx(self, shape_size: Size) -> f32 {
        match self {
            Self::Px(value) => value,
            Self::Dp(value, density) => value * density,
            Self::Percent(percent) => shape_size.minDimension() * (percent / 100.0),
            Self::Zero => 0.0,
        }
    }
}

/// 对齐 `Shape` trait 的 createOutline。
pub trait Shape {
    fn createOutline(&self, size: Size, layout_direction: LayoutDirection) -> Outline;
}

/// 矩形形状（Compose `RectangleShape`）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectangleShape;

impl Shape for RectangleShape {
    fn createOutline(&self, _size: Size, _layout_direction: LayoutDirection) -> Outline {
        Outline::Rectangle
    }
}

/// 对齐 `CornerBasedShape`：四角独立，创建 outline 前做相邻角缩放。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CornerBasedShape {
    pub topStart: CornerSize,
    pub topEnd: CornerSize,
    pub bottomEnd: CornerSize,
    pub bottomStart: CornerSize,
}

impl CornerBasedShape {
    pub fn new(
        top_start: CornerSize,
        top_end: CornerSize,
        bottom_end: CornerSize,
        bottom_start: CornerSize,
    ) -> Self {
        Self {
            topStart: top_start,
            topEnd: top_end,
            bottomEnd: bottom_end,
            bottomStart: bottom_start,
        }
    }

    /// 对齐 `CornerBasedShape.kt:43-77`：解析四角，缩放在同侧相邻的角，保证非负。
    pub fn resolveCorners(&self, size: Size) -> [f32; 4] {
        let min_dimension = size.minDimension();
        let mut top_start = self.topStart.toPx(size);
        let mut top_end = self.topEnd.toPx(size);
        let mut bottom_end = self.bottomEnd.toPx(size);
        let mut bottom_start = self.bottomStart.toPx(size);

        if top_start + bottom_start > min_dimension {
            let scale = min_dimension / (top_start + bottom_start);
            top_start *= scale;
            bottom_start *= scale;
        }
        if top_end + bottom_end > min_dimension {
            let scale = min_dimension / (top_end + bottom_end);
            top_end *= scale;
            bottom_end *= scale;
        }
        assert!(
            top_start >= 0.0 && top_end >= 0.0 && bottom_end >= 0.0 && bottom_start >= 0.0,
            "Corner size in Px can't be negative"
        );
        [top_start, top_end, bottom_end, bottom_start]
    }
}

/// 圆角矩形形状，对齐 `RoundedCornerShape`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundedCornerShape {
    pub corners: CornerBasedShape,
}

impl RoundedCornerShape {
    pub fn new(all: CornerSize) -> Self {
        Self {
            corners: CornerBasedShape::new(all, all, all, all),
        }
    }

    pub fn newIndividual(
        top_start: CornerSize,
        top_end: CornerSize,
        bottom_end: CornerSize,
        bottom_start: CornerSize,
    ) -> Self {
        Self {
            corners: CornerBasedShape::new(top_start, top_end, bottom_end, bottom_start),
        }
    }

    /// 百分比工厂（对齐 `RoundedCornerShape(percent)` / `CircleShape = 50%`）。
    pub fn percent(percent: f32) -> Self {
        Self::new(CornerSize::percent(percent))
    }
}

impl Shape for RoundedCornerShape {
    fn createOutline(&self, size: Size, layout_direction: LayoutDirection) -> Outline {
        let [top_start, top_end, bottom_end, bottom_start] = self.corners.resolveCorners(size);
        if top_start == 0.0 && top_end == 0.0 && bottom_end == 0.0 && bottom_start == 0.0 {
            return Outline::Rectangle;
        }
        let (left, right) = match layout_direction {
            LayoutDirection::Ltr => (top_start, top_end),
            LayoutDirection::Rtl => (top_end, top_start),
        };
        let (bottom_left, bottom_right) = match layout_direction {
            LayoutDirection::Ltr => (bottom_start, bottom_end),
            LayoutDirection::Rtl => (bottom_end, bottom_start),
        };
        Outline::Rounded(RoundRect {
            left: 0.0,
            top: 0.0,
            right: size.width,
            bottom: size.height,
            topLeft: CornerRadius::new(left, left),
            topRight: CornerRadius::new(right, right),
            bottomRight: CornerRadius::new(bottom_right, bottom_right),
            bottomLeft: CornerRadius::new(bottom_left, bottom_left),
        })
    }
}

/// `CircleShape`（对齐 `RoundedCornerShape(50)`）。
pub fn circleShape(size: Size) -> Outline {
    RoundedCornerShape::percent(50.0).createOutline(size, LayoutDirection::Ltr)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corner_size_resolves_px_dp_percent_zero() {
        let size = Size::new(100.0, 40.0);
        assert_eq!(CornerSize::Px(8.0).toPx(size), 8.0);
        assert_eq!(CornerSize::Dp(4.0, 2.0).toPx(size), 8.0);
        assert_eq!(CornerSize::percent(50.0).toPx(size), 20.0);
        assert_eq!(CornerSize::Zero.toPx(size), 0.0);
    }

    #[test]
    fn adjacent_corners_are_scaled_to_fit() {
        let shape = RoundedCornerShape::newIndividual(
            CornerSize::Px(30.0),
            CornerSize::Zero,
            CornerSize::Zero,
            CornerSize::Px(30.0),
        );
        let corners = shape.corners.resolveCorners(Size::new(100.0, 40.0));
        assert!((corners[0] + corners[3] - 40.0).abs() < 0.001);
        assert_eq!(corners[1], 0.0);
    }

    #[test]
    fn rounded_shape_produces_rect_or_rounded_outline() {
        let rect = RoundedCornerShape::new(CornerSize::Zero)
            .createOutline(Size::new(10.0, 10.0), LayoutDirection::Ltr);
        assert_eq!(rect, Outline::Rectangle);

        let rounded = RoundedCornerShape::new(CornerSize::Px(4.0))
            .createOutline(Size::new(20.0, 10.0), LayoutDirection::Ltr);
        match rounded {
            Outline::Rounded(rrect) => {
                assert_eq!(rrect.topLeft, CornerRadius::new(4.0, 4.0));
                assert!(rrect.isSimple());
            }
            other => panic!("expected rounded outline, got {other:?}"),
        }
    }

    #[test]
    fn rtl_swaps_start_and_end() {
        let shape = RoundedCornerShape::newIndividual(
            CornerSize::Px(8.0),
            CornerSize::Px(2.0),
            CornerSize::Px(2.0),
            CornerSize::Px(8.0),
        );
        let ltr = shape.createOutline(Size::new(50.0, 50.0), LayoutDirection::Ltr);
        let rtl = shape.createOutline(Size::new(50.0, 50.0), LayoutDirection::Rtl);
        match (ltr, rtl) {
            (Outline::Rounded(a), Outline::Rounded(b)) => {
                assert_eq!(a.topLeft.x, 8.0);
                assert_eq!(b.topLeft.x, 2.0);
            }
            other => panic!("expected rounded outlines, got {other:?}"),
        }
    }
}
