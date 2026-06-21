//! `AssistChip`：带前导图标的轻量描边胶囊。

use rustmp_runtime::prelude::*;

use crate::theme::{currentColorScheme, currentTypography};
use super::common::drawChipPill;

/// 对齐 `AssistChip`：带前导图标、动作文案的轻量描边胶囊。
#[allow(non_snake_case)]
#[composable]
pub fn AssistChip(label: String, leading: String, x: f32, y: f32, height: f32) {
    let scheme = currentColorScheme();
    let fontSize = currentTypography().labelLarge.fontSize;
    drawChipPill(
        &composer,
        x,
        y,
        height,
        &label,
        Some(leading.as_str()),
        false,
        scheme.surface,
        scheme.outlineVariant,
        scheme.onSecondaryContainer,
        fontSize,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::common::{render, texts};

    #[test]
    fn assist_chip_has_leading_icon() {
        let commands = render(|| {
            rustmp_call!(AssistChip, "Export".to_string(), "↥".to_string(), 0.0_f32, 0.0_f32, 32.0_f32);
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "Export"));
        assert!(all.iter().any(|t| t == "↥"));
    }
}
