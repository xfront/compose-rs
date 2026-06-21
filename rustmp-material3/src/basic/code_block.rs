//! `CodeBlock`：等宽代码块容器（对齐 compose-rs `widgets/advanced.rs` 的 CodeBlock）。

use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 对齐 `CodeBlock`：圆角底 + 逐行文本；行高按 `bodySmall` 字号派生。
#[allow(non_snake_case)]
#[composable]
pub fn CodeBlock(code: &str, x: f32, y: f32, width: f32, height: f32) {
    let scheme = currentColorScheme();
    let fontSize = currentTypography().bodySmall.fontSize;
    let lineHeight = fontSize * 1.6;
    drawRRect(
        &composer,
        x,
        y,
        width,
        height,
        currentShapes().small.radius(width, height),
        scheme.surfaceContainerLow,
    );
    for (index, line) in code.lines().enumerate() {
        let lineY = y + 10.0 + lineHeight * index as f32;
        if lineY + fontSize > y + height {
            break;
        }
        composer.draw(DrawCmd::Text {
            x: x + 12.0,
            y: lineY,
            text: line.to_string(),
            size: fontSize,
            color: scheme.onSurfaceVariant,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{render, texts};
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn code_block_draws_background_and_lines() {
        let commands = render(|| {
            rustmp_call!(CodeBlock, "fn main() {\n    ok();\n}", 0.0_f32, 0.0_f32, 200.0_f32, 90.0_f32);
        });
        assert!(matches!(commands[0], DrawCmd::RRect { .. }));
        let all = texts(&commands);
        assert!(all.contains(&"fn main() {".to_string()));
        assert!(all.contains(&"    ok();".to_string()));
    }
}
