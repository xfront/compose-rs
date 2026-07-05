//! `ImagePlaceholder`：图片加载前的中性占位框。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};
use super::common::drawGlyph;

/// 对齐 `ImagePlaceholder`：图片加载前的中性占位框 + 居中图标 / 文案。
#[allow(non_snake_case)]
#[composable]
pub fn ImagePlaceholder(modifier: Modifier, label: String) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let style = currentTypography().labelMedium;
    drawRRect(
        &composer,
        x,
        y,
        width,
        height,
        currentShapes().small.radius(width, height),
        scheme.surfaceContainerHighest,
    );
    drawGlyph(&composer, x + width / 2.0, y + height / 2.0 - style.fontSize, "▦", 28.0, scheme.outline);
    let textWidth = estimateTextWidth(&label, style.fontSize);
    composer.draw(DrawCmd::Text {
        x: x + width / 2.0 - textWidth / 2.0,
        y: y + height / 2.0 + 8.0,
        text: label,
        size: style.fontSize,
        color: scheme.onSurfaceVariant,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::common::{render, texts};

    #[test]
    fn image_placeholder_centers_label() {
        let commands = render(|| {
            rustmp_call!(ImagePlaceholder, Modifier::new().offset(0.0_f32, 0.0_f32).size(200.0_f32, 120.0_f32), "cover".to_string());
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "cover"));
        assert!(all.iter().any(|t| t == "▦"));
    }
}
