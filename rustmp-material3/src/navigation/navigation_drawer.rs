//! `NavigationDrawer`：宽侧栏列表。

use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::drawRRect;
use crate::theme::{currentColorScheme, currentTypography};
use super::common::{drawGlyph, navTint, NavItem};

/// 对齐 `NavigationDrawer`：宽侧栏列表，图标居左、标签居右，选中项整行胶囊高亮。
#[allow(non_snake_case)]
#[composable]
pub fn NavigationDrawer(modifier: Modifier, items: &[NavItem], selected: usize, itemHeight: f32) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let typography = currentTypography();
    let labelStyle = typography.labelLarge;
    let gap = 4.0;
    for (index, item) in items.iter().enumerate() {
        let isSelected = index == selected;
        let rowY = y + (itemHeight + gap) * index as f32;
        let (pill, tint) = navTint(&scheme, isSelected);
        drawRRect(&composer, x, rowY, width, itemHeight, itemHeight / 2.0, pill);
        drawGlyph(&composer, x + 28.0, rowY + itemHeight / 2.0, &item.icon, 22.0, tint);
        composer.draw(DrawCmd::Text {
            x: x + 56.0,
            y: rowY + (itemHeight - labelStyle.fontSize) / 2.0,
            text: item.label.clone(),
            size: labelStyle.fontSize,
            color: if isSelected { scheme.onSurface } else { scheme.onSurfaceVariant },
        });
    }
}

/// `NavigationDrawerWithState`：`NavigationDrawer` 的 state-hoisting 版本，内部自登记每行点击。
#[allow(non_snake_case)]
#[composable]
pub fn NavigationDrawerWithState(modifier: Modifier, state: MutableState<usize>, items: &[NavItem], itemHeight: f32) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let sel = state.get() % items.len().max(1);
    rustmp_call!(NavigationDrawer, Modifier::new().offset(x, y).width(width), items, sel, itemHeight);
    let gap = 4.0;
    for (index, _) in items.iter().enumerate() {
        let rowY = y + (itemHeight + gap) * index as f32;
        let target = state;
        rustmp_ui::EventModifier::clickable(true, move || target.set(index))
            .applyTo(&composer, x, rowY, width, itemHeight);
    }
    modifier.drawLayout(&composer, x, y, width, itemHeight * items.len() as f32);
    modifier.applyTo(&composer, x, y, width, itemHeight * items.len() as f32);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::common::{items, render, texts};

    #[test]
    fn navigation_drawer_labels_every_item() {
        let list = items();
        let commands = render(|| {
            rustmp_call!(NavigationDrawer, Modifier::new().offset(0.0_f32, 0.0_f32).width(240.0_f32), list.as_slice(), 0usize, 56.0_f32);
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "Home"));
        assert!(all.iter().any(|t| t == "Settings"));
    }
}
