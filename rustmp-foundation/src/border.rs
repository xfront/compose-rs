//! 对齐 `androidx.compose.foundation.BorderStroke` / `BorderRenderer` 的边框几何。
//!
//! DrawCmd 没有 stroke 原语，因此本模块先计算与 Kotlin 一致的 stroke 几何，
//! 再把它转换为「外轮廓 + 内填充」的 RRect/Rect 组合（rustmp-ui 的 Outlined 按钮
//! 已在使用这种描边模拟方式）。

use rustmp_runtime::runtime::{Color, DrawCmd};

use super::shape::{Outline, RoundRect, Size};

/// 边框宽度，对齐 Kotlin 的 `Dp.Hairline` / `Dp.Unspecified` / 普通 Dp。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BorderWidth {
    Hairline,
    Unspecified,
    Dp(f32),
}

/// 对齐 `BorderStroke(width: Dp, brush: Brush)`；brush 简化为纯色。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BorderStroke {
    pub width: BorderWidth,
    pub color: Color,
}

impl BorderStroke {
    pub fn new(width: f32, color: Color) -> Self {
        Self {
            width: BorderWidth::Dp(width),
            color,
        }
    }

    pub fn hairline(color: Color) -> Self {
        Self {
            width: BorderWidth::Hairline,
            color,
        }
    }

    pub fn copy(self, width: BorderWidth, color: Color) -> Self {
        Self { width, color }
    }
}

/// 矩形边界（left/top/width/height），对齐 Compose `Rect` 的常用字段。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BorderRect {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl BorderRect {
    pub fn new(left: f32, top: f32, width: f32, height: f32) -> Self {
        Self {
            left,
            top,
            width,
            height,
        }
    }

    pub fn minDimension(self) -> f32 {
        self.width.min(self.height)
    }
}

/// 与 `BorderRenderer.kt:237-268` 一致的边框几何计算结果。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BorderGeometry {
    /// `widthPx`：Hairline=1，Unspecified=0，否则 ceil(width.toPx())。
    pub widthPx: f32,
    /// `strokeWidthPx`：不超过 bounds 最短边的一半。
    pub strokeWidthPx: f32,
    /// 内缩半个笔宽后的左上角。
    pub topLeft: (f32, f32),
    /// 边框绘制区域尺寸。
    pub borderSize: Size,
    /// 画不下空心时退化为填充。
    pub fillArea: bool,
}

/// 对齐 `BorderRenderer.kt:154-176, 237-268` 的几何计算。
pub fn calculateBorderGeometry(
    stroke: &BorderStroke,
    density: f32,
    bounds: BorderRect,
) -> Option<BorderGeometry> {
    let width_px = match stroke.width {
        BorderWidth::Hairline => 1.0,
        BorderWidth::Unspecified => 0.0,
        BorderWidth::Dp(value) => (value * density).ceil(),
    };
    if width_px <= 0.0 || bounds.minDimension() <= 0.0 {
        return None;
    }
    let stroke_width_px = width_px
        .max(0.0)
        .ceil()
        .min((bounds.minDimension() / 2.0).ceil())
        .max(0.0);
    let half_stroke = stroke_width_px / 2.0;
    Some(BorderGeometry {
        widthPx: width_px,
        strokeWidthPx: stroke_width_px,
        topLeft: (bounds.left + half_stroke, bounds.top + half_stroke),
        borderSize: Size::new(bounds.width - stroke_width_px, bounds.height - stroke_width_px),
        fillArea: stroke_width_px * 2.0 > bounds.minDimension(),
    })
}

/// 把计算好的边框几何转换为 DrawCmd。
///
/// - `fillArea == true`：整块填充（对齐 `drawRoundRect(brush, cornerRadius)` 退化路径）。
/// - `Outline::Rectangle`：上下左右四条 `Rect`。
/// - `Outline::Rounded`：外 RRect（边框色）+ 内 RRect（背景色，圆角 shrink 半个笔宽）。
pub fn borderDrawCommands(
    geometry: &BorderGeometry,
    outline: &Outline,
    border: Color,
    background: Color,
) -> Vec<DrawCmd> {
    if geometry.fillArea {
        return vec![fill_outline(geometry, outline, border)];
    }

    match outline {
        Outline::Rectangle => {
            let (left, top) = geometry.topLeft;
            let width = geometry.borderSize.width;
            let height = geometry.borderSize.height;
            let stroke = geometry.strokeWidthPx;
            vec![
                DrawCmd::Rect {
                    x: left,
                    y: top,
                    width,
                    height: stroke,
                    color: border,
                },
                DrawCmd::Rect {
                    x: left,
                    y: top + height - stroke,
                    width,
                    height: stroke,
                    color: border,
                },
                DrawCmd::Rect {
                    x: left,
                    y: top + stroke,
                    width: stroke,
                    height: (height - 2.0 * stroke).max(0.0),
                    color: border,
                },
                DrawCmd::Rect {
                    x: left + width - stroke,
                    y: top + stroke,
                    width: stroke,
                    height: (height - 2.0 * stroke).max(0.0),
                    color: border,
                },
            ]
        }
        Outline::Rounded(outer) => {
            let half_stroke = geometry.strokeWidthPx / 2.0;
            let inset = geometry.strokeWidthPx;
            let inner = RoundRect {
                left: outer.left + inset,
                top: outer.top + inset,
                right: outer.right - inset,
                bottom: outer.bottom - inset,
                topLeft: outer.topLeft.shrink(half_stroke),
                topRight: outer.topRight.shrink(half_stroke),
                bottomRight: outer.bottomRight.shrink(half_stroke),
                bottomLeft: outer.bottomLeft.shrink(half_stroke),
            };
            let radius = round_rect_radius(outer);
            let inner_radius = round_rect_radius(&inner);
            vec![
                DrawCmd::RRect {
                    x: outer.left,
                    y: outer.top,
                    width: outer.width(),
                    height: outer.height(),
                    radius,
                    color: border,
                },
                DrawCmd::RRect {
                    x: inner.left,
                    y: inner.top,
                    width: inner.width(),
                    height: inner.height(),
                    radius: inner_radius,
                    color: background,
                },
            ]
        }
    }
}

