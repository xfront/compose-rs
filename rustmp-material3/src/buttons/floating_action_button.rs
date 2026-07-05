//! `FloatingActionButton`：圆形浮动操作按钮。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::drawContainer;
use crate::theme::{currentColorScheme, currentShapes};
use super::common::ButtonDefaults;

#[allow(non_snake_case)]
#[composable]
pub fn FloatingActionButton(modifier: Modifier, icon: String, enabled: bool, interactionSource: MutableInteractionSource) {
    let (x, y) = modifier.offsetValue();
    let size = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let colors = ButtonDefaults::fabColors(&scheme);
    let container = colors.containerFor(enabled, &interactionSource);
    drawContainer(
        &composer,
        x,
        y,
        size,
        size,
        container,
        currentShapes().full,
        None,
        6.0,
        scheme.scrim,
    );
    composer.draw(DrawCmd::Text {
        x: x + size * 0.3,
        y: y + size * 0.3,
        text: icon,
        size: size * 0.4,
        color: colors.contentFor(enabled),
    });
    modifier.drawLayout(&composer, x, y, size, size);
    modifier.applyTo(&composer, x, y, size, size);
}
