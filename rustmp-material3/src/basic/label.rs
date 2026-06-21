//! `Label`：Material 3 的小型标注文本（对齐 M3 `Label` / compose-rs 的 `CenteredText` 语义）。

use rustmp_runtime::prelude::*;

use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentTypography};

/// 对齐 `Label`：取 `labelLarge` 排版与 `onSurfaceVariant` 色，可指定字号。
#[allow(non_snake_case)]
#[composable]
pub fn Label(text: String, x: f32, y: f32, size: f32) {
    let scheme = currentColorScheme();
    let fontSize = if size > 0.0 { size } else { currentTypography().labelLarge.fontSize };
    composer.draw(DrawCmd::Text { x, y, text, size: fontSize, color: scheme.onSurfaceVariant });
}

/// 居中标注的辅助入口（对齐 compose-rs `CenteredText`）。
#[allow(non_snake_case)]
#[composable]
pub fn CenteredLabel(text: String, x: f32, y: f32, width: f32, size: f32) {
    let fontSize = if size > 0.0 { size } else { currentTypography().labelLarge.fontSize };
    let textWidth = estimateTextWidth(&text, fontSize);
    Label(text, x + (width - textWidth) / 2.0, y, fontSize);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{render, texts};

    #[test]
    fn label_uses_m3_variant_color() {
        let commands = render(|| {
            rustmp_call!(Label, "hint".to_string(), 4.0_f32, 8.0_f32, 0.0_f32);
        });
        assert!(texts(&commands).contains(&"hint".to_string()));
        assert!(matches!(commands[0], DrawCmd::Text { color, .. }
            if color == crate::theme::lightColorScheme().onSurfaceVariant));
    }
}
