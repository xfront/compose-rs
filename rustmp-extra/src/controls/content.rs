//! 内容展示类额外控件：轻量 Markdown 排版。

use rustmp_ui::Modifier;
use rustmp_material3::theme::currentColorScheme;
use rustmp_runtime::prelude::*;

use super::common::Paint;

/// Markdown 块级元素（本工程渲染原语下的轻量近似）。
#[derive(Clone, Debug)]
pub enum MarkdownBlock {
    Title(String),
    Heading(String),
    Bullet(String),
    Code(String),
}

impl MarkdownBlock {
    pub fn title(text: impl Into<String>) -> Self {
        Self::Title(text.into())
    }

    pub fn heading(text: impl Into<String>) -> Self {
        Self::Heading(text.into())
    }

    pub fn bullet(text: impl Into<String>) -> Self {
        Self::Bullet(text.into())
    }

    pub fn code(text: impl Into<String>) -> Self {
        Self::Code(text.into())
    }
}

/// 轻量 Markdown 控件：按块类型排版标题 / 段落 / 列表 / 代码块。
#[allow(non_snake_case)]
#[composable]
pub fn Markdown(modifier: Modifier, blocks: &[MarkdownBlock]) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let mut cursor = y + 50.0;
    for block in blocks {
        match block {
            MarkdownBlock::Title(text) => {
                Paint::text(&composer, x + 18.0, cursor, text.clone(), 22.0, scheme.onSurface);
                cursor += 32.0;
            }
            MarkdownBlock::Heading(text) => {
                Paint::text(&composer, x + 18.0, cursor, text.clone(), 17.0, scheme.primary);
                cursor += 28.0;
            }
            MarkdownBlock::Bullet(text) => {
                Paint::text(
                    &composer,
                    x + 18.0,
                    cursor,
                    format!("- {text}"),
                    12.5,
                    scheme.onSurfaceVariant,
                );
                cursor += 22.0;
            }
            MarkdownBlock::Code(text) => {
                Paint::rect(&composer, x + 18.0, cursor, width - 36.0, 56.0, scheme.surfaceContainerHigh);
                Paint::text(&composer, x + 28.0, cursor + 20.0, text.clone(), 12.0, scheme.onSurface);
                cursor += 66.0;
            }
        }
    }
}
