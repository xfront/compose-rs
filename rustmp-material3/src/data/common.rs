//! 数据类控件共享的列表数据结构、单字形图标绘制与测试工具。

use rustmp_runtime::prelude::*;

use crate::text::estimateTextWidth;
use crate::theme::Color;

/// [`List`] / [`crate::data::ListCustom`] 的结构化数据（可选副标题 / 前后缀图标）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItemData {
    pub primary: String,
    pub secondary: Option<String>,
    pub leading: Option<String>,
    pub trailing: Option<String>,
}

/// 在 `(cx, cy)` 居中绘制单字形图标。
pub(crate) fn drawGlyph(composer: &Composer, cx: f32, cy: f32, glyph: &str, size: f32, color: Color) {
    let width = estimateTextWidth(glyph, size);
    composer.draw(DrawCmd::Text {
        x: cx - width / 2.0,
        y: cy - size / 2.0,
        text: glyph.to_string(),
        size,
        color,
    });
}

/// 在主题下渲染一段组合，返回绘制命令列表（测试工具）。
#[cfg(test)]
pub(crate) fn render<F: FnOnce()>(content: F) -> Vec<DrawCmd> {
    use crate::theme::{MaterialTheme, Shapes, Typography, lightColorScheme};
    use rustmp_runtime::runtime::ComposeContext;

    let context = ComposeContext::new();
    let window = context.createWindow();
    context.recompose(window, |_| {
        rustmp_call!(
            MaterialTheme,
            lightColorScheme(),
            Typography::default(),
            Shapes::default(),
            content
        );
    });
    context.drawCommands(window)
}

/// 抽取绘制命令里的文本内容（测试工具）。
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
