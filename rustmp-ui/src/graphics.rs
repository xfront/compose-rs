//! 对齐 `ui-graphics` 的 Color/Brush/Paint/DrawScope API 外壳。
//!
//! 真正的 Canvas/Path/GraphicsLayer 依赖平台后端；这里把绘制请求降级到
//! `DrawCmd::{Rect, RRect, Text}`，保留 Compose 风格的调用面。

use rustmp_foundation::{CornerRadius, LayoutDirection, Offset, Size};
use rustmp_runtime::prelude::*;

use crate::unit::Density;

pub use rustmp_runtime::runtime::Color;

/// 对齐 `Brush`：当前只实现 Solid 与渐变的颜色采样，不生成平台 gradient shader。
#[derive(Clone, Debug, PartialEq)]
pub enum Brush {
    Solid(Color),
    LinearGradient {
        colors: Vec<Color>,
        stops: Vec<f32>,
        start: Offset,
        end: Offset,
    },
    RadialGradient {
        colors: Vec<Color>,
        stops: Vec<f32>,
        center: Offset,
        radius: f32,
    },
}

impl Brush {
    pub fn solid(color: Color) -> Self {
        Self::Solid(color)
    }

    /// 按线性参数采样渐变色；Solid 直接返回自身颜色。
    pub fn colorAt(&self, fraction: f32) -> Color {
        match self {
            Self::Solid(color) => *color,
            Self::LinearGradient { colors, stops, .. } | Self::RadialGradient { colors, stops, .. } => {
                let fraction = fraction.clamp(0.0, 1.0);
                if colors.is_empty() {
                    return [0.0, 0.0, 0.0, 0.0];
                }
                if colors.len() == 1 {
                    return colors[0];
                }
                let mut index = 0;
                while index + 1 < stops.len() && fraction > stops[index + 1] {
                    index += 1;
                }
                let start = stops.get(index).copied().unwrap_or(0.0);
                let end = stops.get(index + 1).copied().unwrap_or(1.0);
                let local = if end > start {
                    ((fraction - start) / (end - start)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let from = colors[index.min(colors.len() - 1)];
                let to = colors[(index + 1).min(colors.len() - 1)];
                [
                    from[0] + (to[0] - from[0]) * local,
                    from[1] + (to[1] - from[1]) * local,
                    from[2] + (to[2] - from[2]) * local,
                    from[3] + (to[3] - from[3]) * local,
                ]
            }
        }
    }
}

/// 对齐 `PaintingStyle`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintingStyle {
    Fill,
    Stroke,
}

/// 对齐 `StrokeCap`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrokeCap {
    Butt,
    Round,
    Square,
}

/// 对齐 `StrokeJoin`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrokeJoin {
    Miter,
    Round,
    Bevel,
}

/// 对齐 `Paint`：颜色/渐变与描边参数。
#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    pub color: Color,
    pub brush: Option<Brush>,
    pub style: PaintingStyle,
    pub strokeWidth: f32,
    pub strokeCap: StrokeCap,
    pub strokeJoin: StrokeJoin,
}

impl Paint {
    pub fn solid(color: Color) -> Self {
        Self {
            color,
            brush: None,
            style: PaintingStyle::Fill,
            strokeWidth: 1.0,
            strokeCap: StrokeCap::Butt,
            strokeJoin: StrokeJoin::Miter,
        }
    }

    pub fn brush(brush: Brush) -> Self {
        let mut paint = Self::solid(brush.colorAt(0.0));
        paint.brush = Some(brush);
        paint
    }

    pub fn color(&self) -> Color {
        match &self.brush {
            Some(brush) => brush.colorAt(0.5),
            None => self.color,
        }
    }

    pub fn stroke(mut self, width: f32) -> Self {
        self.style = PaintingStyle::Stroke;
        self.strokeWidth = width.max(0.0);
        self
    }
}

/// 对齐 `DrawContext`：绘制区域、密度与布局方向。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawContext {
    pub size: Size,
    pub density: Density,
    pub layoutDirection: LayoutDirection,
}

/// 对齐 `DrawScope`：把绘制调用降级成本次组合的 DrawCmd。
pub struct DrawScope<'a> {
    pub context: DrawContext,
    composer: &'a Composer,
    translation: Offset,
}

impl<'a> DrawScope<'a> {
    pub fn new(composer: &'a Composer, size: Size) -> Self {
        Self {
            context: DrawContext {
                size,
                density: Density::default(),
                layoutDirection: LayoutDirection::Ltr,
            },
            composer,
            translation: Offset::zero(),
        }
    }

