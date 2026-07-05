//! `InlineAlert`：带图标、标题与正文的状态条。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::{drawRRect, withAlpha};
use crate::theme::{currentColorScheme, currentShapes, currentTypography};
use super::common::{AlertKind, drawGlyph};

/// 对齐 `InlineAlert`：带图标、标题与正文的状态条。无正文时收为单行高度。
#[allow(non_snake_case)]
#[composable]
pub fn InlineAlert(modifier: Modifier, kind: AlertKind, title: String, message: String) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let typography = currentTypography();
    let hasMessage = !message.is_empty();
    let height = if hasMessage { 76.0 } else { 52.0 };
    let radius = currentShapes().extraSmall.radius(width, height);

    drawRRect(&composer, x, y, width, height, radius, kind.container(&scheme));
    let contentColor = kind.content(&scheme);

    // 图标圆盘。
    let r = 12.0;
    let iconCx = x + 16.0 + r;
    let iconCy = y + height / 2.0;
    drawRRect(
        &composer,
        iconCx - r,
        iconCy - r,
        r * 2.0,
        r * 2.0,
        r,
        withAlpha(kind.accent(&scheme), 0.16),
    );
    drawGlyph(&composer, iconCx, iconCy, kind.icon(), 15.0, kind.accent(&scheme));

    let textX = x + 16.0 + r * 2.0 + 12.0;
    let titleStyle = typography.titleSmall;
    let messageStyle = typography.bodySmall;
    let titleY = if hasMessage {
        y + 14.0
    } else {
        y + (height - titleStyle.fontSize) / 2.0
    };
    composer.draw(DrawCmd::Text {
        x: textX,
        y: titleY,
        text: title,
        size: titleStyle.fontSize,
        color: contentColor,
    });
    if hasMessage {
        composer.draw(DrawCmd::Text {
            x: textX,
            y: titleY + titleStyle.fontSize + 6.0,
            text: message,
            size: messageStyle.fontSize,
            color: withAlpha(contentColor, 0.85),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::common::{render, texts};

    #[test]
    fn inline_alert_draws_container_icon_and_texts() {
        let commands = render(|| {
            rustmp_call!(InlineAlert, Modifier::new().offset(0.0_f32, 0.0_f32).width(300.0_f32), AlertKind::Warning, "Heads up".to_string(), "Something needs attention".to_string());
        });
        assert!(matches!(commands[0], DrawCmd::RRect { .. }));
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "Heads up"));
        assert!(all.iter().any(|t| t == "Something needs attention"));
        assert!(all.iter().any(|t| t == "⚠"));
    }
}