fn round_rect_radius(rect: &RoundRect) -> f32 {
    if rect.isSimple() {
        rect.topLeft.x
    } else {
        rect.topLeft.x.max(rect.topRight.x).max(rect.bottomRight.x).max(rect.bottomLeft.x)
    }
}

fn fill_outline(geometry: &BorderGeometry, outline: &Outline, border: Color) -> DrawCmd {
    let (left, top) = geometry.topLeft;
    match outline {
        Outline::Rectangle => DrawCmd::Rect {
            x: left,
            y: top,
            width: geometry.borderSize.width,
            height: geometry.borderSize.height,
            color: border,
        },
        Outline::Rounded(rect) => DrawCmd::RRect {
            x: left,
            y: top,
            width: geometry.borderSize.width,
            height: geometry.borderSize.height,
            radius: round_rect_radius(rect),
            color: border,
        },
    }
}

/// 便捷入口：从形状与 bounds 直接生成边框绘制命令。
pub fn borderCommandsFor(
    stroke: &BorderStroke,
    density: f32,
    bounds: BorderRect,
    outline: &Outline,
    background: Color,
) -> Vec<DrawCmd> {
    match calculateBorderGeometry(stroke, density, bounds) {
        Some(geometry) => borderDrawCommands(&geometry, outline, stroke.color, background),
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::{CornerSize, RoundedCornerShape, Shape};
    use crate::LayoutDirection;

    #[test]
    fn hairline_and_unspecified_widths() {
        let bounds = BorderRect::new(0.0, 0.0, 100.0, 50.0);
        let hairline = calculateBorderGeometry(&BorderStroke::hairline([0.0; 4]), 1.0, bounds);
        assert_eq!(hairline.unwrap().widthPx, 1.0);
        let unspecified = calculateBorderGeometry(
            &BorderStroke {
                width: BorderWidth::Unspecified,
                color: [0.0; 4],
            },
            1.0,
            bounds,
        );
        assert!(unspecified.is_none());
    }

    #[test]
    fn stroke_geometry_matches_kotlin_formulas() {
        let bounds = BorderRect::new(10.0, 20.0, 100.0, 40.0);
        let geometry =
            calculateBorderGeometry(&BorderStroke::new(4.0, [0.0; 4]), 1.0, bounds).unwrap();
        assert_eq!(geometry.widthPx, 4.0);
        assert_eq!(geometry.strokeWidthPx, 4.0);
        assert_eq!(geometry.topLeft, (12.0, 22.0));
        assert_eq!(geometry.borderSize, Size::new(96.0, 36.0));
        assert!(!geometry.fillArea);
    }

    #[test]
    fn oversized_stroke_fills_area() {
        let bounds = BorderRect::new(0.0, 0.0, 10.0, 9.0);
        let geometry =
            calculateBorderGeometry(&BorderStroke::new(20.0, [0.0; 4]), 1.0, bounds).unwrap();
        assert!(geometry.fillArea);
        assert_eq!(geometry.strokeWidthPx, 5.0);
    }

    #[test]
    fn rounded_border_emits_outer_and_shrunk_inner() {
        let bounds = BorderRect::new(0.0, 0.0, 80.0, 40.0);
        let outline = RoundedCornerShape::new(CornerSize::Px(10.0))
            .createOutline(Size::new(80.0, 40.0), LayoutDirection::Ltr);
        let geometry =
            calculateBorderGeometry(&BorderStroke::new(4.0, [0.0; 4]), 1.0, bounds).unwrap();
        let commands = borderDrawCommands(&geometry, &outline, [0.2, 0.3, 0.4, 1.0], [1.0; 4]);
        assert_eq!(commands.len(), 2);
        match (&commands[0], &commands[1]) {
            (
                DrawCmd::RRect { radius: outer, color: outer_color, .. },
                DrawCmd::RRect { radius: inner, color: inner_color, .. },
            ) => {
                assert_eq!(*outer, 10.0);
                assert_eq!(*inner, 8.0);
                assert_eq!(*outer_color, [0.2, 0.3, 0.4, 1.0]);
                assert_eq!(*inner_color, [1.0; 4]);
            }
            other => panic!("expected two RRect, got {other:?}"),
        }
    }
}
