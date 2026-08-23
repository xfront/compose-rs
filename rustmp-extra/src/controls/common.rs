//! `controls` 内部共享绘制原语：只提供关联方法，不引入全局函数或可变全局状态。

use rustmp_material3::estimateTextWidth;
use rustmp_runtime::prelude::{Color, Composer, DrawCmd};

pub(crate) struct Paint;

impl Paint {
    pub(crate) fn rect(
        composer: &Composer,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        color: Color,
    ) {
        composer.draw(DrawCmd::Rect { x, y, width, height, color });
    }

    pub(crate) fn rrect(
        composer: &Composer,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        color: Color,
    ) {
        composer.draw(DrawCmd::RRect { x, y, width, height, radius, color });
    }

    pub(crate) fn text(
        composer: &Composer,
        x: f32,
        y: f32,
        text: impl Into<String>,
        size: f32,
        color: Color,
    ) {
        composer.draw(DrawCmd::Text { x, y, text: text.into(), size, color });
    }

    pub(crate) fn centered_text(
        composer: &Composer,
        cx: f32,
        y: f32,
        text: impl Into<String>,
        size: f32,
        color: Color,
    ) {
        let text = text.into();
        let width = estimateTextWidth(&text, size);
        composer.draw(DrawCmd::Text {
            x: cx - width * 0.5,
            y,
            text,
            size,
            color,
        });
    }

    pub(crate) fn hue_color(hue: f32) -> Color {
        let normalized = ((hue % 360.0) + 360.0) % 360.0 / 60.0;
        let sector = normalized as usize;
        let fraction = normalized - sector as f32;
        let (r, g, b) = match sector {
            0 => (1.0, fraction, 0.0),
            1 => (1.0 - fraction, 1.0, 0.0),
            2 => (0.0, 1.0, fraction),
            3 => (0.0, 1.0 - fraction, 1.0),
            4 => (fraction, 0.0, 1.0),
            _ => (1.0, 0.0, 1.0 - fraction),
        };
        [r, g, b, 1.0]
    }
}
