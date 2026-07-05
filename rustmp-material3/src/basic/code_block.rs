//! `CodeBlock`：等宽代码块容器（对齐 compose-rs `widgets/advanced.rs` 的 CodeBlock）。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 对齐 `CodeBlock`：圆角底 + 逐行文本；行高按 `bodySmall` 字号派生。
#[allow(non_snake_case)]
#[composable]
pub fn CodeBlock(modifier: Modifier, code: &str) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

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
            rustmp_call!(CodeBlock, Modifier::new().offset(0.0_f32, 0.0_f32).size(200.0_f32, 90.0_f32), "fn main() {\n    ok();\n}");
        });
        assert!(matches!(commands[0], DrawCmd::RRect { .. }));
        let all = texts(&commands);
        assert!(all.contains(&"fn main() {".to_string()));
        assert!(all.contains(&"    ok();".to_string()));
    }
}
