//! `Carousel` / `PageIndicator`（对齐 compose-rs `widgets/navigation.rs` 的 Carousel
//! 与 `widgets/pager.rs` 的 PageIndicator）。翻页点击由控件内部自登记。

use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::drawContainer;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 对齐 `PageIndicator`：等距圆点，当前页放大；点击圆点直接翻页。
#[allow(non_snake_case)]
#[composable]
pub fn PageIndicator(modifier: Modifier, state: MutableState<usize>, count: usize) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    if count == 0 {
        return;
    }
    let scheme = currentColorScheme();
    let current = state.get().min(count - 1);
    let step = width / count as f32;
    let dot = 8.0_f32;
    for index in 0..count {
        let cx = x + step * (index as f32 + 0.5);
        let size = if index == current { dot * 1.5 } else { dot };
        crate::common::drawRRect(
            &composer,
            cx - size / 2.0,
            y + (height - size) / 2.0,
            size,
            size,
            size / 2.0,
            if index == current { scheme.primary } else { scheme.outlineVariant },
        );
        let target = state;
        rustmp_ui::EventModifier::clickable(true, move || target.set(index))
            .applyTo(&composer, cx - step / 2.0, y, step, height);
    }
}

/// 对齐 `Carousel`：当前项大卡 + 左右箭头 + 底部页码指示。
#[allow(non_snake_case)]
#[composable]
pub fn Carousel(modifier: Modifier, items: &[String], state: MutableState<usize>) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    if items.is_empty() {
        return;
    }
    let scheme = currentColorScheme();
    let index = state.get().min(items.len() - 1);
    let indicatorHeight = 24.0;
    let cardHeight = (height - indicatorHeight).max(0.0);
    drawContainer(
        &composer,
        x,
        y,
        width,
        cardHeight,
        scheme.primaryContainer,
        currentShapes().large,
        None,
        2.0,
        scheme.scrim,
    );
    let label = &items[index];
    let style = currentTypography().headlineSmall;
    let labelWidth = estimateTextWidth(label, style.fontSize);
    composer.draw(DrawCmd::Text {
        x: x + (width - labelWidth) / 2.0,
        y: y + (cardHeight - style.fontSize) / 2.0,
        text: label.clone(),
        size: style.fontSize,
        color: scheme.onPrimaryContainer,
    });
    // 左右箭头：热区与字形都由控件内部登记。
    let arrowWidth = 36.0;
    for (glyph, ax, delta) in [("‹", x, -1_i32), ("›", x + width - arrowWidth, 1_i32)] {
        composer.draw(DrawCmd::Text {
            x: ax + 10.0,
            y: y + cardHeight / 2.0 - 12.0,
            text: glyph.to_string(),
            size: 24.0,
            color: scheme.onPrimaryContainer,
        });
        let target = state;
        let count = items.len();
        rustmp_ui::EventModifier::clickable(true, move || {
            let current = target.get() as i32;
            let next = (current + delta).rem_euclid(count as i32) as usize;
            target.set(next);
        })
        .applyTo(&composer, ax, y, arrowWidth, cardHeight);
    }
    rustmp_call!(PageIndicator, Modifier::new().offset(x, y + cardHeight).size(width, indicatorHeight), state, items.len());
    modifier.drawLayout(&composer, x, y, width, height);
    modifier.applyTo(&composer, x, y, width, height);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{render, renderOn, texts};

    fn items() -> Vec<String> {
        vec!["One".to_string(), "Two".to_string(), "Three".to_string()]
    }

    #[test]
    fn carousel_draws_current_item_and_arrows() {
        let list = items();
        let commands = render(|| {
            let state = remember(|| mutableStateOf(0_usize));
            rustmp_call!(Carousel, Modifier::default().then(Modifier::new().offset(0.0_f32, 0.0_f32).size(240.0_f32, 120.0_f32)), &list, state);
        });
        let all = texts(&commands);
        assert!(all.contains(&"One".to_string()));
        assert!(all.contains(&"‹".to_string()) && all.contains(&"›".to_string()));
    }

    #[test]
    fn carousel_arrows_wrap_around() {
        let context = rustmp_runtime::runtime::ComposeContext::new();
        let window = context.createWindow();
        rustmp_runtime::runtime::beginInteractionWindow(window);
        let state = mutableStateOf(0_usize);
        let list = items();
        renderOn(window, || {
            rustmp_call!(Carousel, Modifier::default().then(Modifier::new().offset(0.0_f32, 0.0_f32).size(240.0_f32, 120.0_f32)), &list, state);
        });
        assert!(rustmp_runtime::runtime::hitInteraction(window, 10.0, 40.0));
        assert_eq!(state.get(), 2, "左箭头应回绕到最后一页");
        assert!(rustmp_runtime::runtime::hitInteraction(window, 225.0, 40.0));
        assert_eq!(state.get(), 0);
    }

    #[test]
    fn page_indicator_click_selects_page() {
        let context = rustmp_runtime::runtime::ComposeContext::new();
        let window = context.createWindow();
        rustmp_runtime::runtime::beginInteractionWindow(window);
        let state = mutableStateOf(0_usize);
        renderOn(window, || {
            rustmp_call!(PageIndicator, Modifier::new().offset(0.0_f32, 0.0_f32).size(120.0_f32, 20.0_f32), state, 3_usize);
        });
        assert!(rustmp_runtime::runtime::hitInteraction(window, 100.0, 10.0));
        assert_eq!(state.get(), 2);
    }
}
