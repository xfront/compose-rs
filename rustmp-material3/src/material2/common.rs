//! `material2` 模块共享工具：绘制原语与测试辅助。
//!
//! 主题（颜色 / 排版 / 形状）一律复用 `material3` 的 `ColorScheme` / `Typography` / `Shapes`，
//! 不移植 M2 的 `Colors` / 内容强调 alpha / elevation overlay 体系。

use rustmp_runtime::prelude::*;
use crate::theme::Color;

/// M2 抽屉 / 弹层遮罩：用 M3 `scrim` token 的半透明色。
pub fn scrimColor() -> Color {
    let scheme = crate::theme::currentColorScheme();
    [scheme.scrim[0], scheme.scrim[1], scheme.scrim[2], 0.32]
}

/// 发射遮罩矩形。
pub fn drawScrim(composer: &Composer, x: f32, y: f32, width: f32, height: f32, color: Color) {
    crate::common::drawRRect(composer, x, y, width, height, 0.0, color);
}

/// 在 M3 主题下渲染一段组合，返回绘制命令（测试工具，与其它模块的 `render` 同构）。
/// 在已有 window 上组合（不重置 runtime，供带外部 `MutableState` 的交互测试使用）。
#[cfg(test)]
pub(crate) fn renderOn<F: FnOnce()>(window: WindowId, content: F) -> Vec<DrawCmd> {
    use crate::theme::{MaterialTheme, Shapes, Typography, lightColorScheme};
    use rustmp_runtime::runtime::ComposeContext;

    let context = ComposeContext;
    context.recompose(window, |_| {
        rustmp_call!(MaterialTheme, lightColorScheme(), Typography::default(), Shapes::default(), content);
    });
    context.drawCommands(window)
}

#[cfg(test)]
pub(crate) fn render<F: FnOnce()>(content: F) -> Vec<DrawCmd> {
    use rustmp_runtime::runtime::ComposeContext;

    let context = ComposeContext::new();
    let window = context.createWindow();
    renderOn(window, content)
}

#[cfg(test)]
pub(crate) fn texts(commands: &[DrawCmd]) -> Vec<String> {
    commands
        .iter()
        .filter_map(|c| match c {
            DrawCmd::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}
