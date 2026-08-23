//! 命令与内容展示类额外控件：CommandPalette / DiffView / Chat。
//!
//! 这些控件的点击行为通过 `Rc<dyn Fn>` 由调用方注入；事件登记仍在控件内部完成，
//! 调用方不需要在 story 外壳手写命中区域。

use rustmp_ui::Modifier;
use std::rc::Rc;

use rustmp_material3::field::{InputFieldState, SearchInput};
use rustmp_material3::theme::currentColorScheme;
use rustmp_runtime::prelude::*;
use rustmp_ui::EventModifier;

use super::common::Paint;

/// 命令搜索面板：输入框状态由 `InputFieldState` 持有，命令点击通过回调注入。
#[allow(non_snake_case)]
#[composable]
pub fn CommandPalette(modifier: Modifier, field: InputFieldState, commands: &[String], on_command: Rc<dyn Fn(usize)>) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    rustmp_call!(SearchInput, Modifier::new().offset(x, y).size(width, 40.0), field, "Type a command…".to_string());
    for (index, command) in commands.iter().enumerate() {
        let rowY = y + 52.0 + index as f32 * 26.0;
        Paint::text(
            &composer,
            x + 8.0,
            rowY,
            format!("⌘  {command}"),
            12.5,
            scheme.onSurfaceVariant,
        );
        let action = on_command.clone();
        EventModifier::clickable(true, move || action(index))
            .applyTo(&composer, x, rowY - 18.0, width, 24.0);
    }
}

/// 差异视图的一行：文本 + 行底色。
#[derive(Clone, Debug)]
pub struct DiffLine {
    pub text: String,
    pub color: Color,
}

impl DiffLine {
    pub fn new(text: impl Into<String>, color: Color) -> Self {
        Self { text: text.into(), color }
    }
}

/// 并排差异行视图；点击整块内容时触发回调（状态栏反馈计数等）。
#[allow(non_snake_case)]
#[composable]
pub fn DiffView(modifier: Modifier, lines: &[DiffLine], on_click: Rc<dyn Fn()>) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    for (index, line) in lines.iter().enumerate() {
        let rowY = y + index as f32 * 28.0;
        Paint::rect(&composer, x, rowY, width, 24.0, line.color);
        Paint::text(&composer, x + 8.0, rowY + 4.0, line.text.clone(), 12.0, scheme.onSurface);
    }
    EventModifier::clickable(true, move || on_click())
        .applyTo(&composer, x, y, width, (lines.len() * 28).max(1) as f32);
}

/// 聊天气泡数据。
#[derive(Clone, Debug)]
pub struct ChatMessage {
    pub mine: bool,
    pub text: String,
}

impl ChatMessage {
    pub fn new(mine: bool, text: impl Into<String>) -> Self {
        Self { mine, text: text.into() }
    }
}

/// 聊天气泡列表：左右对齐渲染，点击气泡触发回调。
#[allow(non_snake_case)]
#[composable]
pub fn Chat(modifier: Modifier, messages: &[ChatMessage], on_bubble: Rc<dyn Fn(usize)>) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    for (index, message) in messages.iter().enumerate() {
        let rowY = y + index as f32 * 44.0;
        let bubble_w = width.min(260.0);
        let bubble_x = if message.mine { x + width - bubble_w } else { x };
        Paint::rrect(
            &composer,
            bubble_x,
            rowY,
            bubble_w,
            34.0,
            10.0,
            if message.mine { scheme.primaryContainer } else { scheme.surfaceContainerHigh },
        );
        Paint::text(
            &composer,
            bubble_x + 12.0,
            rowY + 10.0,
            message.text.clone(),
            12.5,
            scheme.onSurface,
        );
        let action = on_bubble.clone();
        EventModifier::clickable(true, move || action(index))
            .applyTo(&composer, bubble_x, rowY, bubble_w, 34.0);
    }
}
