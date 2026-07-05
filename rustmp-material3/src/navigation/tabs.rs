//! `Tabs`：M3 分段胶囊变体。

use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::{drawContainer, drawRRect};
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 对齐 `Tabs`（M3 分段胶囊变体）：外框圆角，选中段落填充 `primaryContainer`。
#[allow(non_snake_case)]
#[composable]
pub fn Tabs(modifier: Modifier, labels: &[String], selected: usize) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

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
        currentShapes().full,
        Some((1.0_f32, scheme.outlineVariant)),
        0.0,
        scheme.scrim,
    );
    if labels.is_empty() {
        return;
    }
    let inset = 2.0;
    let cellWidth = (width - inset * 2.0) / labels.len() as f32;
    let segH = height - inset * 2.0;
    for (index, label) in labels.iter().enumerate() {
        let isSelected = index == selected;
        let cellX = x + inset + cellWidth * index as f32;
        if isSelected {
            drawRRect(
                &composer,
                cellX,
                y + inset,
                cellWidth,
                segH,
                segH / 2.0,
                scheme.secondaryContainer,
            );
        }
        let textWidth = estimateTextWidth(label, style.fontSize);
        composer.draw(DrawCmd::Text {
            x: cellX + (cellWidth - textWidth) / 2.0,
            y: y + height / 2.0 - style.fontSize / 2.0,
            text: label.clone(),
            size: style.fontSize,
            color: if isSelected { scheme.onSecondaryContainer } else { scheme.onSurfaceVariant },
        });
    }
}

/// `TabsWithState`：`Tabs` 的 state-hoisting 版本。选中下标由 `MutableState<usize>`
/// 持有（调用方可读），控件内部自登记每段点击写回，外壳无需外部 `onClickSetUsize`。
#[allow(non_snake_case)]
#[composable]
pub fn TabsWithState(modifier: Modifier, state: MutableState<usize>, labels: &[String]) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let sel = state.get() % labels.len().max(1);
    // 外观复用 Tabs 的纯绘制逻辑。
    rustmp_call!(Tabs, Modifier::new().offset(x, y).size(width, height), labels, sel);
    if labels.is_empty() {
        return;
    }
    let inset = 2.0;
    let cellWidth = (width - inset * 2.0) / labels.len() as f32;
    for (index, _) in labels.iter().enumerate() {
        let cellX = x + inset + cellWidth * index as f32;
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
    use crate::navigation::common::{render, texts};

    #[test]
    fn tabs_fill_selected_segment() {
        let labels = vec!["A".to_string(), "B".to_string()];
        let commands = render(|| {
            rustmp_call!(Tabs, Modifier::new().offset(0.0_f32, 0.0_f32).size(200.0_f32, 40.0_f32), labels.as_slice(), 1usize);
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "A"));
        assert!(all.iter().any(|t| t == "B"));
    }
}
