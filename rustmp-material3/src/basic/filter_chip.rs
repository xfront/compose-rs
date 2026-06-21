//! `FilterChip`：可选中胶囊标签。

use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::theme::{currentColorScheme, currentTypography};
use super::common::drawChipPill;

/// 对齐 `FilterChip`：可选中胶囊，选中态填充 `secondaryContainer` 并带 `✓` 前导图标。
#[allow(non_snake_case)]
#[composable]
pub fn FilterChip(label: String, checked: bool, x: f32, y: f32, height: f32) {
    let scheme = currentColorScheme();
    let fontSize = currentTypography().labelLarge.fontSize;
    if checked {
        drawChipPill(
            &composer,
            x,
            y,
            height,
            &label,
            Some("✓"),
            true,
            scheme.secondaryContainer,
            scheme.outline,
            scheme.onSecondaryContainer,
            fontSize,
        );
    } else {
        drawChipPill(
            &composer,
            x,
            y,
            height,
            &label,
            None,
            false,
            scheme.surface,
            scheme.outline,
            scheme.onSurface,
            fontSize,
        );
    }
}

/// `FilterChipWithState`：`FilterChip` 的 state-hoisting 版本，内部自登记点击翻转选中态。
#[allow(non_snake_case)]
#[composable]
pub fn FilterChipWithState(
    state: MutableState<bool>,
    label: String,
    x: f32,
    y: f32,
    height: f32,
    width: f32,
    modifier: Modifier,
) {
    let composer = currentComposer();
    let checked = state.get();
    let scheme = currentColorScheme();
    let fontSize = currentTypography().labelLarge.fontSize;
    if checked {
        drawChipPill(&composer, x, y, height, &label, Some("✓"), true,
            scheme.secondaryContainer, scheme.outline, scheme.onSecondaryContainer, fontSize);
    } else {
        drawChipPill(&composer, x, y, height, &label, None, false,
            scheme.surface, scheme.outline, scheme.onSurface, fontSize);
    }
    let target = state;
    rustmp_ui::EventModifier::clickable(true, move || target.set(!target.get()))
        .applyTo(&composer, x, y, width.max(height), height);
    modifier.drawLayout(&composer, x, y, width.max(height), height);
    modifier.applyTo(&composer, x, y, width.max(height), height);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::common::{render, texts};

    #[test]
    fn filter_chip_checked_adds_check_glyph() {
        let checked = render(|| {
            rustmp_call!(FilterChip, "On".to_string(), true, 0.0_f32, 0.0_f32, 32.0_f32);
        });
        assert!(texts(&checked).iter().any(|t| t == "✓"));

        let unchecked = render(|| {
            rustmp_call!(FilterChip, "Off".to_string(), false, 0.0_f32, 0.0_f32, 32.0_f32);
        });
        assert!(!texts(&unchecked).iter().any(|t| t == "✓"));
    }
}
