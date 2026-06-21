//! `Banner`：全宽信息横幅。

use rustmp_runtime::prelude::*;

use crate::common::{drawContainer, withAlpha};
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};
use super::common::{AlertKind, drawGlyph};

/// 对齐 `Banner`：全宽信息横幅，图标居左、文案居中、可含操作文案居右。
#[allow(non_snake_case)]
#[composable]
pub fn Banner(
    kind: AlertKind,
    x: f32,
    y: f32,
    width: f32,
    title: String,
    message: String,
    actionLabel: Option<String>,
) {
    let scheme = currentColorScheme();
    let typography = currentTypography();
    let height = 72.0;
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        kind.container(&scheme),
        currentShapes().extraSmall,
        None,
        0.0,
        scheme.scrim,
    );
    let contentColor = kind.content(&scheme);
    let iconCx = x + 32.0;
    let iconCy = y + height / 2.0;
    drawGlyph(&composer, iconCx, iconCy, kind.icon(), 18.0, kind.accent(&scheme));

    let textX = x + 56.0;
    let titleStyle = typography.titleSmall;
    let messageStyle = typography.bodySmall;
    let hasMessage = !message.is_empty();
    let titleY = if hasMessage { y + 16.0 } else { y + (height - titleStyle.fontSize) / 2.0 };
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
            y: titleY + titleStyle.fontSize + 5.0,
            text: message,
            size: messageStyle.fontSize,
            color: withAlpha(contentColor, 0.85),
        });
    }
    if let Some(label) = actionLabel {
        let actionStyle = typography.labelLarge;
        let labelWidth = estimateTextWidth(&label, actionStyle.fontSize);
        composer.draw(DrawCmd::Text {
            x: x + width - labelWidth - 16.0,
            y: y + (height - actionStyle.fontSize) / 2.0,
            text: label,
            size: actionStyle.fontSize,
            color: kind.accent(&scheme),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::common::{render, texts};

    #[test]
    fn banner_includes_action_label() {
        let commands = render(|| {
            rustmp_call!(
                Banner,
                AlertKind::Error,
                0.0_f32,
                0.0_f32,
                320.0_f32,
                "Failed".to_string(),
                "Could not save".to_string(),
                Some("Retry".to_string())
            );
        });
        assert!(texts(&commands).iter().any(|t| t == "Retry"));
    }
}
