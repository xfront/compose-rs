//! `FilledButton`：主色填充按钮。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::theme::{currentColorScheme, currentShapes, currentTypography};
use super::common::{ButtonDefaults, composeLabelButton};

#[allow(non_snake_case)]
#[composable]
pub fn FilledButton(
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
    let shape = currentShapes().full;
    let style = currentTypography().labelLarge;
    composeLabelButton(
        &composer,
        x,
        y,
        width,
        height,
        label,
        ButtonDefaults::filledColors(&scheme),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::withAlpha;
    use crate::theme::{MaterialTheme, lightColorScheme};
    use rustmp_foundation::mutableInteractionSourceOf;
    use rustmp_runtime::prelude::DrawCmd;
    use rustmp_runtime::runtime::ComposeContext;

    fn render<F: FnOnce()>(content: F) -> Vec<DrawCmd> {
        let context = ComposeContext::new();
        let window = context.createWindow();
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, lightColorScheme(), Default::default(), Default::default(), content);
        });
        context.drawCommands(window)
    }

    #[test]
    fn filled_button_uses_primary_and_label_style() {
        let commands = render(|| {
            rustmp_call!(
                FilledButton,
                0.0_f32,
                0.0_f32,
                80.0_f32,
                40.0_f32,
                "OK".to_string(),
                true,
                mutableInteractionSourceOf(),
            Modifier::default(),
            );
        });
        assert!(matches!(
            commands[0],
            DrawCmd::RRect { color, .. } if color == lightColorScheme().primary
        ));
        assert!(matches!(
            commands[1],
            DrawCmd::Text { size, color, .. } if size == 14.0 && color == lightColorScheme().onPrimary
        ));
    }

    #[test]
    fn disabled_button_uses_disabled_colors() {
        let commands = render(|| {
            rustmp_call!(
                FilledButton,
                0.0_f32,
                0.0_f32,
                80.0_f32,
                40.0_f32,
                "No".to_string(),
                false,
                mutableInteractionSourceOf(),
            Modifier::default(),
            );
        });
        let scheme = lightColorScheme();
        assert!(commands.iter().any(|command| matches!(
            command,
            DrawCmd::RRect { color, .. } if *color == withAlpha(scheme.onSurface, 0.12)
        )));
    }
}
