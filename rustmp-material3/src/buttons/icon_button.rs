//! `IconButton`：圆形图标按钮。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::drawRRect;
use crate::theme::currentColorScheme;
use super::common::ButtonDefaults;

#[allow(non_snake_case)]
#[composable]
pub fn IconButton(modifier: Modifier, icon: String, enabled: bool, interactionSource: MutableInteractionSource) {
    let (x, y) = modifier.offsetValue();
    let size = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let colors = ButtonDefaults::iconColors(&scheme);
    let container = colors.containerFor(enabled, &interactionSource);
    let content = colors.contentFor(enabled);
    drawRRect(&composer, x, y, size, size, size / 2.0, container);
    composer.draw(DrawCmd::Text {
        x: x + (size - ButtonDefaults::ICON_SIZE) / 2.0,
        y: y + (size - ButtonDefaults::ICON_SIZE) / 2.0,
        text: icon,
        size: ButtonDefaults::ICON_SIZE,
        color: content,
    });
    modifier.drawLayout(&composer, x, y, size, size);
    modifier.applyTo(&composer, x, y, size, size);
}
