//! `Button`：绘制容器后执行内容闭包，内容槽放最后。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::theme::MaterialShape;
use super::common::{ButtonColors, composeButton};

#[allow(non_snake_case)]
#[composable]
pub fn Button(modifier: Modifier, colors: ButtonColors, shape: MaterialShape, enabled: bool, interactionSource: MutableInteractionSource, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    composeButton(
        &composer,
        x,
        y,
        width,
        height,
        colors,
        shape,
        enabled,
        false,
        0.0,
        &interactionSource,
    );
    modifier.drawLayout(&composer, x, y, width, height);
    modifier.applyTo(&composer, x, y, width, height);
    content();
}
