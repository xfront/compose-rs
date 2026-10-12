//! story 各模块共享的导入面：material3 控件 + 运行时原语 + 停靠引擎类型 + MVI 语义。

#![allow(unused_imports)]

// material3 门面：Text / Panel / 各控件、主题、DrawCmd / Composer / MutableState / 宏。
pub use rustmp::material3::prelude::*;
pub use rustmp::material3::theme::{darkColorScheme, lightColorScheme};
pub use rustmp::foundation::rememberScrollState;
pub use rustmp::runtime::prelude::{launchedEffect, remember, sideEffect};
pub use rustmp::runtime::runtime::enterComposer;
pub use rustmp::ui::EventModifier;

// 停靠引擎：布局树 / 状态 / 渲染会话 / 面板注册 / 几何类型。
pub use rustmp::extra::{
    DockTheme, NodeIdGenerator, rememberDockState, rememberDockStateWith, DockArea, DockModel,
    DockNode, DockRect, DockState, DockableOptions, DockingTheme,
    PanelId, SplitOrientation, TabPreference,
};

// 导航 / 视频（平台页复用现有引擎句柄）。
pub use rustmp::extra::{
    dialog_metadata, dispatch_back, NavBackStack, NavDisplay, NavEntry, NavTransition, NavUi,
    VideoPlayerWidget, VideoUi,
};

// story 自绘控件已抽成 extra 标准控件：状态与交互在控件内部自洽。
pub use rustmp::extra::{
    ButtonGroup, Calendar, CalendarState, Chat, ChatMessage, ColorPicker, ColorPickerState,
    ComboBox, ComboBoxState, CommandPalette, DatePicker, DatePickerState, DiffLine, DiffView,
    Markdown, MarkdownBlock, Rating, RibbonState, RibbonWithState, TimePicker, TimePickerState,
};

// 窗口 / 事件循环（main 与平台页使用）。
#[cfg(not(any(
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_env = "ohos"
)))]
pub use rustmp::desktop::{
    drainAppActions, postAppAction, winit, ComponentButton, DesktopApp, EventLoop, TrayConfig,
    TrayHandle, WheelDelta, WindowConfig, WindowEventComponent,
};
pub use rustmp::ui::window::DialogProperties;

// MVI 语义：Intent / Click / 命中测试。
pub use examples::story_mvi::{nextCheckboxState, sliderValueAt, StoryIntent};
