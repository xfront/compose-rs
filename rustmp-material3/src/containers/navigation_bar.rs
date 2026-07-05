//! `NavigationBar`：均分 item 并绘制标签。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawContainer;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography, Color, ColorScheme};

/// 对齐 KMP `NavigationBarItemColors` 的七个颜色角色。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavigationBarItemColors {
    pub selectedIndicatorColor: Color,
    pub selectedIconColor: Color,
    pub selectedTextColor: Color,
    pub unselectedIconColor: Color,
    pub unselectedTextColor: Color,
    pub disabledIconColor: Color,
    pub disabledTextColor: Color,
}

/// 对齐 KMP `NavigationBarItemDefaults`。
pub struct NavigationBarItemDefaults;

impl NavigationBarItemDefaults {
    pub fn colors(scheme: &ColorScheme) -> NavigationBarItemColors {
        NavigationBarItemColors {
            selectedIndicatorColor: scheme.primary,
            selectedIconColor: scheme.onSurfaceVariant,
            selectedTextColor: scheme.primary,
            unselectedIconColor: scheme.onSurfaceVariant,
            unselectedTextColor: scheme.onSurfaceVariant,
            disabledIconColor: crate::common::withAlpha(scheme.onSurface, 0.38),
            disabledTextColor: crate::common::withAlpha(scheme.onSurface, 0.38),
        }
    }
}

/// 对齐 `NavigationBar`：均分 item 并绘制标签。
#[allow(non_snake_case)]
#[composable]
pub fn NavigationBar(modifier: Modifier, items: &[String], selectedIndex: usize) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let shapes = currentShapes();
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        scheme.surfaceContainer,
        shapes.extraSmall,
        None,
        0.0,
        scheme.scrim,
    );
    let style = currentTypography().labelMedium;
    if items.is_empty() {
        return;
    }
    let cellWidth = width / items.len() as f32;
    let itemColors = NavigationBarItemDefaults::colors(&scheme);
    for (index, label) in items.iter().enumerate() {
        let color = if index == selectedIndex {
            itemColors.selectedTextColor
        } else {
            itemColors.unselectedTextColor
        };
        let textWidth = estimateTextWidth(label, style.fontSize);
        composer.draw(DrawCmd::Text {
            x: x + cellWidth * index as f32 + (cellWidth - textWidth) / 2.0,
            y: y + (height - style.fontSize) / 2.0,
            text: label.clone(),
            size: style.fontSize,
            color,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{MaterialTheme, Shapes, lightColorScheme};
    use rustmp_runtime::prelude::DrawCmd;
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn navigation_bar_item_colors_match_kmp_roles() {
        let scheme = lightColorScheme();
        let colors = NavigationBarItemDefaults::colors(&scheme);
        assert_eq!(colors.selectedTextColor, scheme.primary);
        assert_eq!(colors.unselectedIconColor, scheme.onSurfaceVariant);
        assert!(colors.disabledIconColor[3] < 1.0);
    }

    #[test]
    fn navigation_bar_highlights_selected_item() {
        let items = vec!["Home".to_string(), "Search".to_string()];
        let context = ComposeContext::new();
        let window = context.createWindow();
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, lightColorScheme(), Default::default(), Shapes::default(), || {
                rustmp_call!(NavigationBar, Modifier::new().offset(0.0_f32, 0.0_f32).size(100.0_f32, 40.0_f32), &items, 1);
            });
        });
        let commands = context.drawCommands(window);
        assert!(commands.iter().any(|command| matches!(
            command,
            DrawCmd::Text { text, color, .. } if text == "Search" && *color == lightColorScheme().primary
        )));
    }
}
