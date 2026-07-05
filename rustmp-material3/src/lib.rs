//! rustmp-material3：对齐 `androidx.compose.material3` 的主题与组件层。
//!
//! 主题数据（ColorScheme / Typography / Shapes）按 KMP baseline tokens 移植；
//! 组件外观通过 `DrawCmd::{Rect, RRect, Text}` 近似，交互态来自
//! `rustmp_foundation::MutableInteractionSource`。字体族、字重、字距与圆角路径在
//! 当前渲染原语下只能保留为样式数据或近似实现。

#![allow(non_snake_case)]

pub use rustmp_runtime as runtime;
pub use rustmp_foundation as foundation;
pub use rustmp_ui as ui;

pub mod theme;
pub mod text;
pub mod common;
pub mod buttons;
pub mod containers;
pub mod selection;
pub mod progress;
pub mod field;
pub mod feedback;
pub mod scrollbar;
pub mod navigation;
pub mod data;
pub mod basic;
pub mod ribbon;
pub mod charts;
/// Material 2 有、Material 3 没有的组件与状态机（主题仍复用 material3）。
pub mod material2;

pub use theme::*;
pub use text::{Text, TextWithCurrentStyle, estimateTextWidth};
pub use buttons::*;
pub use containers::*;
pub use selection::*;
pub use progress::*;
pub use field::*;
pub use feedback::*;
pub use navigation::*;
pub use data::*;
pub use charts::*;
pub use basic::*;
pub use ribbon::*;
pub use material2::*;

#[cfg(feature = "macros")]
pub use rustmp_macros::{
    composable, rustmp_call, rustmp_call_default, stable, Compose, ComposeWith, Stable,
};

pub mod prelude {
    pub use rustmp_runtime::prelude::*;
    // KMP 风格 Modifier 事件链：clickable / pointerInput / onKeyEvent / draggable / etc.
    pub use rustmp_ui::{
        Alignment, Arrangement, BoxScope, BoxWithModifier, Canvas, Clickable, Column, ColumnScope,
        DragOrientation, DragUpdate, DrawContext, DrawScope, EventModifier, EventModifierElement,
        HorizontalAlignment, HorizontalArrangement, LayoutBox, Modifier, Row, RowScope, Spacer,
        VerticalAlignment, VerticalArrangement,
    };
    pub use rustmp_foundation::CrossAlignment;
    pub use rustmp_foundation::{
        collectIsFocusedAsState, collectIsHoveredAsState, collectIsPressedAsState,
        mutableInteractionSourceOf, rememberScrollState, InteractionSource, MutableInteractionSource,
        ScrollDirection, ScrollIndicatorState, ScrollState,
    };
    pub use crate::theme::*;
    pub use crate::text::{Text, TextWithCurrentStyle};
    pub use crate::buttons::*;
    pub use crate::containers::*;
    pub use crate::selection::*;
    pub use crate::progress::*;
    pub use crate::field::*;
    pub use crate::feedback::*;
    pub use crate::scrollbar::*;
    pub use crate::navigation::*;
    pub use crate::data::*;
    pub use crate::charts::*;
    pub use crate::basic::*;
    pub use crate::ribbon::*;
    pub use crate::material2::*;
    #[cfg(feature = "macros")]
    pub use rustmp_macros::{
        composable, rustmp_call, rustmp_call_default, stable, Compose, ComposeWith, Stable,
    };
}
