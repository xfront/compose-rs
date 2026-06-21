//! `ExtendedFloatingActionButton`：带标签的宽版浮动操作按钮。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::theme::{currentColorScheme, currentShapes, currentTypography};
use super::common::{ButtonDefaults, composeLabelButton};

#[allow(non_snake_case)]
#[composable]
pub fn ExtendedFloatingActionButton(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    label: String,
    enabled: bool,
    interactionSource: MutableInteractionSource,
    modifier: Modifier,
) {
    let scheme = currentColorScheme();
    let colors = ButtonDefaults::fabColors(&scheme);
    let style = currentTypography().labelLarge;
    composeLabelButton(
        &composer,
        x,
        y,
        width,
        height,
        label,
        colors,
        currentShapes().full,
        style,
        enabled,
        false,
        6.0,
        &interactionSource,
    );
    modifier.drawLayout(&composer, x, y, width, height);
    modifier.applyTo(&composer, x, y, width, height);
}
