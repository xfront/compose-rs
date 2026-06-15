//! rustmp-ui：对齐 `androidx.compose.ui` 的基础 API 层。
//!
//! 纯数据层覆盖 unit/geometry/graphics/text/layout/semantics/pointer/focus/window/backhandler；
//! 绘制最终降级为 `DrawCmd`，不引入平台 Canvas、coroutines 或 Subcomposition。
//! 组件层（Button 家族 / Text / Panel / TextField）已归位 `rustmp-material3`，本 crate 不再持有。

// 对外 API 统一采用 Kotlin Multiplatform 风格的 Pascal 命名。
#![allow(non_snake_case)]

pub mod unit;
pub mod geometry;
pub mod graphics;
pub mod text;
pub mod modifier;
pub mod modifier_events;
pub mod layout;
pub mod composable_layout;
pub mod semantics;
pub mod pointer;
pub mod focus;
pub mod window;
pub mod backhandler;

pub use unit::*;
pub use geometry::*;
pub use graphics::*;
pub use text::*;
pub use modifier::*;
pub use modifier_events::*;
pub use layout::*;
pub use composable_layout::*;
pub use semantics::*;
pub use pointer::*;
pub use focus::*;
pub use window::*;
pub use backhandler::*;

/// 输入动作收敛入口；variant 按工程命名规则使用 snake_case。
/// ui 基础层的输入事件模型（`pointer::pointerEventToActions` 产出），
/// 由 `rustmp-material3` 的 TextField 消费并 re-export。
#[allow(non_camel_case_types)]
#[derive(Clone, Debug, PartialEq)]
pub enum InputActions {
    char(char),
    key(&'static str),
    commit(String),
    preedit(String),
    backspace,
    enter,
    copy,
    cut,
    paste,
    select_all,
    undo,
    redo,
    focused(bool),
    set_shift(bool),
    scroll(f32),
}

pub mod prelude {
    pub use rustmp_runtime::prelude::*;
    pub use crate::*;
}
