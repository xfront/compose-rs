//! `StatusBar`：细长状态条，左 / 右文本。

use rustmp_runtime::prelude::*;

use crate::common::drawContainer;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 对齐 `StatusBar`：细长状态条，左 / 右文本。
#[allow(non_snake_case)]
#[composable]
pub fn StatusBar(left: String, right: String, x: f32, y: f32, width: f32, height: f32) {
    let scheme = currentColorScheme();
    let typography = currentTypography();
    let style = typography.labelSmall;
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        scheme.surfaceContainer,
        currentShapes().extraSmall,
        None,
        0.0,
        scheme.scrim,
    );
    let textY = y + (height - style.fontSize) / 2.0;
    composer.draw(DrawCmd::Text {
        x: x + 12.0,
        y: textY,
        text: left,
        size: style.fontSize,
        color: scheme.onSurfaceVariant,
    });
    let rightWidth = estimateTextWidth(&right, style.fontSize);
    composer.draw(DrawCmd::Text {
        x: x + width - rightWidth - 12.0,
        y: textY,
        text: right,
        size: style.fontSize,
        color: scheme.onSurfaceVariant,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::common::{render, texts};

    #[test]
    fn status_bar_emits_both_sides() {
        let commands = render(|| {
            rustmp_call!(StatusBar, "Ready".to_string(), "100%".to_string(), 0.0_f32, 0.0_f32, 400.0_f32, 24.0_f32);
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "Ready"));
        assert!(all.iter().any(|t| t == "100%"));
    }
}