    pub fn withContext(composer: &'a Composer, context: DrawContext) -> Self {
        Self {
            context,
            composer,
            translation: Offset::zero(),
        }
    }

    pub fn center(&self) -> Offset {
        Offset::new(
            self.translation.x + self.context.size.width / 2.0,
            self.translation.y + self.context.size.height / 2.0,
        )
    }

    pub fn translate(&self, offset: Offset) -> Self {
        Self {
            context: self.context,
            composer: self.composer,
            translation: self.translation.plus(offset),
        }
    }

    fn rectAt(&self, x: f32, y: f32, _width: f32, _height: f32) -> (f32, f32) {
        (x + self.translation.x, y + self.translation.y)
    }

    /// 对齐 `drawRect`。
    pub fn drawRect(&self, x: f32, y: f32, width: f32, height: f32, color: Color) {
        let (x, y) = self.rectAt(x, y, width, height);
        self.composer.draw(DrawCmd::Rect { x, y, width, height, color });
    }

    /// 对齐 `drawRoundRect`。
    pub fn drawRoundRect(
        &self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: CornerRadius,
        color: Color,
    ) {
        let (x, y) = self.rectAt(x, y, width, height);
        let radius = radius.x.max(radius.y).min(width / 2.0).min(height / 2.0);
        if radius <= 0.0 {
            self.composer.draw(DrawCmd::Rect { x, y, width, height, color });
        } else {
            self.composer.draw(DrawCmd::RRect { x, y, width, height, radius, color });
        }
    }

    /// 对齐 `drawCircle`：RRect 半径取 min(width,height)/2。
    pub fn drawCircle(&self, center: Offset, radius: f32, color: Color) {
        let size = radius * 2.0;
        self.drawRoundRect(
            center.x - radius,
            center.y - radius,
            size,
            size,
            CornerRadius::new(radius, radius),
            color,
        );
    }

    /// 对齐 `drawOval`：当前用圆角矩形近似。
    pub fn drawOval(&self, x: f32, y: f32, width: f32, height: f32, color: Color) {
        let radius = width.min(height) / 2.0;
        self.drawRoundRect(
            x,
            y,
            width,
            height,
            CornerRadius::new(radius, radius),
            color,
        );
    }

    /// 对齐 `drawLine`：水平/垂直线精确，斜线用包围盒近似（无旋转原语）。
    pub fn drawLine(&self, start: Offset, end: Offset, color: Color, strokeWidth: f32) {
        let start = start.plus(self.translation);
        let end = end.plus(self.translation);
        let strokeWidth = strokeWidth.max(1.0);
        if (start.y - end.y).abs() < 0.001 {
            self.composer.draw(DrawCmd::Rect {
                x: start.x.min(end.x),
                y: start.y - strokeWidth / 2.0,
                width: (start.x - end.x).abs().max(strokeWidth),
                height: strokeWidth,
                color,
            });
        } else if (start.x - end.x).abs() < 0.001 {
            self.composer.draw(DrawCmd::Rect {
                x: start.x - strokeWidth / 2.0,
                y: start.y.min(end.y),
                width: strokeWidth,
                height: (start.y - end.y).abs().max(strokeWidth),
                color,
            });
        } else {
            let minX = start.x.min(end.x);
            let minY = start.y.min(end.y);
            self.composer.draw(DrawCmd::Rect {
                x: minX,
                y: minY,
                width: (start.x - end.x).abs().max(strokeWidth),
                height: (start.y - end.y).abs().max(strokeWidth),
                color: [color[0], color[1], color[2], color[3] * 0.5],
            });
        }
    }

    /// 对齐 `drawText` 的简化版本。
    pub fn drawText(&self, text: String, position: Offset, size: f32, color: Color) {
        let position = position.plus(self.translation);
        self.composer.draw(DrawCmd::Text { x: position.x, y: position.y, text, size, color });
    }

    /// 用 Paint 绘制矩形；Fill 与纯色 Stroke 可直接降级，渐变取中值近似。
    pub fn drawPaint(&self, x: f32, y: f32, width: f32, height: f32, paint: &Paint) {
        let color = paint.color();
        if paint.style == PaintingStyle::Fill {
            self.drawRect(x, y, width, height, color);
        } else {
            let stroke = paint.strokeWidth;
            self.drawRect(x, y, width, stroke, color);
            self.drawRect(x, y + height - stroke, width, stroke, color);
            self.drawRect(x, y, stroke, height, color);
            self.drawRect(x + width - stroke, y, stroke, height, color);
        }
    }

