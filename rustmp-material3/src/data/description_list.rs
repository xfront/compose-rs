//! `DescriptionList`：键 / 值两列，行间细分隔线。

use rustmp_runtime::prelude::*;

use crate::common::{drawRRect, withAlpha};
use crate::theme::{currentColorScheme, currentTypography};

/// 对齐 `DescriptionList`：键 / 值两列，行间细分隔线。
#[allow(non_snake_case)]
#[composable]
pub fn DescriptionList(items: &[(String, String)], x: f32, y: f32, width: f32) {
    let scheme = currentColorScheme();
    let typography = currentTypography();
    let keyStyle = typography.labelLarge;
    let valueStyle = typography.bodyMedium;
    let keyWidth = (width * 0.4).min(160.0);
    let rowHeight = 40.0;
    for (index, (key, value)) in items.iter().enumerate() {
        let rowY = y + rowHeight * index as f32;
        composer.draw(DrawCmd::Text {
            x: x + 4.0,
            y: rowY + (rowHeight - keyStyle.fontSize) / 2.0,
            text: key.clone(),
            size: keyStyle.fontSize,
            color: scheme.onSurfaceVariant,
        });
        composer.draw(DrawCmd::Text {
            x: x + keyWidth,
            y: rowY + (rowHeight - valueStyle.fontSize) / 2.0,
            text: value.clone(),
            size: valueStyle.fontSize,
            color: scheme.onSurface,
        });
        if index + 1 < items.len() {
            drawRRect(&composer, x, rowY + rowHeight, width, 1.0, 0.0, withAlpha(scheme.outlineVariant, 0.6));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::common::{render, texts};

    #[test]
    fn description_list_pairs_key_and_value() {
        let items = vec![
            ("Email".to_string(), "a@b.c".to_string()),
            ("Role".to_string(), "Admin".to_string()),
        ];
        let commands = render(|| {
            rustmp_call!(DescriptionList, items.as_slice(), 0.0_f32, 0.0_f32, 300.0_f32);
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "Email"));
        assert!(all.iter().any(|t| t == "Admin"));
    }
}
