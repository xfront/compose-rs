//! `ListItem`：列表条目（前导图标 + 主 / 次文本 + 尾部图标）。

use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};
use super::common::drawGlyph;

/// 对齐 `ListItem`：前导图标 + 主 / 次文本 + 尾部图标；`selected` 时整行胶囊高亮。
#[allow(non_snake_case)]
#[composable]
pub fn ListItem(
    primary: String,
    secondary: Option<String>,
    leading: Option<String>,
    trailing: Option<String>,
    selected: bool,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    let scheme = currentColorScheme();
    let typography = currentTypography();
    if selected {
        drawRRect(
            &composer,
            x,
            y,
            width,
            height,
            currentShapes().full.radius(width, height),
            scheme.secondaryContainer,
        );
    }
    let hasSecondary = secondary.is_some();
    let primaryStyle = typography.bodyLarge;
    let secondaryStyle = typography.bodyMedium;
    let centerY = y + height / 2.0;

    let mut textX = x + 16.0;
    if let Some(icon) = leading {
        drawGlyph(&composer, x + 32.0, centerY, &icon, 24.0, scheme.onSurfaceVariant);
        textX = x + 56.0 + 12.0;
    }
    if let Some(icon) = trailing {
        drawGlyph(&composer, x + width - 32.0, centerY, &icon, 24.0, scheme.onSurfaceVariant);
    }

    let contentColor = if selected { scheme.onSecondaryContainer } else { scheme.onSurface };
    let primaryY = if hasSecondary { y + 12.0 } else { centerY - primaryStyle.fontSize / 2.0 };
    composer.draw(DrawCmd::Text {
        x: textX,
        y: primaryY,
        text: primary,
        size: primaryStyle.fontSize,
        color: contentColor,
    });
    if let Some(secondary) = secondary {
        composer.draw(DrawCmd::Text {
            x: textX,
            y: primaryY + primaryStyle.fontSize + 2.0,
            text: secondary,
            size: secondaryStyle.fontSize,
            color: scheme.onSurfaceVariant,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::common::{render, texts};
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn list_item_emits_texts_and_icons() {
        let commands = render(|| {
            rustmp_call!(
                ListItem,
                "Inbox".to_string(),
                Some("3 new".to_string()),
                Some("▣".to_string()),
                Some("›".to_string()),
                true,
                0.0_f32,
                0.0_f32,
                300.0_f32,
                56.0_f32
            );
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "Inbox"));
        assert!(all.iter().any(|t| t == "3 new"));
        assert!(all.iter().any(|t| t == "▣"));
        // 选中态先画胶囊背景。
        assert!(matches!(commands[0], DrawCmd::RRect { .. }));
    }
}
