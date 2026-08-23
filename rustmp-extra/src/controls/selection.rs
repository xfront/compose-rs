//! 选择类额外控件：ButtonGroup / ComboBox / Rating。
//!
//! 控件读取传入的 `MutableState`，并在内部用 `EventModifier` 自登记点击，
//! story 侧不再为每个按钮/选项手写命中与状态写入。

use rustmp_ui::Modifier;
use rustmp_material3::theme::currentColorScheme;
use rustmp_runtime::prelude::*;
use rustmp_ui::EventModifier;

use super::common::Paint;

/// 分段单选按钮组：共享一个选中下标，点击候选段即写回状态。
#[allow(non_snake_case)]
#[composable]
pub fn ButtonGroup(modifier: Modifier, selected: MutableState<usize>, labels: &[String]) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let count = labels.len().max(1);
    let current = selected.get().min(labels.len().saturating_sub(1));
    let segment = (width - 40.0) / count as f32;
    for (index, label) in labels.iter().enumerate() {
        let bx = x + 16.0 + index as f32 * segment;
        let bw = segment - 4.0;
        Paint::rrect(
            &composer,
            bx,
            y,
            bw,
            height,
            8.0,
            if index == current { scheme.primaryContainer } else { scheme.surfaceContainerHigh },
        );
        Paint::centered_text(
            &composer,
            bx + bw * 0.5,
            y + (height - 13.0) * 0.5,
            label.clone(),
            13.0,
            scheme.onSurface,
        );
        let target = selected;
        EventModifier::clickable(true, move || target.set(index))
            .applyTo(&composer, bx, y - 4.0, bw, height + 8.0);
    }
}

/// ComboBox 状态：下拉展开态与当前选项下标（状态提升，跨重组存活）。
#[derive(Clone, Copy, Debug)]
pub struct ComboBoxState {
    selected: MutableState<usize>,
    expanded: MutableState<bool>,
}

impl ComboBoxState {
    pub fn new(selected: MutableState<usize>, expanded: MutableState<bool>) -> Self {
        Self { selected, expanded }
    }

    pub fn from_states(selected: MutableState<usize>, expanded: MutableState<bool>) -> Self {
        Self::new(selected, expanded)
    }

    pub fn selected(&self) -> usize {
        self.selected.get()
    }

    pub fn expanded(&self) -> bool {
        self.expanded.get()
    }

    pub fn toggle(&self) {
        let next = !self.expanded.get();
        self.expanded.set(next);
    }

    pub fn select(&self, index: usize) {
        self.selected.set(index);
        self.expanded.set(false);
    }
}

/// 下拉选择器：控件内部绘制字段、候选项，并自登记展开 / 选择交互。
#[allow(non_snake_case)]
#[composable]
pub fn ComboBox(modifier: Modifier, state: ComboBoxState, options: &[String]) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let current = state.selected().min(options.len().saturating_sub(1));

    Paint::rrect(&composer, x, y, width, 44.0, 8.0, scheme.surfaceContainerHigh);
    if let Some(label) = options.get(current) {
        Paint::text(&composer, x + 12.0, y + 14.0, label.clone(), 13.0, scheme.onSurface);
    }
    Paint::text(&composer, x + width - 22.0, y + 12.0, "▾", 13.0, scheme.onSurfaceVariant);
    let field = state;
    EventModifier::clickable(true, move || field.toggle())
        .applyTo(&composer, x, y - 4.0, width, 52.0);

    if !state.expanded() {
        return;
    }
    for (index, option) in options.iter().enumerate() {
        let rowY = y + 52.0 + index as f32 * 26.0;
        Paint::rrect(
            &composer,
            x,
            rowY,
            width,
            24.0,
            4.0,
            if index == current { scheme.secondaryContainer } else { scheme.surfaceContainerLow },
        );
        Paint::text(&composer, x + 12.0, rowY + 6.0, option.clone(), 12.5, scheme.onSurface);
        let target = state;
        EventModifier::clickable(true, move || target.select(index))
            .applyTo(&composer, x, rowY - 2.0, width, 26.0);
    }
}

/// 五星评分：点击第 N 颗星写入评分值，内部自登记每颗星的点击。
#[allow(non_snake_case)]
#[composable]
pub fn Rating(modifier: Modifier, value: MutableState<usize>) {
    let (x, y) = modifier.offsetValue();

    let scheme = currentColorScheme();
    let current = value.get().clamp(0, 5);
    for index in 0..5 {
        let starX = x + 24.0 + index as f32 * 56.0;
        Paint::centered_text(
            &composer,
            starX + 16.0,
            y + 56.0,
            if index < current { "★" } else { "☆" },
            30.0,
            scheme.primary,
        );
        let target = value;
        EventModifier::clickable(true, move || target.set(index + 1))
            .applyTo(&composer, starX, y + 48.0, 44.0, 48.0);
    }
    Paint::text(
        &composer,
        x + 24.0,
        y + 116.0,
        format!("{current} / 5"),
        12.5,
        scheme.onSurfaceVariant,
    );
}
