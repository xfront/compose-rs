//! `DataTable`：表头 + 数据行，分隔线用细矩形近似。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::{drawContainer, drawRRect};
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 表格单行高度。
const TABLE_ROW_HEIGHT: f32 = 48.0;

/// 对齐 `DataTable`：表头 + 数据行，分隔线用细矩形近似。
#[allow(non_snake_case)]
#[composable]
pub fn DataTable(modifier: Modifier, columns: &[String], rows: &[Vec<String>], columnWidth: f32) {
    let (x, y) = modifier.offsetValue();

    let scheme = currentColorScheme();
    let typography = currentTypography();
    if columns.is_empty() {
        return;
    }
    let headerStyle = typography.titleSmall;
    let cellStyle = typography.bodyMedium;
    let totalWidth = columnWidth * columns.len() as f32;
    let rowCount = rows.len();
    let height = TABLE_ROW_HEIGHT * (rowCount + 1) as f32;
    drawContainer(
        &composer,
        x,
        y,
        totalWidth,
        height,
        scheme.surface,
        currentShapes().extraSmall,
        Some((1.0_f32, scheme.outlineVariant)),
        0.0,
        scheme.scrim,
    );

    for (col, title) in columns.iter().enumerate() {
        composer.draw(DrawCmd::Text {
            x: x + columnWidth * col as f32 + 16.0,
            y: y + (TABLE_ROW_HEIGHT - headerStyle.fontSize) / 2.0,
            text: title.clone(),
            size: headerStyle.fontSize,
            color: scheme.onSurfaceVariant,
        });
    }
    // 表头下分隔线。
    drawRRect(
        &composer,
        x,
        y + TABLE_ROW_HEIGHT,
        totalWidth,
        1.0,
        0.0,
        scheme.outlineVariant,
    );
    for (r, row) in rows.iter().enumerate() {
        let rowY = y + TABLE_ROW_HEIGHT * (r + 1) as f32;
        for (col, cell) in row.iter().enumerate().take(columns.len()) {
            composer.draw(DrawCmd::Text {
                x: x + columnWidth * col as f32 + 16.0,
                y: rowY + (TABLE_ROW_HEIGHT - cellStyle.fontSize) / 2.0,
                text: cell.clone(),
                size: cellStyle.fontSize,
                color: scheme.onSurface,
            });
        }
        if r + 1 < rowCount {
            drawRRect(&composer, x, rowY + TABLE_ROW_HEIGHT, totalWidth, 1.0, 0.0, scheme.outlineVariant);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::common::{render, texts};
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn data_table_has_header_and_divider() {
        let columns = vec!["Name".to_string(), "Age".to_string()];
        let rows = vec![vec!["Ann".to_string(), "30".to_string()]];
        let commands = render(|| {
            rustmp_call!(DataTable, Modifier::new().offset(0.0_f32, 0.0_f32), columns.as_slice(), rows.as_slice(), 120.0_f32);
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "Name"));
        assert!(all.iter().any(|t| t == "Ann"));
        // 表头分隔线（height==1）。
        assert!(commands
            .iter()
            .any(|c| matches!(c, DrawCmd::Rect { height, .. } | DrawCmd::RRect { height, .. } if *height == 1.0)));
    }
}
