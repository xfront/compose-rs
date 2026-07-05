//! `Stepper`：横向步骤圆 + 连接线。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentTypography};
use super::common::drawGlyph;

/// 对齐 `Stepper`：横向步骤圆 + 连接线，`current` 之前的步骤标为完成。
#[allow(non_snake_case)]
#[composable]
pub fn Stepper(modifier: Modifier, steps: &[String], current: usize) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let typography = currentTypography();
    if steps.is_empty() {
        return;
    }
    let labelStyle = typography.labelSmall;
    let diameter = 28.0;
    let centerY = y + diameter / 2.0;
    let step = if steps.len() > 1 { width / (steps.len() - 1) as f32 } else { 0.0 };
    for (index, label) in steps.iter().enumerate() {
        let cx = x + step * index as f32;
        let done = index < current;
        let active = index == current;
        let circle = if done || active { scheme.primary } else { scheme.surfaceContainerHighest };
        drawRRect(&composer, cx - diameter / 2.0, centerY - diameter / 2.0, diameter, diameter, diameter / 2.0, circle);
        let glyph = if done { "✓".to_string() } else { (index + 1).to_string() };
        drawGlyph(
            &composer,
            cx,
            centerY,
            &glyph,
            labelStyle.fontSize,
            if done || active { scheme.onPrimary } else { scheme.onSurfaceVariant },
        );
        // 连接线（除末项）。
        if index + 1 < steps.len() {
            let lineX = cx + diameter / 2.0;
            let lineW = step - diameter;
            drawRRect(
                &composer,
                lineX,
                centerY - 1.0,
                lineW,
                2.0,
                1.0,
                if index < current { scheme.primary } else { scheme.outlineVariant },
            );
        }
        let textWidth = estimateTextWidth(label, labelStyle.fontSize);
        composer.draw(DrawCmd::Text {
            x: cx - textWidth / 2.0,
            y: centerY + diameter / 2.0 + 6.0,
            text: label.clone(),
            size: labelStyle.fontSize,
            color: if active { scheme.onSurface } else { scheme.onSurfaceVariant },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::common::{render, texts};

    #[test]
    fn stepper_marks_completed_step_with_check() {
        let steps = vec!["Cart".to_string(), "Ship".to_string(), "Done".to_string()];
        let commands = render(|| {
            rustmp_call!(Stepper, Modifier::new().offset(0.0_f32, 0.0_f32).width(300.0_f32), steps.as_slice(), 2usize);
        });
        let all = texts(&commands);
        // 前两步完成 → 两个 ✓。
        assert_eq!(all.iter().filter(|t| *t == "✓").count(), 2);
        assert!(all.iter().any(|t| t == "Done"));
    }
}
