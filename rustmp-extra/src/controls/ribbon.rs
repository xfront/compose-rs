//! Ribbon 的 state-hoisting 交互包装：复用 material3 的布局 / 绘制，
//! 在控件内部自登记 Tab / 命令 / launcher / 折叠箭头交互。

use rustmp_ui::Modifier;
use std::rc::Rc;

use rustmp_material3::ribbon::{
    ribbonLayout, Ribbon, RibbonCommandId, RibbonHitKind, RibbonModel, RIBBON_TAB_H,
};
use rustmp_runtime::prelude::*;
use rustmp_ui::EventModifier;

/// Ribbon 状态：当前 Tab 与折叠态由调用方 hoist，跨重组稳定。
#[derive(Clone, Copy, Debug)]
pub struct RibbonState {
    selected_tab: MutableState<usize>,
    collapsed: MutableState<bool>,
}

impl RibbonState {
    pub fn new(selected_tab: MutableState<usize>, collapsed: MutableState<bool>) -> Self {
        Self { selected_tab, collapsed }
    }

    pub fn from_states(selected_tab: MutableState<usize>, collapsed: MutableState<bool>) -> Self {
        Self::new(selected_tab, collapsed)
    }

    pub fn selected_tab(&self) -> usize {
        self.selected_tab.get()
    }

    pub fn collapsed(&self) -> bool {
        self.collapsed.get()
    }

    pub fn select_tab(&self, index: usize) {
        self.selected_tab.set(index);
        self.collapsed.set(false);
    }

    pub fn toggle_collapsed(&self) {
        self.collapsed.set(!self.collapsed.get());
    }
}

/// 模型驱动的功能区控件：内部完成命中登记，调用方只接收命令回调。
#[allow(non_snake_case)]
#[composable]
pub fn RibbonWithState(modifier: Modifier, state: RibbonState, model: RibbonModel, on_command: Rc<dyn Fn(RibbonCommandId)>) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let selected = state.selected_tab();
    let collapsed = state.collapsed();
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let layout_height = if collapsed { RIBBON_TAB_H.min(height) } else { height };
    let layout = ribbonLayout(x, y, width, layout_height, &model, selected, collapsed);

    for visual in &layout.tabs {
        let RibbonHitKind::Tab(index) = visual.hit.kind else { continue };
        let hit = visual.hit;
        if !hit.enabled {
            continue;
        }
        let target = state;
        EventModifier::clickable(true, move || target.select_tab(index))
            .applyTo(&composer, hit.x, hit.y, hit.width, hit.height);
    }
    for visual in &layout.items {
        let RibbonHitKind::Item(command) = visual.hit.kind else { continue };
        let hit = visual.hit;
        if !hit.enabled {
            continue;
        }
        let action = on_command.clone();
        EventModifier::clickable(true, move || action(command))
            .applyTo(&composer, hit.x, hit.y, hit.width, hit.height);
    }
    for group in &layout.groups {
        let Some(hit) = group.launcher else { continue };
        let RibbonHitKind::Launcher(command) = hit.kind else { continue };
        if !hit.enabled {
            continue;
        }
        let action = on_command.clone();
        EventModifier::clickable(true, move || action(command))
            .applyTo(&composer, hit.x, hit.y, hit.width, hit.height);
    }
    if let Some(hit) = layout.collapseHit {
        let target = state;
        EventModifier::clickable(true, move || target.toggle_collapsed())
            .applyTo(&composer, hit.x, hit.y, hit.width, hit.height);
    }

    rustmp_call!(Ribbon, Modifier::new().offset(x, y).size(width, height), model, selected, collapsed);
}
