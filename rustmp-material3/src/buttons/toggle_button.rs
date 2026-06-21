//! `ToggleButton`：切换按钮，选中态由外部 `MutableState<bool>` 持有。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::theme::{currentColorScheme, currentShapes, currentTypography};
use super::common::{ButtonDefaults, composeLabelButton};

#[allow(non_snake_case)]
#[composable]
pub fn ToggleButton(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    label: String,
    selected: MutableState<bool>,
    enabled: bool,
    interactionSource: MutableInteractionSource,
    modifier: Modifier,
) {
    let scheme = currentColorScheme();
    let isSelected = composer.read(selected);
    let (colors, border) = if isSelected {
        (ButtonDefaults::filledColors(&scheme), false)
    } else {
        (ButtonDefaults::outlinedColors(&scheme), true)
    };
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
        border,
        0.0,
        &interactionSource,
    );
    // 交互内聚：控件自登记点击翻转选中态。
    if enabled {
        let target = selected;
        rustmp_ui::EventModifier::clickable(true, move || target.set(!target.get()))
            .applyTo(&composer, x, y, width, height);
    }
    modifier.drawLayout(&composer, x, y, width, height);
    modifier.applyTo(&composer, x, y, width, height);
}
