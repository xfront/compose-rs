//! `Popover`：带浮起的表面容器 + 内容闭包。

use rustmp_runtime::prelude::*;

use crate::common::drawContainer;
use crate::theme::{currentColorScheme, currentShapes};

/// 对齐 `Popover`：带浮起的表面容器 + 内容闭包（锚定 / 命中由宿主负责）。
#[allow(non_snake_case)]
#[composable]
pub fn Popover(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    content: impl FnOnce(),
) {
    let scheme = currentColorScheme();
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        scheme.surfaceContainer,
        currentShapes().medium,
        None,
        6.0,
        scheme.scrim,
    );
    content();
}
