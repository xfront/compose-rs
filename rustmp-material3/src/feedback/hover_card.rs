//! `HoverCard`：悬停展开卡片（对齐 compose-rs `widgets/feedback.rs` 的 HoverCard）。
//! hover 状态用 `remember` 记忆，经 `EventModifier::hoverable` 在控件内部自登记边沿回调。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawContainer;
use crate::theme::{currentColorScheme, currentShapes};

/// 对齐 `HoverCard(width, trigger, content)`：触发区 + 悬停时出现的浮层卡片。
#[allow(non_snake_case)]
#[composable]
pub fn HoverCard(modifier: Modifier, cardHeight: f32, trigger: Box<dyn FnOnce()>, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let hovered = remember(|| mutableStateOf(false));
    trigger();
    rustmp_ui::EventModifier::hoverable(
        true,
        {
            let target = hovered;
            move || {
                if !target.peek() {
                    target.set(true);
                }
            }
        },
        {
            let target = hovered;
            move || {
                if target.peek() {
                    target.set(false);
                }
            }
        },
    )
    .applyTo(&composer, x, y, width, height);
    if !hovered.get() {
        return;
    }
    let scheme = currentColorScheme();
    let cardY = y + height + 4.0;
    drawContainer(
        &composer,
        x,
        cardY,
        width,
        cardHeight,
        scheme.surfaceContainerHigh,
        currentShapes().medium,
        None,
        6.0,
        scheme.scrim,
    );
    content();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{render, texts};

    #[test]
    fn hover_card_hides_content_until_hovered() {
        let commands = render(|| {
            rustmp_call!(HoverCard, Modifier::new().offset(0.0_f32, 0.0_f32).size(120.0_f32, 32.0_f32), 80.0_f32, Box::new(|| {
                rustmp_call!(crate::text::Text, Modifier::new().offset(8.0_f32, 8.0_f32), "trigger".to_string(), Default::default());
            }), || {
                rustmp_call!(crate::text::Text, Modifier::new().offset(8.0_f32, 44.0_f32), "card body".to_string(), Default::default());
            });
        });
        let all = texts(&commands);
        assert!(all.contains(&"trigger".to_string()));
        assert!(!all.contains(&"card body".to_string()));
    }
}
