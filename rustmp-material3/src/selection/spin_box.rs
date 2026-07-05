//! `SpinBox`：整数步进器（对齐 compose-rs `widgets/input.rs` 的 SpinBox）。
//! 加减点击由控件内部自登记，值域 clamp 由状态持有者负责。

use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::drawRRect;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 对齐 `SpinBox(state: MutableState<i32>, min, max)`：两侧 −/+ 热区内部自登记。
#[allow(non_snake_case)]
#[composable]
pub fn SpinBox(modifier: Modifier, state: MutableState<i32>, min: i32, max: i32, enabled: bool) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let style = currentTypography().labelLarge;
    let buttonWidth = 36.0;
    let radius = currentShapes().small.radius(width, height);
    drawRRect(&composer, x, y, width, height, radius, scheme.surfaceContainerLow);
    drawRRect(&composer, x, y, width, height, radius, scheme.outlineVariant);
    drawRRect(
        &composer,
        x + 1.0,
        y + 1.0,
        (width - 2.0).max(0.0),
        (height - 2.0).max(0.0),
        (radius - 1.0).max(0.0),
        scheme.surfaceContainerLow,
    );
    let value = state.get().clamp(min, max);
    let label = value.to_string();
    let labelWidth = estimateTextWidth(&label, style.fontSize);
    composer.draw(DrawCmd::Text {
        x: x + (width - labelWidth) / 2.0,
        y: y + (height - style.fontSize) / 2.0,
        text: label,
        size: style.fontSize,
        color: if enabled { scheme.onSurface } else { scheme.onSurfaceVariant },
    });
    for (glyph, bx, delta) in [("−", x, -1_i32), ("＋", x + width - buttonWidth, 1_i32)] {
        let glyphWidth = estimateTextWidth(glyph, style.fontSize);
        composer.draw(DrawCmd::Text {
            x: bx + (buttonWidth - glyphWidth) / 2.0,
            y: y + (height - style.fontSize) / 2.0,
            text: glyph.to_string(),
            size: style.fontSize,
            color: scheme.primary,
        });
        if enabled {
            let target = state;
            rustmp_ui::EventModifier::clickable(true, move || {
                let next = (target.get() + delta).clamp(min, max);
                if target.peek() != next {
                    target.set(next);
                }
            })
            .applyTo(&composer, bx, y, buttonWidth, height);
        }
    }
    modifier.drawLayout(&composer, x, y, width, height);
    modifier.applyTo(&composer, x, y, width, height);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{render, texts};

    #[test]
    fn spin_box_draws_value_and_buttons() {
        let commands = render(|| {
            let state = remember(|| mutableStateOf(3_i32));
            rustmp_call!(SpinBox, Modifier::default().then(Modifier::new().offset(0.0_f32, 0.0_f32).size(140.0_f32, 40.0_f32)), state, 0_i32, 10_i32, true);
        });
        let all = texts(&commands);
        assert!(all.contains(&"3".to_string()));
        assert!(all.contains(&"−".to_string()) && all.contains(&"＋".to_string()));
    }

    #[test]
    fn spin_box_clicks_clamp_to_range() {
        let context = rustmp_runtime::runtime::ComposeContext::new();
        let window = context.createWindow();
        rustmp_runtime::runtime::beginInteractionWindow(window);
        let state = mutableStateOf(0_i32);
        crate::common::renderOn(window, || {
            rustmp_call!(SpinBox, Modifier::default().then(Modifier::new().offset(0.0_f32, 0.0_f32).size(140.0_f32, 40.0_f32)), state, 0_i32, 2_i32, true);
        });
        assert!(rustmp_runtime::runtime::hitInteraction(window, 122.0, 20.0));
        assert_eq!(state.get(), 1);
        assert!(rustmp_runtime::runtime::hitInteraction(window, 122.0, 20.0));
        assert_eq!(state.get(), 2);
        assert!(rustmp_runtime::runtime::hitInteraction(window, 122.0, 20.0));
        assert_eq!(state.get(), 2, "到达 max 后不再增长");
        assert!(rustmp_runtime::runtime::hitInteraction(window, 10.0, 20.0));
        assert_eq!(state.get(), 1);
    }
}
