//! `LinearProgressIndicator`：轨道 + 已完成比例条。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::theme::currentColorScheme;
use super::common::ProgressIndicatorDefaults;

#[allow(non_snake_case)]
#[composable]
pub fn LinearProgressIndicator(modifier: Modifier, progress: Option<f32>) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let height = ProgressIndicatorDefaults::TRACK_HEIGHT;
    drawRRect(
        &composer,
        x,
        y,
        width,
        height,
        0.0,
        ProgressIndicatorDefaults::containerColor(&scheme.primary),
    );
    let fraction = progress.unwrap_or(1.0).clamp(0.0, 1.0);
    if fraction > 0.0 {
        drawRRect(
            &composer,
            x,
            y,
            width * fraction,
            height,
            0.0,
            ProgressIndicatorDefaults::indicatorColor(&scheme.primary),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{MaterialTheme, lightColorScheme};
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn linear_progress_draws_track_and_fixed_fraction() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, lightColorScheme(), Default::default(), Default::default(), || {
                rustmp_call!(LinearProgressIndicator, Modifier::new().offset(0.0_f32, 0.0_f32).width(100.0_f32), Some(0.25_f32));
            });
        });
        let commands = context.drawCommands(window);
        assert_eq!(commands.len(), 2);
        assert!(matches!(commands[1], DrawCmd::Rect { width, .. } if (width - 25.0).abs() < 0.001));
    }
}
