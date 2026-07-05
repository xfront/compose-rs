//! `TopAppBar`：容器 / 标题 / 导航图标 / 动作图标近似。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawContainer;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 对齐 `TopAppBar` 的容器/标题/导航图标/动作图标近似。
#[allow(non_snake_case)]
#[composable]
pub fn TopAppBar(modifier: Modifier, title: String, navigationIcon: Option<String>, actionIcons: &[String]) {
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
        scheme.surface,
        shapes.extraSmall,
        None,
        0.0,
        scheme.scrim,
    );
    let style = currentTypography().titleLarge;
    let iconSize = height * 0.5;
    let start = if navigationIcon.is_some() { x + height } else { x + 16.0 };
    if let Some(icon) = navigationIcon {
        composer.draw(DrawCmd::Text {
            x: x + (height - iconSize) / 2.0,
            y: y + (height - iconSize) / 2.0,
            text: icon,
            size: iconSize,
            color: scheme.onSurface,
        });
    }
    composer.draw(DrawCmd::Text {
        x: start,
        y: y + (height - style.fontSize) / 2.0,
        text: title,
        size: style.fontSize,
        color: scheme.onSurface,
    });
    let actionWidth = iconSize + 8.0;
    for (index, icon) in actionIcons.iter().enumerate() {
        composer.draw(DrawCmd::Text {
            x: x + width - actionWidth * (actionIcons.len() - index) as f32,
            y: y + (height - iconSize) / 2.0,
            text: icon.clone(),
            size: iconSize,
            color: scheme.onSurfaceVariant,
        });
    }
}
