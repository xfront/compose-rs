//! `ButtonWithLabel`：带文本标签的通用按钮，便于无子组合时直接使用。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::theme::{MaterialShape, currentTypography};
use super::common::{ButtonColors, composeLabelButton};

#[allow(non_snake_case)]
#[composable]
pub fn ButtonWithLabel(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    label: String,
    colors: ButtonColors,
    shape: MaterialShape,
    enabled: bool,
    interactionSource: MutableInteractionSource,
    modifier: Modifier,
) {
    let style = currentTypography().labelLarge;
    composeLabelButton(
        &composer,
        x,
        y,
        width,
        height,
        label,
        colors,
        shape,
        style,
        enabled,
        false,
        0.0,
        &interactionSource,
    );
    modifier.drawLayout(&composer, x, y, width, height);
    modifier.applyTo(&composer, x, y, width, height);
}
