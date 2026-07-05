//! `Kbd`：一排键帽。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::{drawRRect, withAlpha};
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};
use super::common::drawGlyph;

/// 对齐 `Kbd`：一排键帽，每枚含居中文本。
#[allow(non_snake_case)]
#[composable]
pub fn Kbd(modifier: Modifier, keys: &[String]) {
    let (x, y) = modifier.offsetValue();

    let scheme = currentColorScheme();
    let style = currentTypography().labelSmall;
    let capHeight = 22.0;
    let gap = 4.0;
    let mut cursor = x;
    for key in keys {
        let capWidth = (estimateTextWidth(key, style.fontSize) + 12.0).max(22.0);
        drawRRect(
            &composer,
            cursor,
            y,
            capWidth,
            capHeight,
            currentShapes().extraSmall.radius(capWidth, capHeight),
            scheme.surfaceContainerHighest,
        );
        drawRRect(
            &composer,
            cursor + 1.0,
            y + capHeight - 3.0,
            capWidth - 2.0,
            2.0,
            1.0,
            withAlpha(scheme.outline, 0.5),
        );
        drawGlyph(&composer, cursor + capWidth / 2.0, y + capHeight / 2.0, key, style.fontSize, scheme.onSurface);
        cursor += capWidth + gap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::common::{render, texts};

    #[test]
    fn kbd_renders_each_key() {
        let keys = vec!["Ctrl".to_string(), "C".to_string()];
        let commands = render(|| {
            rustmp_call!(Kbd, Modifier::new().offset(0.0_f32, 0.0_f32), keys.as_slice());
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "Ctrl"));
        assert!(all.iter().any(|t| t == "C"));
    }
}