    /// 在局部坐标登记点击命中区；与 `drawRect` 等同坐标系，自动叠加父级布局偏移。
    /// 对齐 KMP 中同一 `Modifier` 上 `drawBehind` + `clickable` 共用一个矩形。
    pub fn registerHit(&self, x: f32, y: f32, width: f32, height: f32, action: impl Fn() + 'static) {
        let (tx, ty) = (self.translation.x, self.translation.y);
        self.composer.registerHit(x + tx, y + ty, width, height, action);
    }

    /// 在局部坐标登记悬停观察区，命中由框架 `dispatchHover` 派发。
    pub fn registerHover(
        &self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        action: impl Fn(&rustmp_runtime::runtime::PointerInputEvent) -> bool + 'static,
    ) {
        let (tx, ty) = (self.translation.x, self.translation.y);
        self.composer.registerHover(x + tx, y + ty, width, height, action);
    }
}

/// 对齐 `androidx.compose.foundation.Canvas`：在 `modifier` 确定的局部坐标区域内自由绘制。
/// 容器尺寸由 `Modifier.size` 声明，位置由父级 `Column`/`Row`/`LayoutBox` 施加的布局偏移决定；
/// `onDraw` 的绘制闭包只使用局部坐标，通过 `DrawScope` 降级为 `DrawCmd`，绘制期同样叠加
/// 父级布局偏移。命中与悬停交给 `Modifier.click` / `Modifier.hoverable` 在局部坐标自登记。
#[allow(non_snake_case)]
#[composable]
pub fn Canvas(modifier: crate::modifier_events::Modifier, onDraw: impl FnOnce(&DrawScope)) {
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);
    // 仅在组合期落地布局修饰链（背景/边框/命中），绘制由 onDraw 的局部坐标完成。
    modifier.applyTo(&composer, 0.0, 0.0, width, height);
    let scope = DrawScope::new(&composer, Size::new(width, height));
    onDraw(&scope);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn brush_samples_solid_and_gradient() {
        let solid = Brush::solid([1.0, 0.0, 0.0, 1.0]);
        assert_eq!(solid.colorAt(0.5), [1.0, 0.0, 0.0, 1.0]);
        let gradient = Brush::LinearGradient {
            colors: vec![[0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0, 1.0]],
            stops: vec![0.0, 1.0],
            start: Offset::zero(),
            end: Offset::new(10.0, 0.0),
        };
        assert_eq!(gradient.colorAt(0.5), [0.5, 0.5, 0.5, 1.0]);
    }

    #[test]
    fn draw_scope_lowers_shapes_to_draw_commands() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        context.recompose(window, |composer| {
            let scope = DrawScope::new(composer, Size::new(100.0, 60.0));
            scope.drawRect(0.0, 0.0, 100.0, 60.0, [1.0; 4]);
            scope.drawCircle(Offset::new(50.0, 30.0), 10.0, [0.0, 0.0, 1.0, 1.0]);
            scope.drawLine(Offset::new(0.0, 0.0), Offset::new(20.0, 0.0), [0.0; 4], 2.0);
            scope.drawText("hi".to_string(), Offset::new(1.0, 2.0), 12.0, [1.0; 4]);
        });
        let commands = context.drawCommands(window);
        assert_eq!(commands.len(), 4);
        assert!(matches!(commands[1], DrawCmd::RRect { radius, .. } if radius == 10.0));
        assert!(matches!(commands[3], DrawCmd::Text { .. }));
    }

    #[test]
    fn canvas_in_column_draws_and_hits_in_local_coordinates() {
        use crate::composable_layout::{Column, HorizontalAlignment, VerticalArrangement};
        use crate::Modifier;
        use rustmp_runtime::runtime::interaction as hit;
        let context = ComposeContext::new();
        let window = context.createWindow();
        context.recompose(window, |_| {
            Column(Modifier::new().size(200.0, 120.0), VerticalArrangement::Top, HorizontalAlignment::Start, |scope| {
                scope.Item(Modifier::new().height(40.0), || {});
                scope.Item(Modifier::new().size(100.0, 40.0), || {
                    Canvas(Modifier::new().size(100.0, 40.0), |d| {
                        d.drawRect(0.0, 0.0, 100.0, 40.0, [1.0; 4]);
                        d.registerHit(0.0, 0.0, 100.0, 40.0, || {});
                    });
                });
            });
        });
        let commands = context.drawCommands(window);
        assert_eq!(commands.len(), 1);
        assert!(matches!(commands[0], DrawCmd::Rect { x: 0.0, y: 40.0, width: 100.0, height: 40.0, .. }));
        assert!(!hit::containsHit(window, 10.0, 10.0));
        assert!(hit::containsHit(window, 10.0, 50.0));
    }
}
