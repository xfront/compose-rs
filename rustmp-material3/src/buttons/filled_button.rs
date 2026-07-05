//! `FilledButton`：主色填充按钮。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::theme::{currentColorScheme, currentShapes, currentTypography};
use super::common::{ButtonDefaults, composeLabelButton};

#[allow(non_snake_case)]
#[composable]
pub fn FilledButton(modifier: Modifier, label: String, enabled: bool, interactionSource: MutableInteractionSource) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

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
            rustmp_call!(FilledButton, Modifier::default().then(Modifier::new().offset(0.0_f32, 0.0_f32).size(80.0_f32, 40.0_f32)), "OK".to_string(), true, mutableInteractionSourceOf());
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
            rustmp_call!(FilledButton, Modifier::default().then(Modifier::new().offset(0.0_f32, 0.0_f32).size(80.0_f32, 40.0_f32)), "No".to_string(), false, mutableInteractionSourceOf());
        });
        let scheme = lightColorScheme();
        assert!(commands.iter().any(|command| matches!(
            command,
            DrawCmd::RRect { color, .. } if *color == withAlpha(scheme.onSurface, 0.12)
        )));
    }

    #[test]
    fn cjk_label_is_centered_by_real_font_metrics() {
        use rustmp_runtime::prelude::{measureText, TextMetrics};
        use std::rc::Rc;

        // 注册每字符固定 14px 的测量器，模拟中文全角宽度（不再按 0.55 低估）。
        rustmp_runtime::prelude::provideTextMeasurer(Rc::new(|text: &str, size: f32| {
            let n = text.chars().count();
            TextMetrics {
                width: (n as f32) * size,
                height: size * 1.2,
                offsets: (0..=n).map(|i| (i as f32) * size).collect(),
            }
        }));
        let commands = render(|| {
            rustmp_call!(
                FilledButton,
                Modifier::default().then(Modifier::new().offset(0.0_f32, 0.0_f32).size(160.0_f32, 30.0_f32)),
                "开始缓动".to_string(),
                true,
                mutableInteractionSourceOf()
            );
        });
        let metrics = measureText("开始缓动", 14.0);
        rustmp_runtime::prelude::resetTextMeasurer();
        assert!(matches!(
            commands[1],
            DrawCmd::Text { x, y, .. }
                if (x - (160.0 - metrics.width) / 2.0).abs() < 0.01
                    && (y - (30.0 - metrics.height) / 2.0).abs() < 0.01
        ));
    }
}
