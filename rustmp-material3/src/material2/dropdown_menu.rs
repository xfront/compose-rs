//! M2 `DropdownMenu` / `DropdownMenuItem` / `MenuDefaults`（M3 版形态不同，本项目尚未实现）。
//! 配色 / 排版 / 形状全部取 material3 主题。

use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::drawContainer;
use crate::theme::{currentColorScheme, currentShapes, currentTypography, Color, ColorScheme};

/// 对齐 `MenuDefaults`。
pub struct MenuDefaults;

impl MenuDefaults {
    pub const DROPDOWN_MENU_ITEM_CONTENT_PADDING: f32 = 16.0;
    pub const MENU_ELEVATION: f32 = 8.0;

    pub fn containerColor(scheme: &ColorScheme) -> Color {
        scheme.surfaceContainer
    }

    pub fn contentColor(scheme: &ColorScheme) -> Color {
        scheme.onSurface
    }
}

/// 对齐 `DropdownMenuItem`：水平内边距 + 单行标签，禁用态用 M3 的 0.38 alpha。
#[allow(non_snake_case)]
#[composable]
pub fn DropdownMenuItem(modifier: Modifier, label: String, enabled: bool) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let style = currentTypography().labelLarge;
    let color = if enabled {
        MenuDefaults::contentColor(&scheme)
    } else {
        crate::theme::withAlpha(scheme.onSurface, 0.38)
    };
    composer.draw(DrawCmd::Text {
        x: x + MenuDefaults::DROPDOWN_MENU_ITEM_CONTENT_PADDING,
        y: y + (height - style.fontSize) / 2.0,
        text: label,
        size: style.fontSize,
        color,
    });
    modifier.drawLayout(&composer, x, y, width, height);
    modifier.applyTo(&composer, x, y, width, height);
}

/// 对齐 `DropdownMenu`：展开时绘制悬浮菜单容器与条目；点击条目选中并自动收起。
#[allow(non_snake_case)]
#[composable]
pub fn DropdownMenu(modifier: Modifier, expanded: MutableState<bool>, items: &[String], selected: MutableState<usize>, itemHeight: f32) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    if !expanded.get() {
        return;
    }
    let scheme = currentColorScheme();
    let height = itemHeight * items.len() as f32;
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        MenuDefaults::containerColor(&scheme),
        currentShapes().small,
        None,
        MenuDefaults::MENU_ELEVATION,
        scheme.scrim,
    );
    let current = selected.get();
    for (index, label) in items.iter().enumerate() {
        let rowY = y + itemHeight * index as f32;
        if index == current {
            crate::common::drawRRect(
                &composer,
                x,
                rowY,
                width,
                itemHeight,
                currentShapes().small.radius(width, itemHeight),
                scheme.secondaryContainer,
            );
        }
        rustmp_call!(DropdownMenuItem, Modifier::default().then(Modifier::new().offset(x, rowY).size(width, itemHeight)), label.clone(), true);
        let target = selected;
        let open = expanded;
        rustmp_ui::EventModifier::clickable(true, move || {
            target.set(index);
            open.set(false);
        })
        .applyTo(&composer, x, rowY, width, itemHeight);
    }
    // 点击菜单外区域收起（登记于整个菜单矩形之外不做兜底，由 onDismissRequest 语义的调用方负责）。
    modifier.drawLayout(&composer, x, y, width, height);
    modifier.applyTo(&composer, x, y, width, height);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material2::common::{renderOn, texts};
    use rustmp_runtime::runtime::interaction::containsHit;
    use rustmp_runtime::runtime::{beginInteractionWindow, ComposeContext};

    #[test]
    fn collapsed_menu_emits_nothing() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let expanded = mutableStateOf(false);
        let selected = mutableStateOf(0_usize);
        let labels = vec!["Copy".to_string(), "Paste".to_string()];
        let commands = renderOn(window, || {
            rustmp_call!(DropdownMenu, Modifier::default().then(Modifier::new().offset(0.0_f32, 0.0_f32).width(160.0_f32)), expanded, &labels, selected, 48.0_f32);
        });
        assert!(texts(&commands).is_empty());
        let _ = context;
    }

    #[test]
    fn expanded_menu_draws_items_and_registers_selection() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        beginInteractionWindow(window);
        let expanded = mutableStateOf(true);
        let selected = mutableStateOf(0_usize);
        let labels = vec!["Copy".to_string(), "Paste".to_string()];
        let commands = renderOn(window, || {
            rustmp_call!(DropdownMenu, Modifier::default().then(Modifier::new().offset(0.0_f32, 0.0_f32).width(160.0_f32)), expanded, &labels, selected, 48.0_f32);
        });
        let all = texts(&commands);
        assert!(all.contains(&"Copy".to_string()) && all.contains(&"Paste".to_string()));
        assert!(containsHit(window, 10.0, 60.0), "第二项应登记点击热区");
    }
}
