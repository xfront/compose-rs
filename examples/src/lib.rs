//! 示例 crate：story 的平台无关 AppRoot + 宏行为验证模块。

#![allow(non_snake_case, dead_code, unused_variables)]

extern crate self as examples;

#[path = "../story/common.rs"]
pub mod common;
#[path = "../story/pages/mod.rs"]
pub mod pages;
#[path = "../story/prelude.rs"]
pub mod prelude;
#[path = "../story/shell.rs"]
pub mod shell;

pub mod platform_story;
pub mod story_app;
pub mod story_i18n;
pub mod story_mvi;

pub use story_app::App;

#[cfg(not(any(
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_env = "ohos"
)))]
pub use rustmp::desktop::DesktopApp;
pub use rustmp::material3::Text;
