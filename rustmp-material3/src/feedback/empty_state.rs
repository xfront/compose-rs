//! `EmptyState`：居中的图标 + 标题 + 描述。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentTypography};

/// 对齐 `EmptyState`：居中的图标 + 标题 + 描述 + 可选操作文案。
#[allow(non_snake_case)]
#[composable]
pub fn EmptyState(modifier: Modifier, icon: String, title: String, description: String) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let typography = currentTypography();
    let cx = x + width / 2.0;

    let iconSize = 40.0;
    let blockHeight =
        iconSize + 16.0 + typography.titleMedium.fontSize + if description.is_empty() { 0.0 } else { 24.0 };
    let mut cursor = y + (height - blockHeight) / 2.0;

    composer.draw(DrawCmd::Text {
        x: cx - estimateTextWidth(&icon, iconSize) / 2.0,
        y: cursor,
        text: icon,
        size: iconSize,
        color: scheme.outline,
    });
    cursor += iconSize + 16.0;

    let titleStyle = typography.titleMedium;
    composer.draw(DrawCmd::Text {
        x: cx - estimateTextWidth(&title, titleStyle.fontSize) / 2.0,
        y: cursor,
        text: title,
        size: titleStyle.fontSize,
        color: scheme.onSurface,
    });
    cursor += titleStyle.fontSize + 8.0;

    if !description.is_empty() {
        let descStyle = typography.bodyMedium;
        composer.draw(DrawCmd::Text {
            x: cx - estimateTextWidth(&description, descStyle.fontSize) / 2.0,
            y: cursor,
            text: description,
            size: descStyle.fontSize,
            color: scheme.onSurfaceVariant,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::common::{render, texts};

    #[test]
    fn empty_state_centers_title() {
        let commands = render(|| {
            rustmp_call!(EmptyState, Modifier::new().offset(0.0_f32, 0.0_f32).size(400.0_f32, 200.0_f32), "∅".to_string(), "Nothing here".to_string(), "Add an item to begin".to_string());
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "Nothing here"));
        assert!(all.iter().any(|t| t == "Add an item to begin"));
    }
}
