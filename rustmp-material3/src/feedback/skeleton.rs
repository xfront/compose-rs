//! `Skeleton`：中性占位矩形（静态近似）。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::{drawRRect, withAlpha};
use crate::theme::currentColorScheme;

/// 对齐 `Skeleton`：一块中性占位矩形。shimmer 需要动画时基，这里为静态近似。
#[allow(non_snake_case)]
#[composable]
pub fn Skeleton(modifier: Modifier, radius: f32) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    drawRRect(&composer, x, y, width, height, radius, withAlpha(scheme.surfaceContainerHighest, 0.7));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::common::render;
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn skeleton_emits_rounded_rects() {
        let commands = render(|| {
            rustmp_call!(Skeleton, Modifier::new().offset(0.0_f32, 0.0_f32).size(200.0_f32, 16.0_f32), 4.0_f32);
        });
        assert_eq!(commands.len(), 1);
        assert!(matches!(commands[0], DrawCmd::RRect { width: 200.0, height: 16.0, .. }));
    }
}
