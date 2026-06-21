//! `VerticalDivider`：竖向细线。

use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::theme::Color;

/// 对齐 `VerticalDivider`：竖向细线。
#[allow(non_snake_case)]
#[composable]
pub fn VerticalDivider(x: f32, y: f32, height: f32, thickness: f32, color: Color) {
    drawRRect(&composer, x, y, thickness, height, 0.0, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::common::render;
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn vertical_divider_is_thin_rect() {
        let commands = render(|| {
            rustmp_call!(VerticalDivider, 10.0_f32, 0.0_f32, 40.0_f32, 1.0_f32, [0.0, 0.0, 0.0, 1.0]);
        });
        assert!(matches!(commands[0], DrawCmd::Rect { width: 1.0, height: 40.0, .. }));
    }
}
