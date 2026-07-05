//! `Spinner`：旋转加载指示器（对齐 compose-rs `widgets/feedback.rs` 的 Spinner）。
//! 无内部时钟；`phase` 由调用方（帧驱动 / 动画状态）提供，符合本工程的帧驱动约定。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::theme::{currentColorScheme, currentTypography};

/// 对齐 `SpinnerDefaults`。
pub struct SpinnerDefaults;

impl SpinnerDefaults {
    pub const SIZE: f32 = 40.0;
    pub const STROKE_WIDTH: f32 = 3.0;
    pub const SEGMENTS: usize = 16;
}

/// 对齐 `Spinner`：按相位画一段圆弧（折线 Path）+ 中心标题占位。
#[allow(non_snake_case)]
#[composable]
pub fn Spinner(modifier: Modifier, phase: f32) {
    let (x, y) = modifier.offsetValue();
    let size = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let radius = size.max(1.0) / 2.0 - SpinnerDefaults::STROKE_WIDTH;
    let cx = x + size / 2.0;
    let cy = y + size / 2.0;
    let start = phase * std::f32::consts::TAU;
    let sweep = std::f32::consts::FRAC_PI_2 * 1.5;
    let segments = SpinnerDefaults::SEGMENTS;
    let points: Vec<(f32, f32)> = (0..=segments)
        .map(|i| {
            let angle = start + sweep * i as f32 / segments as f32;
            (cx + radius * angle.cos(), cy + radius * angle.sin())
        })
        .collect();
    composer.draw(DrawCmd::Path {
        points,
        closed: false,
        fill: None,
        stroke: Some(scheme.primary),
        strokeWidth: SpinnerDefaults::STROKE_WIDTH,
    });
    let _ = currentTypography();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::render;
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn spinner_emits_arc_path() {
        let commands = render(|| {
            rustmp_call!(Spinner, Modifier::new().offset(0.0_f32, 0.0_f32).size(40.0_f32, 40.0_f32), 0.25_f32);
        });
        assert!(commands.iter().any(|c| matches!(c, DrawCmd::Path { stroke: Some(_), .. })));
    }

    #[test]
    fn spinner_arc_follows_phase() {
        let first = render(|| rustmp_call!(Spinner, Modifier::new().offset(0.0_f32, 0.0_f32).size(40.0_f32, 40.0_f32), 0.0_f32));
        let second = render(|| rustmp_call!(Spinner, Modifier::new().offset(0.0_f32, 0.0_f32).size(40.0_f32, 40.0_f32), 0.5_f32));
        assert_ne!(first, second);
    }
}
