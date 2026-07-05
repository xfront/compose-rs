//! `StatusDot`：小圆点 + 可选标签。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::theme::{Color, currentColorScheme, currentTypography};

/// 对齐 `StatusDot`：小圆点 + 可选标签。
#[allow(non_snake_case)]
#[composable]
pub fn StatusDot(modifier: Modifier, dot: Color, label: Option<String>) {
    let (x, y) = modifier.offsetValue();

    let scheme = currentColorScheme();
    let style = currentTypography().labelMedium;
    let diameter = 10.0;
    let centerY = y + style.fontSize / 2.0;
    drawRRect(&composer, x, centerY - diameter / 2.0, diameter, diameter, diameter / 2.0, dot);
    if let Some(label) = label {
        composer.draw(DrawCmd::Text {
            x: x + diameter + 8.0,
            y,
            text: label,
            size: style.fontSize,
            color: scheme.onSurfaceVariant,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::common::{render, texts};
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn status_dot_renders_label() {
        let commands = render(|| {
            rustmp_call!(StatusDot, Modifier::new().offset(0.0_f32, 0.0_f32), [0.0, 1.0, 0.0, 1.0], Some("Online".to_string()));
        });
        assert!(matches!(commands[0], DrawCmd::RRect { .. }));
        assert!(texts(&commands).iter().any(|t| t == "Online"));
    }
}
