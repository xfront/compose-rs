//! 反馈类控件共享的语义类别、单字形图标绘制与测试工具。

use rustmp_runtime::prelude::*;

use crate::text::estimateTextWidth;
use crate::theme::{Color, ColorScheme};

/// 反馈语义类别 —— 对齐参考 `AlertKind`（info / success / warning / error）。
///
/// 主题色板没有独立的 success/warning 角色，故 error 走 `error` 系列 token，其余用
/// 固定的 Material baseline 强调色近似，容器统一落在中性表面。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertKind {
    Info,
    Success,
    Warning,
    Error,
}

impl AlertKind {
    /// 图标 / 标题强调色。
    pub fn accent(self, scheme: &ColorScheme) -> Color {
        match self {
            AlertKind::Info => scheme.primary,
            AlertKind::Success => [0.18, 0.49, 0.20, 1.0],
            AlertKind::Warning => [0.72, 0.53, 0.04, 1.0],
            AlertKind::Error => scheme.error,
        }
    }

    /// 容器底色（error 用 errorContainer，其余中性表面容器）。
    pub fn container(self, scheme: &ColorScheme) -> Color {
        match self {
            AlertKind::Error => scheme.errorContainer,
            _ => scheme.surfaceContainerHigh,
        }
    }

    /// 正文前景色。
    pub fn content(self, scheme: &ColorScheme) -> Color {
        match self {
            AlertKind::Error => scheme.onErrorContainer,
            _ => scheme.onSurface,
        }
    }

    /// 单字形图标（`DrawCmd::Text` 无矢量图元，用 Unicode 近似）。
    pub fn icon(self) -> &'static str {
        match self {
            AlertKind::Info => "ℹ",
            AlertKind::Success => "✓",
            AlertKind::Warning => "⚠",
            AlertKind::Error => "✕",
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::lightColorScheme;

    #[test]
    fn alert_kind_maps_roles() {
        let scheme = lightColorScheme();
        assert_eq!(AlertKind::Error.container(&scheme), scheme.errorContainer);
        assert_eq!(AlertKind::Info.accent(&scheme), scheme.primary);
        assert_eq!(AlertKind::Success.icon(), "✓");
    }
}
