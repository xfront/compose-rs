//! `ShimmerPlaceholder`：骨架屏微光条（对齐 compose-rs `widgets/feedback.rs` 的 ShimmerPlaceholder）。
//! `phase` 由外部帧驱动提供，控件本身不注册时钟。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::theme::{currentColorScheme, currentShapes};

/// 对齐 `ShimmerPlaceholder(w, h)`：底色 + 随相位横移的高光条。
#[allow(non_snake_case)]
#[composable]
pub fn ShimmerPlaceholder(modifier: Modifier, phase: f32) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let radius = currentShapes().small.radius(width, height);
    drawRRect(&composer, x, y, width, height, radius, scheme.surfaceContainerHigh);
    let bandWidth = width * 0.35;
    let travel = width + bandWidth;
    let offset = (phase.rem_euclid(1.0)) * travel - bandWidth;
    let left = (x + offset).max(x);
    let right = (x + offset + bandWidth).min(x + width);
    if right > left {
        drawRRect(
            &composer,
            left,
            y,
            right - left,
            height,
            radius.min((right - left) / 2.0),
            [scheme.onSurface[0], scheme.onSurface[1], scheme.onSurface[2], 0.10],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::render;
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn shimmer_draws_base_and_moving_highlight() {
        let start = render(|| rustmp_call!(ShimmerPlaceholder, Modifier::new().offset(0.0_f32, 0.0_f32).size(100.0_f32, 16.0_f32), 0.25_f32));
        let middle = render(|| rustmp_call!(ShimmerPlaceholder, Modifier::new().offset(0.0_f32, 0.0_f32).size(100.0_f32, 16.0_f32), 0.5_f32));
        assert_eq!(start.len(), 2);
        assert_eq!(middle.len(), 2);
        assert_ne!(start[1], middle[1]);
        assert!(matches!(middle[1], DrawCmd::RRect { .. }));
    }
}
