//! `Accordion`：可折叠面板头 + 内容闭包。

use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::drawContainer;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};
use super::common::drawGlyph;

/// 对齐 `Accordion` / `ExpansionTile`：可折叠面板头（标题 + 展开箭头），`expanded` 时执行内容闭包。
#[allow(non_snake_case)]
#[composable]
pub fn Accordion(modifier: Modifier, title: String, expanded: bool, content: impl FnOnce(f32)) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let typography = currentTypography();
    let headerHeight = 48.0;
    let headerStyle = typography.titleSmall;
    drawContainer(
        &composer,
        x,
        y,
        width,
        headerHeight,
        scheme.surfaceContainerLow,
        currentShapes().extraSmall,
        None,
        0.0,
        scheme.scrim,
    );
    composer.draw(DrawCmd::Text {
        x: x + 16.0,
        y: y + (headerHeight - headerStyle.fontSize) / 2.0,
        text: title,
        size: headerStyle.fontSize,
        color: scheme.onSurface,
    });
    drawGlyph(
        &composer,
        x + width - 24.0,
        y + headerHeight / 2.0,
        if expanded { "⌃" } else { "⌄" },
        18.0,
        scheme.onSurfaceVariant,
    );
    if expanded {
        content(y + headerHeight);
    }
}

/// `AccordionWithState`：`Accordion` 的 state-hoisting 版本，内部自登记头部点击切换展开。
#[allow(non_snake_case)]
#[composable]
pub fn AccordionWithState(modifier: Modifier, title: String, state: MutableState<bool>, content: impl FnOnce(f32)) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let expanded = state.get();
    rustmp_call!(Accordion, Modifier::new().offset(x, y).width(width), title, expanded, content);
    let target = state;
    rustmp_ui::EventModifier::clickable(true, move || target.set(!target.get()))
        .applyTo(&composer, x, y, width, 48.0);
    modifier.drawLayout(&composer, x, y, width, 48.0);
    modifier.applyTo(&composer, x, y, width, 48.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::common::{render, texts};

    #[test]
    fn accordion_runs_content_only_when_expanded() {
        let collapsed = render(|| {
            rustmp_call!(Accordion, Modifier::new().offset(0.0_f32, 0.0_f32).width(300.0_f32), "Section".to_string(), false, |_bodyY| {});
        });
        assert!(!texts(&collapsed).iter().any(|t| t == "body"));

        let expanded = render(|| {
            rustmp_call!(Accordion, Modifier::new().offset(0.0_f32, 0.0_f32).width(300.0_f32), "Section".to_string(), true, |bodyY| {
                rustmp_call!(crate::text::Text, Modifier::new().offset(16.0_f32, bodyY), "body".to_string(), Default::default());
            });
        });
        assert!(texts(&expanded).iter().any(|t| t == "body"));
    }
}
