//! `RadioButton`：单选按钮。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::{drawRRect, pressedColor};
use crate::theme::currentColorScheme;
use super::common::enabledColor;

#[allow(non_snake_case)]
#[composable]
pub fn RadioButton(modifier: Modifier, selected: MutableState<bool>, enabled: bool, interactionSource: MutableInteractionSource) {
    let (x, y) = modifier.offsetValue();
    let size = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let value = selected.get();
    let outline = enabledColor(scheme.onSurfaceVariant, enabled, &scheme.onSurface);
    let active = enabledColor(scheme.primary, enabled, &scheme.onSurface);
    drawRRect(&composer, x, y, size, size, size / 2.0, outline);
    let inset = size * 0.22;
    let inner = size - inset * 2.0;
    drawRRect(
        &composer,
        x + inset,
        y + inset,
        inner,
        inner,
        inner / 2.0,
        [scheme.surface[0], scheme.surface[1], scheme.surface[2], 1.0],
    );
    if value {
        let dot = size * 0.4;
        let offset = (size - dot) / 2.0;
        drawRRect(
            &composer,
            x + offset,
            y + offset,
            dot,
            dot,
            dot / 2.0,
            pressedColor(active, &interactionSource),
        );
    }
    modifier.drawLayout(&composer, x, y, size, size);
    modifier.applyTo(&composer, x, y, size, size);
}

/// 单选组状态：对齐 KMP 里「一组 RadioButton 共享一个选中下标」的语义。
/// 由调用方 hoist（`remember` 持有），组内所有按钮的内部点击写同一 state，天然互斥。
#[derive(Clone, Copy, Debug)]
pub struct RadioGroupState {
    selected: MutableState<usize>,
}

impl RadioGroupState {
    pub fn new(selected: MutableState<usize>) -> Self {
        Self { selected }
    }

    pub fn selected(&self) -> usize {
        self.selected.get()
    }

    pub fn select(&self, index: usize) {
        self.selected.set(index);
    }
}

/// 单选组组合函数：内部渲染 N 个单选按钮并自登记点击（写 `RadioGroupState`，互斥），
/// 外壳无需逐个登记 `onClickRadioGroup`。
#[allow(non_snake_case)]
#[composable]
pub fn RadioGroup(modifier: Modifier, state: RadioGroupState, labels: &[String], gap: f32, enabled: bool, interactionSource: MutableInteractionSource) {
    let (x, y) = modifier.offsetValue();
    let size = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let selected = state.selected();
    for (index, label) in labels.iter().enumerate() {
        let cx = x + index as f32 * (size + gap);
        // 内联绘制单选按钮外观（避免为每项创建临时 MutableState）。
        let outline = enabledColor(scheme.onSurfaceVariant, enabled, &scheme.onSurface);
        let active = enabledColor(scheme.primary, enabled, &scheme.onSurface);
        drawRRect(&composer, cx, y, size, size, size / 2.0, outline);
        let inset = size * 0.22;
        let inner = size - inset * 2.0;
        drawRRect(
            &composer,
            cx + inset,
            y + inset,
            inner,
            inner,
            inner / 2.0,
            [scheme.surface[0], scheme.surface[1], scheme.surface[2], 1.0],
        );
        if selected == index {
            let dot = size * 0.4;
            let offset = (size - dot) / 2.0;
            drawRRect(
                &composer,
                cx + offset,
                y + offset,
                dot,
                dot,
                dot / 2.0,
                pressedColor(active, &interactionSource),
            );
        }
        composer.draw(DrawCmd::Text {
            x: cx + size + 4.0,
            y: y + 3.0,
            text: label.clone(),
            size: 12.5,
            color: scheme.onSurface,
        });
        if enabled {
            let s = state;
            let hitW = size + 4.0 + estimateTextWidthLocal(label, 12.5);
            rustmp_ui::EventModifier::clickable(true, move || s.select(index))
                .applyTo(&composer, cx, y, hitW, size);
        }
    }
}

fn estimateTextWidthLocal(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * 0.55
}
