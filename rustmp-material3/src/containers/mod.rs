//! Material3 容器与条状组件：Surface / Card / Divider / Badge / TopAppBar / NavigationBar / Snackbar。
//!
//! 每个控件独立成文件；共享的 Card 变体/token 与工具函数见 `common`。

mod badge;
mod card;
mod common;
mod divider;
mod navigation_bar;
mod panel;
mod snackbar;
mod surface;
mod top_app_bar;

pub use badge::Badge;
pub use card::Card;
pub use common::{CardDefaults, CardVariant, contentOverlay};
pub use divider::Divider;
pub use navigation_bar::{
    NavigationBar, NavigationBarItemColors, NavigationBarItemDefaults,
};
pub use panel::Panel;
pub use snackbar::Snackbar;
pub use surface::Surface;
pub use top_app_bar::TopAppBar;
