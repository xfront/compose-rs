//! `Snackbar`：容器 + 消息 + 可选动作文本。

use rustmp_runtime::prelude::*;

use crate::common::drawContainer;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 对齐 `Snackbar`：容器 + 消息 + 可选动作文本。
#[allow(non_snake_case)]
#[composable]
pub fn Snackbar(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    message: String,
    actionLabel: Option<String>,
) {
    let scheme = currentColorScheme();
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        scheme.inverseSurface,
        currentShapes().extraSmall,
        None,
        3.0,
        scheme.scrim,
    );
    let style = currentTypography().bodyMedium;
    composer.draw(DrawCmd::Text {
        x: x + 16.0,
        y: y + (height - style.fontSize) / 2.0,
        text: message,
        size: style.fontSize,
        color: scheme.inverseOnSurface,
    });
    if let Some(label) = actionLabel {
        let actionStyle = currentTypography().labelLarge;
        composer.draw(DrawCmd::Text {
            x: x + width - estimateTextWidth(&label, actionStyle.fontSize) - 16.0,
            y: y + (height - actionStyle.fontSize) / 2.0,
            text: label,
            size: actionStyle.fontSize,
            color: scheme.inversePrimary,
        });
    }
}
