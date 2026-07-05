//! `BarChart`：竖直柱形图（基线在底部）。与通用 `Chart` 同属 `charts` 层，
//! 是 compose-rs `widgets/data.rs` 中独立 BarChart 的轻量版本。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentTypography};

/// 对齐 `BarChart`：竖直柱形图，基线在底部；`labels` 可选，逐柱居中。
#[allow(non_snake_case)]
#[composable]
pub fn BarChart(modifier: Modifier, values: &[f32], labels: &[String]) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let typography = currentTypography();
    if values.is_empty() {
        return;
    }
    let axisColor = scheme.outlineVariant;
    let barColor = scheme.primary;
    let labelStyle = typography.labelSmall;
    let labelBand = if labels.is_empty() { 0.0 } else { labelStyle.fontSize + 6.0 };
    let plotHeight = (height - labelBand).max(1.0);
    let baselineY = y + plotHeight;

    let n = values.len();
    let slot = width / n as f32;
    let gap = slot * 0.25;
    let barWidth = (slot - gap).max(1.0);
    let maxValue = values.iter().cloned().fold(f32::MIN, f32::max).max(1.0);

    for (index, value) in values.iter().enumerate() {
        let barHeight = plotHeight * (value / maxValue).clamp(0.0, 1.0);
        let barX = x + slot * index as f32 + gap / 2.0;
        drawRRect(
            &composer,
            barX,
            baselineY - barHeight,
            barWidth,
            barHeight.max(1.0),
            (barWidth / 2.0).min(4.0),
            barColor,
        );
        if let Some(label) = labels.get(index) {
            let textWidth = estimateTextWidth(label, labelStyle.fontSize);
            composer.draw(DrawCmd::Text {
                x: barX + barWidth / 2.0 - textWidth / 2.0,
                y: baselineY + 4.0,
                text: label.clone(),
                size: labelStyle.fontSize,
                color: scheme.onSurfaceVariant,
            });
        }
    }
    // 基线。
    drawRRect(&composer, x, baselineY, width, 1.0, 0.0, axisColor);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::render;
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn bar_chart_draws_bars_and_baseline() {
        let values = vec![1.0_f32, 3.0, 2.0];
        let labels = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let commands = render(|| {
            rustmp_call!(BarChart, Modifier::new().offset(0.0_f32, 0.0_f32).size(200.0_f32, 120.0_f32), values.as_slice(), labels.as_slice());
        });
        // 3 柱 + 基线，柱高随值递增。
        let rects: Vec<f32> = commands
            .iter()
            .filter_map(|c| match c {
                DrawCmd::RRect { height, radius, .. } if *radius > 0.0 => Some(*height),
                _ => None,
            })
            .collect();
        assert_eq!(rects.len(), 3);
        assert!(rects[1] > rects[0]);
    }
}
