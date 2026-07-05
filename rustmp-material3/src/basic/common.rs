//! 基础补全控件共享的绘制辅助与测试工具。

use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::text::estimateTextWidth;
use crate::theme::{glassSpecFor, Color, ColorScheme};

/// 在 `(cx, cy)` 居中绘制单字形图标。
pub(crate) fn drawGlyph(composer: &Composer, cx: f32, cy: f32, glyph: &str, size: f32, color: Color) {
    let width = estimateTextWidth(glyph, size);
    composer.draw(DrawCmd::Text {
        x: cx - width / 2.0,
        y: cy - size / 2.0,
        text: glyph.to_string(),
        size,
        color,
    });
}

/// 胶囊标签通用绘制：返回其占用的水平宽度，供调用方排布。
pub(crate) fn drawChipPill(
    composer: &Composer,
    x: f32,
    y: f32,
    height: f32,
    label: &str,
    leading: Option<&str>,
    filled: bool,
    fillColor: Color,
    borderColor: Color,
    contentColor: Color,
    fontSize: f32,
) -> f32 {
    let padX = 12.0;
    let iconSlot = leading.map(|_| 20.0).unwrap_or(0.0);
    let textWidth = estimateTextWidth(label, fontSize);
    let width = padX * 2.0 + textWidth + if iconSlot > 0.0 { iconSlot + 6.0 } else { 0.0 };
    let radius = height / 2.0;
    let spec = glassSpecFor(fillColor).withRadius(radius);
    if spec.enabled {
        composer.glassPanel(
            x,
            y,
            width,
            height,
            spec.radius,
            spec.tint,
            spec.blur,
            spec.highlight,
            spec.outline,
            spec.line,
        );
    } else if filled {
        drawRRect(composer, x, y, width, height, radius, fillColor);
    } else {
        drawRRect(composer, x, y, width, height, radius, borderColor);
        drawRRect(
            composer,
            x + 1.0,
            y + 1.0,
            (width - 2.0).max(0.0),
            (height - 2.0).max(0.0),
            (radius - 1.0).max(0.0),
            fillColor,
        );
    }
    let mut cursor = x + padX;
    if let Some(icon) = leading {
        drawGlyph(composer, cursor + 8.0, y + height / 2.0, icon, 16.0, contentColor);
        cursor += iconSlot + 6.0;
    }
    composer.draw(DrawCmd::Text {
        x: cursor,
        y: y + (height - fontSize) / 2.0,
        text: label.to_string(),
        size: fontSize,
        color: contentColor,
    });
    width
}

/// 单个头像圆盘绘制。
pub(crate) fn drawAvatar(composer: &Composer, x: f32, y: f32, size: f32, initials: &str, scheme: &ColorScheme) {
    drawRRect(composer, x, y, size, size, size / 2.0, scheme.primaryContainer);
    let fontSize = size * 0.4;
    drawGlyph(composer, x + size / 2.0, y + size / 2.0, initials, fontSize, scheme.onPrimaryContainer);
}

/// 在主题下渲染一段组合，返回绘制命令列表（测试工具）。
#[cfg(test)]
pub(crate) fn render<F: FnOnce()>(content: F) -> Vec<DrawCmd> {
    use crate::theme::{MaterialTheme, Shapes, Typography, lightColorScheme};
    use rustmp_runtime::runtime::ComposeContext;

    let context = ComposeContext::new();
    let window = context.createWindow();
    context.recompose(window, |_| {
        rustmp_call!(
            MaterialTheme,
            lightColorScheme(),
            Typography::default(),
            Shapes::default(),
            content
        );
    });
    context.drawCommands(window)
}

/// 抽取绘制命令里的文本内容（测试工具）。
#[cfg(test)]
pub(crate) fn texts(commands: &[DrawCmd]) -> Vec<String> {
    commands
        .iter()
        .filter_map(|c| match c {
            DrawCmd::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}
