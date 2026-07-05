//! `Surface`：绘制容器后执行内容闭包。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawContainer;
use crate::theme::{Color, MaterialShape, currentColorScheme};

/// 对齐 `Surface`：绘制容器后执行内容闭包。
#[allow(non_snake_case)]
#[composable]
pub fn Surface(modifier: Modifier, containerColor: Color, shape: MaterialShape, border: Option<(f32, Color)>, elevation: f32, content: impl FnOnce()) {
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
        containerColor,
        shape,
        border,
        elevation,
        scheme.scrim,
    );
    content();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::containers::Divider;
    use crate::theme::{MaterialTheme, Shapes, lightColorScheme};
    use rustmp_runtime::runtime::ComposeContext;

    fn render<F: FnOnce()>(content: F) -> Vec<DrawCmd> {
        let context = ComposeContext::new();
        let window = context.createWindow();
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, lightColorScheme(), Default::default(), Shapes::default(), content);
        });
        context.drawCommands(window)
    }

    #[test]
    fn surface_draws_container_then_content() {
        let commands = render(|| {
            rustmp_call!(Surface, Modifier::new().offset(0.0_f32, 0.0_f32).size(100.0_f32, 50.0_f32), lightColorScheme().surface, MaterialShape::Medium, None, 0.0_f32, || {
                    rustmp_call!(Divider, Modifier::new().offset(0.0_f32, 0.0_f32).width(100.0_f32), 1.0_f32, [0.0, 0.0, 0.0, 1.0]);
                });
        });
        assert!(matches!(commands[0], DrawCmd::RRect { radius: 12.0, .. }));
        assert!(matches!(commands[1], DrawCmd::Rect { height, .. } if height == 1.0));
    }
}
