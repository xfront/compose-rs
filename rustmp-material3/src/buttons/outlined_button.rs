//! `OutlinedButton`：描边按钮。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::theme::{currentColorScheme, currentShapes, currentTypography};
use super::common::{ButtonDefaults, composeLabelButton};

#[allow(non_snake_case)]
#[composable]
pub fn OutlinedButton(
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
        ButtonDefaults::outlinedColors(&scheme),
        shape,
        style,
        enabled,
        true,
        0.0,
        &interactionSource,
    );
    modifier.drawLayout(&composer, x, y, width, height);
    modifier.applyTo(&composer, x, y, width, height);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{MaterialTheme, lightColorScheme};
    use rustmp_foundation::mutableInteractionSourceOf;
    use rustmp_runtime::prelude::DrawCmd;
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn outlined_button_draws_border_and_inner_fill() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, lightColorScheme(), Default::default(), Default::default(), || {
                rustmp_call!(
                    OutlinedButton,
                    0.0_f32,
                    0.0_f32,
                    80.0_f32,
                    40.0_f32,
                    "Cancel".to_string(),
                    true,
                    mutableInteractionSourceOf(),
                Modifier::default(),
                );
            });
        });
        let commands = context.drawCommands(window);
        assert_eq!(commands.len(), 3);
        assert_eq!(
            commands[0],
            DrawCmd::RRect {
                x: 0.0,
                y: 0.0,
                width: 80.0,
                height: 40.0,
                radius: 20.0,
                color: lightColorScheme().outline,
            }
        );
    }
}
