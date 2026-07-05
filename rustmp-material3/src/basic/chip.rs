//! `Chip`：中性描边胶囊标签。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::theme::{currentColorScheme, currentTypography};
use super::common::drawChipPill;

/// 对齐 `Chip`：中性描边胶囊标签。
#[allow(non_snake_case)]
#[composable]
pub fn Chip(modifier: Modifier, label: String, leading: Option<String>) {
    let (x, y) = modifier.offsetValue();
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let fontSize = currentTypography().labelLarge.fontSize;
    drawChipPill(
        &composer,
        x,
        y,
        height,
        &label,
        leading.as_deref(),
        false,
        scheme.surfaceContainerLow,
        scheme.outlineVariant,
        scheme.onSurface,
        fontSize,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::common::{render, texts};
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn chip_draws_pill_and_label() {
        let commands = render(|| {
            rustmp_call!(Chip, Modifier::new().offset(0.0_f32, 0.0_f32).height(32.0_f32), "Tag".to_string(), Some("★".to_string()));
        });
        assert!(matches!(commands[0], DrawCmd::RRect { .. }));
        assert!(texts(&commands).iter().any(|t| t == "Tag"));
        assert!(texts(&commands).iter().any(|t| t == "★"));
    }
}
