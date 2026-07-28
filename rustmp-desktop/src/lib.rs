//! desktop 宿主：只保留多窗口、原生装饰与模态语义。
//!
//! winit 事件循环、wgpu/valo 渲染、字体/文本、剪贴板与帧调度均在
//! `rustmp-platform`，与 Web/Android/iOS/OHOS 共用；本 crate 仅实现
//! `WinitSceneHost` 的多窗口部分并做兼容重导出。

#![allow(non_snake_case)]

mod app;
mod application;
mod interaction;
mod key;
mod window;
mod window_actions;
mod window_components;
mod tray;

pub use app::DesktopApp;
pub use key::{interactionKeyFrom, interactionKeyWithModifiers};
pub use window::{
    DialogModalityType, DialogProperties, DialogState, WindowConfig, WindowContent,
    WindowEventHandler, WindowPlacement, WindowPosition, WindowState,
};

pub use tray::{
    TrayAction, TrayConfig, TrayHandle, TrayMenuItem, TRAY_HIDE, TRAY_QUIT, TRAY_SHOW,
};
pub use window_actions::{drainAppActions, postAppAction, AppAction};
pub use window_components::{
    componentRegistry, ComponentButton, ComponentRegistry, WheelDelta, WindowEventComponent,
};

// 共享实现归 rustmp-platform；desktop 只做兼容重导出。
pub use rustmp_platform::{
    defaultFontCollection, initTextContext, minWakeDelay, GpuRenderer, SystemClipboard, WinitApp,
    WinitSceneHost,
};
pub use rustmp_platform::{valo, wgpu, winit};
pub use rustmp_platform::EventLoop;
