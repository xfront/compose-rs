//! `SettingsSection` / `SettingsItem`（对齐 compose-rs `widgets/advanced.rs` 的设置分组控件）。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::{drawRRect, stateColor};
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 对齐 `SettingsSection`：分组标题 + 下划线 + 内容槽位（`content` 最后）。
#[allow(non_snake_case)]
#[composable]
pub fn SettingsSection(modifier: Modifier, title: String, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let style = currentTypography().labelLarge;
    composer.draw(DrawCmd::Text {
        x,
        y,
        text: title,
        size: style.fontSize,
        color: scheme.primary,
    });
    drawRRect(&composer, x, y + style.fontSize + 8.0, width, 1.0, 0.0, scheme.outlineVariant);
    content();
}

/// 对齐 `SettingsItem`：标题 + 副标题两行，点击热区由 `modifier` 落地。
#[allow(non_snake_case)]
#[composable]
pub fn SettingsItem(modifier: Modifier, title: String, subtitle: String, enabled: bool, interactionSource: MutableInteractionSource) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let typography = currentTypography();
    let fill = if enabled {
        stateColor(scheme.surface, &interactionSource)
    } else {
        scheme.surfaceContainerLow
    };
    drawRRect(&composer, x, y, width, height, currentShapes().small.radius(width, height), fill);
    let foreground = if enabled { scheme.onSurface } else { scheme.onSurfaceVariant };
    composer.draw(DrawCmd::Text {
        x: x + 12.0,
        y: y + 10.0,
        text: title,
        size: typography.bodyLarge.fontSize,
        color: foreground,
    });
    composer.draw(DrawCmd::Text {
        x: x + 12.0,
        y: y + 12.0 + typography.bodyLarge.fontSize,
        text: subtitle,
        size: typography.bodySmall.fontSize,
        color: scheme.onSurfaceVariant,
    });
    modifier.drawLayout(&composer, x, y, width, height);
    if enabled {
        modifier.applyTo(&composer, x, y, width, height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{render, texts};

    #[test]
    fn settings_section_draws_title_then_content() {
        let commands = render(|| {
            rustmp_call!(SettingsSection, Modifier::new().offset(0.0_f32, 0.0_f32).width(200.0_f32), "General".to_string(), || {
                rustmp_call!(crate::text::Text, Modifier::new().offset(0.0_f32, 30.0_f32), "body".to_string(), Default::default());
            });
        });
        let all = texts(&commands);
        assert_eq!(all[0], "General");
        assert!(all.contains(&"body".to_string()));
    }

    #[test]
    fn settings_item_draws_two_lines() {
        let commands = render(|| {
            let source = rustmp_foundation::mutableInteractionSourceOf();
            rustmp_call!(SettingsItem, Modifier::default().then(Modifier::new().offset(0.0_f32, 0.0_f32).size(200.0_f32, 56.0_f32)), "Theme".to_string(), "Dark mode".to_string(), true, source);
        });
        let all = texts(&commands);
        assert!(all.contains(&"Theme".to_string()) && all.contains(&"Dark mode".to_string()));
    }
}
