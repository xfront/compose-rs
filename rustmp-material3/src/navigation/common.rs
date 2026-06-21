//! 导航类控件共享的条目类型、单字形/配色辅助与测试工具。

use rustmp_runtime::prelude::*;

use crate::common::withAlpha;
use crate::text::estimateTextWidth;
use crate::theme::{Color, ColorScheme};

/// 导航条目（图标字形 + 标签）—— 对齐参考 `NavItem`（图标用 `DrawCmd::Text` 单字形近似）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavItem {
    pub icon: String,
    pub label: String,
}

impl NavItem {
    pub fn new(icon: impl Into<String>, label: impl Into<String>) -> Self {
        Self { icon: icon.into(), label: label.into() }
    }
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

/// 选中 / 未选中的前景与胶囊色（M3 NavigationBar / Rail 共用配色）。
pub(crate) fn navTint(scheme: &ColorScheme, selected: bool) -> (Color, Color) {
    if selected {
        (scheme.secondaryContainer, scheme.onSecondaryContainer)
    } else {
        (withAlpha(scheme.secondaryContainer, 0.0), scheme.onSurfaceVariant)
    }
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

/// 两个标准导航条目（测试工具）。
#[cfg(test)]
pub(crate) fn items() -> Vec<NavItem> {
    vec![NavItem::new("⌂", "Home"), NavItem::new("⚙", "Settings")]
}
