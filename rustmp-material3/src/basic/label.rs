//! `Label`：Material 3 的小型标注文本（对齐 M3 `Label` / compose-rs 的 `CenteredText` 语义）。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentTypography};

/// 对齐 `Label`：取 `labelLarge` 排版与 `onSurfaceVariant` 色，可指定字号。
#[allow(non_snake_case)]
#[composable]
pub fn Label(modifier: Modifier, text: String) {
    let (x, y) = modifier.offsetValue();
    let size = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let fontSize = if size > 0.0 { size } else { currentTypography().labelLarge.fontSize };
    composer.draw(DrawCmd::Text { x, y, text, size: fontSize, color: scheme.onSurfaceVariant });
}

/// 居中标注的辅助入口（对齐 compose-rs `CenteredText`）。
#[allow(non_snake_case)]
#[composable]
pub fn CenteredLabel(modifier: Modifier, text: String) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let size = modifier.fixedWidth().unwrap_or(0.0);

    let fontSize = if size > 0.0 { size } else { currentTypography().labelLarge.fontSize };
    let textWidth = estimateTextWidth(&text, fontSize);
    Label(Modifier::new().offset(x + (width - textWidth) / 2.0, y).size(fontSize, fontSize), text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{render, texts};

    #[test]
    fn label_uses_m3_variant_color() {
        let commands = render(|| {
            rustmp_call!(Label, Modifier::new().offset(4.0_f32, 8.0_f32).size(0.0_f32, 0.0_f32), "hint".to_string());
        });
        assert!(texts(&commands).contains(&"hint".to_string()));
        assert!(matches!(commands[0], DrawCmd::Text { color, .. }
            if color == crate::theme::lightColorScheme().onSurfaceVariant));
    }
}
