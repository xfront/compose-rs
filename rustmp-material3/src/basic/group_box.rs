//! `GroupBox`：描边容器 + 左上角标题。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 对齐 `GroupBox`：描边容器 + 左上角标题（以背景块断开上边线）。
#[allow(non_snake_case)]
#[composable]
pub fn GroupBox(modifier: Modifier, title: String, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let style = currentTypography().labelLarge;
    drawRRect(
        &composer,
        x,
        y + style.fontSize / 2.0,
        width,
        height - style.fontSize / 2.0,
        currentShapes().small.radius(width, height),
        scheme.outlineVariant,
    );
    drawRRect(
        &composer,
        x + 1.0,
        y + style.fontSize / 2.0 + 1.0,
        (width - 2.0).max(0.0),
        (height - style.fontSize / 2.0 - 2.0).max(0.0),
        (currentShapes().small.radius(width, height) - 1.0).max(0.0),
        scheme.surface,
    );
    // 标题块：先铺背景再写字，视觉上打断上边线。
    let titleWidth = estimateTextWidth(&title, style.fontSize);
    drawRRect(&composer, x + 12.0, y, titleWidth + 8.0, style.fontSize + 2.0, 0.0, scheme.surface);
    composer.draw(DrawCmd::Text {
        x: x + 16.0,
        y,
        text: title,
        size: style.fontSize,
        color: scheme.primary,
    });
    content();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::common::{render, texts};

    #[test]
    fn group_box_runs_content() {
        let commands = render(|| {
            rustmp_call!(GroupBox, Modifier::new().offset(0.0_f32, 0.0_f32).size(300.0_f32, 160.0_f32), "Settings".to_string(), || {
                rustmp_call!(crate::text::Text, Modifier::new().offset(20.0_f32, 40.0_f32), "inner".to_string(), Default::default());
            });
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "Settings"));
        assert!(all.iter().any(|t| t == "inner"));
    }
}
