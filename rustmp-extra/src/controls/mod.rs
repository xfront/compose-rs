//! story 自绘控件的标准控件层：选择、取色、日期、命令与 Ribbon 交互包装。
//!
//! 全部控件遵循同一范式：状态由句柄持有，控件内部用 `EventModifier` 自登记交互，
//! 调用方只传入状态与行为回调，不再在外壳手写命中 / 状态写入。

mod common;
mod command;
mod content;
mod pickers;
mod ribbon;
mod selection;

pub use command::{Chat, ChatMessage, CommandPalette, DiffLine, DiffView};
pub use content::{Markdown, MarkdownBlock};
pub use pickers::{
    Calendar, CalendarState, ColorPicker, ColorPickerState, DatePicker, DatePickerState,
    TimePicker, TimePickerState,
};
pub use ribbon::{RibbonState, RibbonWithState};
pub use selection::{ButtonGroup, ComboBox, ComboBoxState, Rating};
