//! VS 2018 式停靠系统的实现模块：契约层（`dock_model`）、布局树与几何
//! （`dock_node`）、面板注册表（`dock_registry`）、运行时模型/状态机/持久化
//! （`dock_state`：模型 / 注册表 / 会话 / remember 入口）、窗口列表持久化与
//! 声明式布局 DSL（`dock_layout`）、渲染与交互层（`dock_ui`，`impl DockState`）。
//! 对外统一经 crate 根 re-export，子模块路径仅 crate 内使用。

pub mod dock_intent;
pub mod dock_layout;
pub mod dock_model;
pub mod dock_node;
pub mod dock_registry;
pub mod dock_state;
pub mod dock_ui;
