//! `BottomSheet`：顶部圆角面板 + 拖拽把手 + 内容闭包。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::theme::{currentColorScheme, currentShapes};

/// 对齐 `ModalBottomSheet`：顶部圆角面板 + 拖拽把手 + 内容闭包。
#[allow(non_snake_case)]
#[composable]
pub fn BottomSheet(modifier: Modifier, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    drawRRect(&composer, x, y, width, height, currentShapes().extraLarge.radius(width, height), scheme.surfaceContainerLow);
    // 拖拽把手。
    let handleWidth = 32.0;
    let handleHeight = 4.0;
    drawRRect(
        &composer,
        x + (width - handleWidth) / 2.0,
        y + 12.0,
        handleWidth,
        handleHeight,
        handleHeight / 2.0,
        scheme.outlineVariant,
    );
    content();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::common::{render, texts};
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn bottom_sheet_runs_content() {
        let commands = render(|| {
            rustmp_call!(BottomSheet, Modifier::new().offset(0.0_f32, 0.0_f32).size(400.0_f32, 200.0_f32), || {
                rustmp_call!(crate::text::Text, Modifier::new().offset(20.0_f32, 40.0_f32), "sheet body".to_string(), Default::default());
            });
        });
        // 面板 + 把手 + 内容文本。
        assert!(matches!(commands[0], DrawCmd::RRect { .. }));
        assert!(texts(&commands).iter().any(|t| t == "sheet body"));
    }
}
