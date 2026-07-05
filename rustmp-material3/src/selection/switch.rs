//! `Switch`：开关。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::{drawRRect, pressedColor};
use crate::theme::currentColorScheme;
use super::common::enabledColor;

#[allow(non_snake_case)]
#[composable]
pub fn Switch(modifier: Modifier, checked: MutableState<bool>, enabled: bool, interactionSource: MutableInteractionSource) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let value = checked.get();
    let track = if value { scheme.primary } else { scheme.surfaceVariant };
    let track = enabledColor(track, enabled, &scheme.onSurface);
    let thumb = if value { scheme.onPrimary } else { scheme.outline };
    drawRRect(&composer, x, y, width, height, height / 2.0, track);

    let thumbSize = height * 0.75;
    let offset = if value {
        width - thumbSize - height * 0.125
    } else {
        height * 0.125
    };
    drawRRect(
        &composer,
        x + offset,
        y + (height - thumbSize) / 2.0,
        thumbSize,
        thumbSize,
        thumbSize / 2.0,
        pressedColor(thumb, &interactionSource),
    );
    // 交互内聚：控件自登记点击翻转状态。
    if enabled {
        let target = checked;
        rustmp_ui::EventModifier::clickable(true, move || target.set(!target.get()))
            .applyTo(&composer, x, y, width, height);
    }
    modifier.drawLayout(&composer, x, y, width, height);
    modifier.applyTo(&composer, x, y, width, height);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{MaterialTheme, lightColorScheme};
    use rustmp_foundation::mutableInteractionSourceOf;
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn switch_draws_track_and_thumb() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let checked = mutableStateOf(true);
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, lightColorScheme(), Default::default(), Default::default(), || {
                rustmp_call!(Switch, Modifier::default().then(Modifier::new().offset(0.0_f32, 0.0_f32).size(52.0_f32, 32.0_f32)), checked, true, mutableInteractionSourceOf());
            });
        });
        let commands = context.drawCommands(window);
        assert!(commands.iter().any(|command| matches!(
            command,
            DrawCmd::RRect { width, .. } if *width == 52.0
        )));
        assert_eq!(commands.len(), 2);
    }
}
