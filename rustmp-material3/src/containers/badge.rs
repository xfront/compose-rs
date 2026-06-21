//! `Badge`：小胶囊容器 + 文本。

use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::text::estimateTextWidth;
use crate::theme::{Color, currentTypography};

/// 对齐 `Badge`：小胶囊容器 + 文本。
#[allow(non_snake_case)]
#[composable]
pub fn Badge(
    x: f32,
    y: f32,
    height: f32,
    text: String,
    containerColor: Color,
    contentColor: Color,
) {
    let style = currentTypography().labelSmall;
    let width = estimateTextWidth(&text, style.fontSize) + 16.0;
    drawRRect(&composer, x, y, width, height, height / 2.0, containerColor);
    composer.draw(DrawCmd::Text {
        x: x + 8.0,
        y: y + (height - style.fontSize) / 2.0,
        text,
        size: style.fontSize,
        color: contentColor,
    });
}
