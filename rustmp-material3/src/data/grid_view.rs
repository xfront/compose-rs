//! `GridView`：等宽网格，选中单元高亮 + 居中文本。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 对齐 `GridView`：等宽网格，`cols` 列，选中单元高亮 + 居中文本。
#[allow(non_snake_case)]
#[composable]
pub fn GridView(modifier: Modifier, items: &[String], cols: usize, selected: usize, cellSize: f32) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let typography = currentTypography();
    if cols == 0 || items.is_empty() {
        return;
    }
    let style = typography.labelLarge;
    let gap = 8.0;
    let cellWidth = (width - gap * (cols - 1) as f32) / cols as f32;
    for (index, item) in items.iter().enumerate() {
        let col = index % cols;
        let row = index / cols;
        let cellX = x + (cellWidth + gap) * col as f32;
        let cellY = y + (cellSize + gap) * row as f32;
        let isSelected = index == selected;
        drawRRect(
            &composer,
            cellX,
            cellY,
            cellWidth,
            cellSize,
            currentShapes().small.radius(cellWidth, cellSize),
            if isSelected { scheme.secondaryContainer } else { scheme.surfaceContainer },
        );
        let textWidth = estimateTextWidth(item, style.fontSize);
        composer.draw(DrawCmd::Text {
            x: cellX + (cellWidth - textWidth) / 2.0,
            y: cellY + (cellSize - style.fontSize) / 2.0,
            text: item.clone(),
            size: style.fontSize,
            color: if isSelected { scheme.onSecondaryContainer } else { scheme.onSurface },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::common::render;
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn grid_view_lays_out_cells() {
        let items = vec!["1".to_string(), "2".to_string(), "3".to_string(), "4".to_string()];
        let commands = render(|| {
            rustmp_call!(GridView, Modifier::new().offset(0.0_f32, 0.0_f32).width(200.0_f32), items.as_slice(), 2usize, 3usize, 80.0_f32);
        });
        assert_eq!(commands.iter().filter(|c| matches!(c, DrawCmd::RRect { .. })).count(), 4);
    }
}
