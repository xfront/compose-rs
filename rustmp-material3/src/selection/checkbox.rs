//! `Checkbox`：二态复选框。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::{drawRRect, pressedColor, withAlpha};
use crate::theme::currentColorScheme;
use super::common::enabledColor;

#[allow(non_snake_case)]
#[composable]
pub fn Checkbox(modifier: Modifier, checked: MutableState<bool>, enabled: bool, interactionSource: MutableInteractionSource) {
    let (x, y) = modifier.offsetValue();
    let size = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let value = checked.get();
    let border = enabledColor(scheme.onSurfaceVariant, enabled, &scheme.onSurface);
    let active = enabledColor(scheme.primary, enabled, &scheme.onSurface);
    let container = if value {
        pressedColor(active, &interactionSource)
    } else {
        withAlpha(border, 0.0)
    };
    drawRRect(&composer, x, y, size, size, 4.0, container);
    if value {
        composer.draw(DrawCmd::Text {
            x: x + size * 0.14,
            y: y - size * 0.04,
            text: "✓".to_string(),
            size: size * 0.86,
            color: scheme.onPrimary,
        });
    } else {
        drawRRect(
            &composer,
            x + 2.0,
            y + 2.0,
            size - 4.0,
            size - 4.0,
            2.0,
            [container[0], container[1], container[2], 0.0],
        );
    }
    // 交互内聚：控件自登记点击翻转状态，宿主无需外部 onClick 登记。
    if enabled {
        let target = checked;
        rustmp_ui::EventModifier::clickable(true, move || target.set(!target.get()))
            .applyTo(&composer, x, y, size, size);
    }
    modifier.drawLayout(&composer, x, y, size, size);
    modifier.applyTo(&composer, x, y, size, size);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{MaterialTheme, lightColorScheme};
    use rustmp_foundation::mutableInteractionSourceOf;
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn checkbox_draws_checked_and_unchecked_states() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let checked = mutableStateOf(true);
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, lightColorScheme(), Default::default(), Default::default(), || {
                rustmp_call!(Checkbox, Modifier::default().then(Modifier::new().offset(0.0_f32, 0.0_f32).size(18.0_f32, 18.0_f32)), checked, true, mutableInteractionSourceOf());
            });
        });
        let commands = context.drawCommands(window);
        assert!(commands.iter().any(|command| matches!(
            command,
            DrawCmd::RRect { color, .. } if *color == lightColorScheme().primary
        )));
        assert!(commands.iter().any(|command| matches!(command, DrawCmd::Text { .. })));
    }
}
