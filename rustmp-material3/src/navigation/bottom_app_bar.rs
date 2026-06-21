//! `BottomAppBar`：底部操作栏容器 + 内容闭包。

use rustmp_runtime::prelude::*;

use crate::common::drawContainer;
use crate::theme::{currentColorScheme, currentShapes};

/// 对齐 `BottomAppBar`：底部操作栏容器 + 内容闭包。
#[allow(non_snake_case)]
#[composable]
pub fn BottomAppBar(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    content: impl FnOnce(),
) {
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
            rustmp_call!(BottomAppBar, 0.0_f32, 0.0_f32, 400.0_f32, 64.0_f32, || {
                rustmp_call!(crate::text::Text, "bar".to_string(), 20.0_f32, 20.0_f32, Default::default());
            });
        });
        assert!(matches!(commands[0], DrawCmd::RRect { .. }));
        assert!(texts(&commands).iter().any(|t| t == "bar"));
    }
}
