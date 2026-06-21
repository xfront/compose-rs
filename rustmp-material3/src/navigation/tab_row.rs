//! `TabRow`：等宽标签 + 选中项底部下划线。

use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::{drawContainer, drawRRect};
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 对齐 `TabRow`：等宽标签 + 选中项底部下划线指示。
#[allow(non_snake_case)]
#[composable]
pub fn TabRow(titles: &[String], selected: usize, x: f32, y: f32, width: f32, height: f32) {
    let scheme = currentColorScheme();
    let typography = currentTypography();
    let style = typography.labelLarge;
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        scheme.surface,
        currentShapes().extraSmall,
        None,
        0.0,
        scheme.scrim,
    );
    if titles.is_empty() {
        return;
    }
    let cellWidth = width / titles.len() as f32;
    for (index, title) in titles.iter().enumerate() {
        let isSelected = index == selected;
        let cellX = x + cellWidth * index as f32;
        let textWidth = estimateTextWidth(title, style.fontSize);
        composer.draw(DrawCmd::Text {
            x: cellX + (cellWidth - textWidth) / 2.0,
            y: y + (height - style.fontSize) / 2.0,
            text: title.clone(),
            size: style.fontSize,
            color: if isSelected { scheme.onSurface } else { scheme.onSurfaceVariant },
        });
        if isSelected {
            drawRRect(
                &composer,
                cellX + cellWidth * 0.25,
                y + height - 3.0,
                cellWidth * 0.5,
                3.0,
                1.5,
                scheme.primary,
            );
        }
    }
}

/// `TabRowWithState`：`TabRow` 的 state-hoisting 版本，内部自登记每项点击写回。
#[allow(non_snake_case)]
#[composable]
pub fn TabRowWithState(
    state: MutableState<usize>,
    titles: &[String],
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    modifier: Modifier,
) {
    let composer = currentComposer();
    let sel = state.get() % titles.len().max(1);
    rustmp_call!(TabRow, titles, sel, x, y, width, height);
    if titles.is_empty() {
        return;
    }
    let cellWidth = width / titles.len() as f32;
    for (index, _) in titles.iter().enumerate() {
        let cellX = x + cellWidth * index as f32;
        let target = state;
        rustmp_ui::EventModifier::clickable(true, move || target.set(index))
            .applyTo(&composer, cellX, y, cellWidth, height);
    }
    modifier.drawLayout(&composer, x, y, width, height);
    modifier.applyTo(&composer, x, y, width, height);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::common::render;
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn tab_row_draws_underline_for_selected() {
        let titles = vec!["One".to_string(), "Two".to_string()];
        let commands = render(|| {
            rustmp_call!(TabRow, titles.as_slice(), 0usize, 0.0_f32, 0.0_f32, 200.0_f32, 48.0_f32);
        });
        // 下划线为高度 3 的圆角矩形。
        assert!(commands.iter().any(|c| matches!(c, DrawCmd::RRect { height, .. } if *height == 3.0)));
    }
}
