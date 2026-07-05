//! `Tooltip`：自适应宽度的气泡 + 指针。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentTypography};

/// 对齐 `Tooltip`：`(x, y)` 为气泡左上角，宽度自适应文案；底部带小三角指针。
#[allow(non_snake_case)]
#[composable]
pub fn Tooltip(modifier: Modifier, text: String) {
    let (x, y) = modifier.offsetValue();

    let scheme = currentColorScheme();
    let typography = currentTypography();
    let style = typography.bodySmall;
    let paddingX = 12.0;
    let height = 30.0;
    let width = estimateTextWidth(&text, style.fontSize) + paddingX * 2.0;

    drawRRect(&composer, x, y, width, height, 6.0, scheme.inverseSurface);
    // 指针：气泡底边居中的小方块（近似三角）。
    let pointer = 6.0;
    drawRRect(
        &composer,
        x + width / 2.0 - pointer / 2.0,
        y + height - 1.0,
        pointer,
        pointer,
        1.0,
        scheme.inverseSurface,
    );
    composer.draw(DrawCmd::Text {
        x: x + paddingX,
        y: y + (height - style.fontSize) / 2.0,
        text,
        size: style.fontSize,
        color: scheme.inverseOnSurface,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::common::{render, texts};
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn tooltip_draws_bubble_and_text() {
        let commands = render(|| {
            rustmp_call!(Tooltip, Modifier::new().offset(0.0_f32, 0.0_f32), "Saved".to_string());
        });
        assert!(matches!(commands[0], DrawCmd::RRect { .. }));
        assert!(texts(&commands).iter().any(|t| t == "Saved"));
    }
}
