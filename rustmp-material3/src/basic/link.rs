//! `Link`：主色文本 + 底部细下划线。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentTypography};

/// 对齐 `Link`：主色文本 + 底部细下划线（无描边原语，用矩形近似）。
#[allow(non_snake_case)]
#[composable]
pub fn Link(modifier: Modifier, label: String) {
    let (x, y) = modifier.offsetValue();

    let scheme = currentColorScheme();
    let style = currentTypography().bodyMedium;
    let width = estimateTextWidth(&label, style.fontSize);
    composer.draw(DrawCmd::Text {
        x,
        y,
        text: label,
        size: style.fontSize,
        color: scheme.primary,
    });
    drawRRect(&composer, x, y + style.fontSize + 1.0, width, 1.0, 0.0, scheme.primary);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::common::{render, texts};
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn link_underlines_label() {
        let commands = render(|| {
            rustmp_call!(Link, Modifier::new().offset(0.0_f32, 0.0_f32), "docs".to_string());
        });
        // 文本 + 下划线矩形。
        assert!(texts(&commands).iter().any(|t| t == "docs"));
        assert!(commands.iter().any(|c| matches!(c, DrawCmd::Rect { height, .. } if *height == 1.0)));
    }
}
