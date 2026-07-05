//! M2 `BottomNavigation` / `BottomNavigationItem`（M3 只有 `NavigationBar`）。
//!
//! 保留 M2 的结构语义（8dp elevation、`alwaysShowLabel`、图标 + 标签布局），
//! 但颜色 / 排版 / 形状全部复用 material3 的 `ColorScheme` / `Typography` / `Shapes`。

use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::{drawContainer, drawRRect};
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography, Color, ColorScheme};

/// 对齐 `BottomNavigationDefaults`。
pub struct BottomNavigationDefaults;

impl BottomNavigationDefaults {
    pub const ELEVATION: f32 = 8.0;
    pub const HEIGHT: f32 = 56.0;

    /// 容器色沿用 M3 `NavigationBar` 的 `surfaceContainer` token。
    pub fn backgroundColor(scheme: &ColorScheme) -> Color {
        scheme.surfaceContainer
    }

    pub fn selectedContentColor(scheme: &ColorScheme) -> Color {
        scheme.primary
    }

    pub fn unselectedContentColor(scheme: &ColorScheme) -> Color {
        scheme.onSurfaceVariant
    }
}

/// M2 底栏条目（图标字形 + 标签）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BottomNavigationItemData {
    pub icon: String,
    pub label: String,
}

impl BottomNavigationItemData {
    pub fn new(icon: impl Into<String>, label: impl Into<String>) -> Self {
        Self { icon: icon.into(), label: label.into() }
    }
}

/// 对齐 `RowScope.BottomNavigationItem`：图标在上、标签在下，未选中项按内容 alpha 灰化。
#[allow(non_snake_case)]
#[composable]
pub fn BottomNavigationItem(modifier: Modifier, icon: String, label: String, selected: bool, alwaysShowLabel: bool) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let color = if selected {
        BottomNavigationDefaults::selectedContentColor(&scheme)
    } else {
        BottomNavigationDefaults::unselectedContentColor(&scheme)
    };
    let style = currentTypography().labelSmall;
    let showLabel = selected || alwaysShowLabel;
    let iconSize = 22.0;
    let iconY = if showLabel { y + 8.0 } else { y + (height - iconSize) / 2.0 };
    let iconWidth = estimateTextWidth(&icon, iconSize);
    composer.draw(DrawCmd::Text {
        x: x + (width - iconWidth) / 2.0,
        y: iconY,
        text: icon,
        size: iconSize,
        color,
    });
    if showLabel {
        let labelWidth = estimateTextWidth(&label, style.fontSize);
        composer.draw(DrawCmd::Text {
            x: x + (width - labelWidth) / 2.0,
            y: y + height - style.fontSize - 8.0,
            text: label,
            size: style.fontSize,
            color,
        });
    }
    if selected {
        drawRRect(&composer, x + width * 0.25, y + height - 4.0, width * 0.5, 3.0, 1.5, scheme.onSurface);
    }
    modifier.drawLayout(&composer, x, y, width, height);
    modifier.applyTo(&composer, x, y, width, height);
}

/// 对齐 `BottomNavigation`：均分 item，背景取 M3 token、elevation 取 M2 默认值。
#[allow(non_snake_case)]
#[composable]
pub fn BottomNavigation(modifier: Modifier, items: &[BottomNavigationItemData], selectedIndex: usize, alwaysShowLabel: bool) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        BottomNavigationDefaults::backgroundColor(&scheme),
        currentShapes().extraSmall,
        None,
        BottomNavigationDefaults::ELEVATION,
        scheme.scrim,
    );
    if items.is_empty() {
        return;
    }
    let cellWidth = width / items.len() as f32;
    for (index, item) in items.iter().enumerate() {
        rustmp_call!(BottomNavigationItem, Modifier::default().then(Modifier::new().offset(x + cellWidth * index as f32, y).size(cellWidth, height)), item.icon.clone(), item.label.clone(), index == selectedIndex, alwaysShowLabel);
    }
}

/// state-hoisting 变体：控件内部自登记每个 item 的点击，写入 `selected`。
#[allow(non_snake_case)]
#[composable]
pub fn BottomNavigationWithState(modifier: Modifier, state: MutableState<usize>, items: &[BottomNavigationItemData], alwaysShowLabel: bool) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let selected = state.get();
    rustmp_call!(BottomNavigation, Modifier::new().offset(x, y).size(width, height), items, selected, alwaysShowLabel);
    if items.is_empty() {
        return;
    }
    let cellWidth = width / items.len() as f32;
    for index in 0..items.len() {
        let target = state;
        rustmp_ui::EventModifier::clickable(true, move || target.set(index))
            .applyTo(&composer, x + cellWidth * index as f32, y, cellWidth, height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material2::common::{render, texts};

    fn items() -> Vec<BottomNavigationItemData> {
        vec![BottomNavigationItemData::new("⌂", "Home"), BottomNavigationItemData::new("⚙", "Settings")]
    }

    #[test]
    fn defaults_follow_m2_elevation_and_m3_tokens() {
        assert_eq!(BottomNavigationDefaults::ELEVATION, 8.0);
        let light = crate::theme::lightColorScheme();
        assert_eq!(BottomNavigationDefaults::backgroundColor(&light), light.surfaceContainer);
        assert_eq!(BottomNavigationDefaults::selectedContentColor(&light), light.primary);
    }

    #[test]
    fn bottom_navigation_draws_icon_and_selected_label_only() {
        let list = items();
        let commands = render(|| {
            rustmp_call!(BottomNavigation, Modifier::new().offset(0.0_f32, 0.0_f32).size(200.0_f32, 56.0_f32), &list, 0_usize, false);
        });
        let all = texts(&commands);
        assert!(all.contains(&"⌂".to_string()));
        assert!(all.contains(&"Home".to_string()));
        assert!(!all.contains(&"Settings".to_string()), "alwaysShowLabel=false 时未选中项不画标签");
    }

    #[test]
    fn always_show_label_draws_every_label() {
        let list = items();
        let commands = render(|| {
            rustmp_call!(BottomNavigation, Modifier::new().offset(0.0_f32, 0.0_f32).size(200.0_f32, 56.0_f32), &list, 0_usize, true);
        });
        let all = texts(&commands);
        assert!(all.contains(&"Settings".to_string()));
    }

    #[test]
    fn with_state_registers_one_hit_per_item() {
        use rustmp_runtime::runtime::interaction::containsHit;
        use rustmp_runtime::runtime::{beginInteractionWindow, ComposeContext};
        let context = ComposeContext::new();
        let window = context.createWindow();
        let state = mutableStateOf(0_usize);
        let list = items();
        beginInteractionWindow(window);
        context.recompose(window, |_| {
            rustmp_call!(BottomNavigationWithState, Modifier::new().offset(0.0_f32, 0.0_f32).size(200.0_f32, 56.0_f32), state, &list, false);
        });
        assert!(containsHit(window, 150.0, 20.0));
    }
}
