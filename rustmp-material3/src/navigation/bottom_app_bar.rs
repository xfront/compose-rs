//! `BottomAppBar`：底部操作栏容器 + 内容闭包。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawContainer;
use crate::theme::{currentColorScheme, currentShapes};

/// 对齐 `BottomAppBar`：底部操作栏容器 + 内容闭包。
#[allow(non_snake_case)]
#[composable]
pub fn BottomAppBar(modifier: Modifier, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        scheme.surfaceContainer,
        currentShapes().extraSmall,
        None,
        3.0,
        scheme.scrim,
    );
    content();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::common::{render, texts};
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn bottom_app_bar_runs_content() {
        let commands = render(|| {
            rustmp_call!(BottomAppBar, Modifier::new().offset(0.0_f32, 0.0_f32).size(400.0_f32, 64.0_f32), || {
                rustmp_call!(crate::text::Text, Modifier::new().offset(20.0_f32, 20.0_f32), "bar".to_string(), Default::default());
            });
        });
        assert!(matches!(commands[0], DrawCmd::RRect { .. }));
        assert!(texts(&commands).iter().any(|t| t == "bar"));
    }
}
