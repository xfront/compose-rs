//! `InkWell`：带 state layer 的可点击容器（对齐 compose-rs `widgets/basic.rs` 的 InkWell）。
//! 交互由 `modifier` 落地，交互态色由 `MutableInteractionSource` 驱动，与 Button 家族一致。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::{drawRRect, stateColor};
use crate::theme::{currentColorScheme, currentShapes};

/// 对齐 `InkWell`：`(x, y, width, height)` 内先铺 state layer，再画内容；`content` 最后。
#[allow(non_snake_case)]
#[composable]
pub fn InkWell(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    enabled: bool,
    interactionSource: MutableInteractionSource,
    modifier: Modifier,
    content: impl FnOnce(),
) {
    let scheme = currentColorScheme();
    let base = if enabled { scheme.surface } else { scheme.surfaceContainerLow };
    let fill = if enabled { stateColor(base, &interactionSource) } else { base };
    let radius = currentShapes().small.radius(width, height);
    drawRRect(&composer, x, y, width, height, radius, fill);
    content();
    modifier.drawLayout(&composer, x, y, width, height);
    if enabled {
        modifier.applyTo(&composer, x, y, width, height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{render, texts};
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn ink_well_draws_state_layer_then_content() {
        let commands = render(|| {
            let source = rustmp_foundation::mutableInteractionSourceOf();
            rustmp_call!(InkWell, 0.0_f32, 0.0_f32, 80.0_f32, 40.0_f32, true, source, Modifier::default(), || {
                rustmp_call!(crate::text::Text, "tap".to_string(), 10.0_f32, 12.0_f32, Default::default());
            });
        });
        assert!(matches!(commands[0], DrawCmd::RRect { .. }));
        assert!(texts(&commands).contains(&"tap".to_string()));
    }
}
