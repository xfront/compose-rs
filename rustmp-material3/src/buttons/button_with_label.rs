//! `ButtonWithLabel`：带文本标签的通用按钮，便于无子组合时直接使用。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::theme::{MaterialShape, currentTypography};
use super::common::{ButtonColors, composeLabelButton};

#[allow(non_snake_case)]
#[composable]
pub fn ButtonWithLabel(modifier: Modifier, label: String, colors: ButtonColors, shape: MaterialShape, enabled: bool, interactionSource: MutableInteractionSource) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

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
