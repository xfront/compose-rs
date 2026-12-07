//! compose 门面：业务侧只依赖本 crate（lib 名 `compose`）。
//!
//! - 核心 API 从 `compose-core`（rustmp）按模块转发；
//! - `compose_material::widgets` 挂到 `compose::material::widgets`；
//! - 控件源码仍留在 `compose-material` crate，既没有移动，也没有 `#[path]`。

pub use compose_core::{
    animation, applier, application, async_rt, cursor, foundation, gesture, input_router, layout,
    modifier_node, palette, platform, prelude, render, runtime, semantics, slot_table, snapshot,
    subcompose, ui,
};
pub use compose_core::raw_input;
pub use compose_core::render::*;

#[cfg(feature = "macros")]
pub use compose_macros::{composable, compose_call, Compose};

#[cfg(feature = "material")]
pub mod material {
    pub use compose_core::material::*;
    pub use compose_material::{nav3, tokens};

    pub mod widgets {
        pub use compose_material::widgets::*;
    }
}

#[cfg(feature = "material")]
pub use compose_material::widgets::OverlayHost;

/// 把 Material 控件的输入处理函数登记到核心输入路由（应用启动前调用一次）。
#[cfg(feature = "material")]
pub fn install_router() {
    compose_material::install_router();
}
