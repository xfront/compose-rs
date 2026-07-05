//! `ExpansionTile`：可展开面板（对齐 compose-rs `widgets/data.rs` 的 ExpansionTile）。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 对齐 `ExpansionTile`：标题行 + 展开箭头，展开时绘制内容槽位；点击标题行由控件内部登记。
#[allow(non_snake_case)]
#[composable]
pub fn ExpansionTile(modifier: Modifier, title: String, expanded: MutableState<bool>, headerHeight: f32, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let style = currentTypography().titleMedium;
    drawRRect(
        &composer,
        x,
        y,
        width,
        headerHeight,
        currentShapes().small.radius(width, headerHeight),
        scheme.surfaceContainerLow,
    );
    composer.draw(DrawCmd::Text {
        x: x + 16.0,
        y: y + (headerHeight - style.fontSize) / 2.0,
        text: title,
        size: style.fontSize,
        color: scheme.onSurface,
    });
    let isOpen = expanded.get();
    composer.draw(DrawCmd::Text {
        x: x + width - 28.0,
        y: y + (headerHeight - 18.0) / 2.0,
        text: if isOpen { "⌃" } else { "⌄" }.to_string(),
        size: 18.0,
        color: scheme.primary,
    });
    let target = expanded;
    rustmp_ui::EventModifier::clickable(true, move || target.set(!target.get()))
        .applyTo(&composer, x, y, width, headerHeight);
    if isOpen {
        content();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{render, renderOn, texts};

    #[test]
    fn expansion_tile_hides_content_when_collapsed() {
        let commands = render(|| {
            let state = remember(|| mutableStateOf(false));
            rustmp_call!(ExpansionTile, Modifier::new().offset(0.0_f32, 0.0_f32).width(200.0_f32), "Details".to_string(), state, 48.0_f32, || {
                rustmp_call!(crate::text::Text, Modifier::new().offset(16.0_f32, 60.0_f32), "expanded body".to_string(), Default::default());
            });
        });
        let all = texts(&commands);
        assert!(all.contains(&"Details".to_string()));
        assert!(!all.contains(&"expanded body".to_string()));
    }

    #[test]
    fn expansion_tile_toggles_on_click() {
        let context = rustmp_runtime::runtime::ComposeContext::new();
        let window = context.createWindow();
        rustmp_runtime::runtime::beginInteractionWindow(window);
        let state = mutableStateOf(false);
        renderOn(window, || {
            rustmp_call!(ExpansionTile, Modifier::new().offset(0.0_f32, 0.0_f32).width(200.0_f32), "Details".to_string(), state, 48.0_f32, || {});
        });
        assert!(rustmp_runtime::runtime::hitInteraction(window, 50.0, 20.0));
        assert!(state.get());
    }
}
