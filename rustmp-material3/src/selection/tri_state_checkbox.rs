//! `TriStateCheckbox`：未选 / 选中 / 不确定三态。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::{drawRRect, pressedColor};
use crate::theme::currentColorScheme;
use super::common::{CheckboxState, enabledColor};

#[allow(non_snake_case)]
#[composable]
pub fn TriStateCheckbox(modifier: Modifier, state: MutableState<CheckboxState>, enabled: bool, interactionSource: MutableInteractionSource) {
    let (x, y) = modifier.offsetValue();
    let size = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let value = state.get();
    let active = enabledColor(scheme.primary, enabled, &scheme.onSurface);
    let container = if value == CheckboxState::Unchecked {
        [0.0, 0.0, 0.0, 0.0]
    } else {
        pressedColor(active, &interactionSource)
    };
    drawRRect(&composer, x, y, size, size, 4.0, container);
    match value {
        CheckboxState::Checked => composer.draw(DrawCmd::Text {
            x: x + size * 0.14,
            y: y - size * 0.04,
            text: "✓".to_string(),
            size: size * 0.86,
            color: scheme.onPrimary,
        }),
        CheckboxState::Indeterminate => composer.draw(DrawCmd::Rect {
            x: x + size * 0.25,
            y: y + size * 0.44,
            width: size * 0.5,
            height: size * 0.12,
            color: scheme.onPrimary,
        }),
        CheckboxState::Unchecked => {}
    }
    // 交互内聚：控件自登记点击推进三态。
    if enabled {
        let target = state;
        rustmp_ui::EventModifier::clickable(true, move || {
            let next = target.get().next();
            target.set(next);
        })
        .applyTo(&composer, x, y, size, size);
    }
    modifier.drawLayout(&composer, x, y, size, size);
    modifier.applyTo(&composer, x, y, size, size);
}
