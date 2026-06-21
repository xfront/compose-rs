//! `AlertDialog`：标题 + 正文 + 确认 / 取消动作。

use rustmp_runtime::prelude::*;

use crate::common::drawContainer;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 对齐 `AlertDialog`：`(x, y, width, height)` 为对话框卡片矩形（遮罩 / 居中由宿主负责）。
/// 标题 + 正文 + 可选确认 / 取消动作文案。
#[allow(non_snake_case)]
#[composable]
pub fn AlertDialog(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    title: String,
    text: String,
    confirmLabel: Option<String>,
    dismissLabel: Option<String>,
) {
    let scheme = currentColorScheme();
    let typography = currentTypography();
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        scheme.surfaceContainerHigh,
        currentShapes().extraLarge,
        None,
        3.0,
        scheme.scrim,
    );

    let pad = 24.0;
    let titleStyle = typography.headlineSmall;
    let textStyle = typography.bodyMedium;
    composer.draw(DrawCmd::Text {
        x: x + pad,
        y: y + pad,
        text: title,
        size: titleStyle.fontSize,
        color: scheme.onSurface,
    });

    let actionStyle = typography.labelLarge;
    let actionsHeight = 40.0;
    if !text.is_empty() {
        composer.draw(DrawCmd::Text {
            x: x + pad,
            y: y + pad + titleStyle.fontSize + 12.0,
            text,
            size: textStyle.fontSize,
            color: scheme.onSurfaceVariant,
        });
    }

    // 动作按钮右对齐排布（近似 TextButton 的标签，无交互态）。
    let mut cursorX = x + width - pad;
    for label in [confirmLabel, dismissLabel].into_iter().flatten().rev() {
        let labelWidth = estimateTextWidth(&label, actionStyle.fontSize);
        cursorX -= labelWidth;
        composer.draw(DrawCmd::Text {
            x: cursorX,
            y: y + height - actionsHeight - actionStyle.fontSize / 2.0,
            text: label,
            size: actionStyle.fontSize,
            color: scheme.primary,
        });
        cursorX -= 16.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::common::{render, texts};

    #[test]
    fn alert_dialog_lists_actions() {
        let commands = render(|| {
            rustmp_call!(
                AlertDialog,
                0.0_f32,
                0.0_f32,
                320.0_f32,
                180.0_f32,
                "Delete?".to_string(),
                "This cannot be undone.".to_string(),
                Some("OK".to_string()),
                Some("Cancel".to_string())
            );
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "Delete?"));
        assert!(all.iter().any(|t| t == "OK"));
        assert!(all.iter().any(|t| t == "Cancel"));
    }
}
