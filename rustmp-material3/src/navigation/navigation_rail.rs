//! `NavigationRail`：竖排导航条。

use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::{drawContainer, drawRRect};
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};
use super::common::{drawGlyph, navTint, NavItem};

/// 对齐 `NavigationRail`：竖排导航条，每项 = 指示胶囊（图标）+ 标签。
#[allow(non_snake_case)]
#[composable]
pub fn NavigationRail(modifier: Modifier, items: &[NavItem], selected: usize) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let typography = currentTypography();
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        scheme.surfaceContainer,
        currentShapes().extraSmall,
        None,
        0.0,
        scheme.scrim,
    );
    if items.is_empty() {
        return;
    }
    let labelStyle = typography.labelSmall;
    let cellHeight = height / items.len() as f32;
    let iconSize = 24.0;
    let pillW = 56.0_f32.min(width - 8.0);
    let pillH = 32.0;
    for (index, item) in items.iter().enumerate() {
        let isSelected = index == selected;
        let cy = y + cellHeight * index as f32;
        let cx = x + width / 2.0;
        let (pill, tint) = navTint(&scheme, isSelected);
        drawRRect(&composer, cx - pillW / 2.0, cy + 8.0, pillW, pillH, pillH / 2.0, pill);
        drawGlyph(&composer, cx, cy + 8.0 + pillH / 2.0, &item.icon, iconSize, tint);
        let textWidth = estimateTextWidth(&item.label, labelStyle.fontSize);
        composer.draw(DrawCmd::Text {
            x: cx - textWidth / 2.0,
            y: cy + 8.0 + pillH + 4.0,
            text: item.label.clone(),
            size: labelStyle.fontSize,
            color: if isSelected { scheme.onSurface } else { scheme.onSurfaceVariant },
        });
    }
}

/// `NavigationRailWithState`：`NavigationRail` 的 state-hoisting 版本，内部自登记每项点击。
#[allow(non_snake_case)]
#[composable]
pub fn NavigationRailWithState(modifier: Modifier, state: MutableState<usize>, items: &[NavItem]) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let sel = state.get() % items.len().max(1);
    rustmp_call!(NavigationRail, Modifier::new().offset(x, y).size(width, height), items, sel);
    if items.is_empty() {
        return;
    }
    let cellHeight = height / items.len() as f32;
    for (index, _) in items.iter().enumerate() {
        let rowY = y + cellHeight * index as f32;
        let target = state;
        rustmp_ui::EventModifier::clickable(true, move || target.set(index))
            .applyTo(&composer, x, rowY, width, cellHeight);
    }
    modifier.drawLayout(&composer, x, y, width, height);
    modifier.applyTo(&composer, x, y, width, height);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::common::{items, render, texts};
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn navigation_rail_marks_selected_pill() {
        let list = items();
        let commands = render(|| {
            rustmp_call!(NavigationRail, Modifier::new().offset(0.0_f32, 0.0_f32).size(80.0_f32, 200.0_f32), list.as_slice(), 1usize);
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "Home"));
        assert!(all.iter().any(|t| t == "Settings"));
        // 容器 + 每项胶囊。
        assert!(commands.iter().filter(|c| matches!(c, DrawCmd::RRect { .. })).count() >= 3);
    }
}
