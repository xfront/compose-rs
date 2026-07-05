//! Material3 导航类控件（绝对坐标近似的子集）。
//!
//! 每个控件独立成文件；共享的 [`NavItem`]、单字形图标 / 配色辅助见 `common`。

mod accordion;
mod breadcrumb;
mod bottom_app_bar;
mod carousel;
mod common;
mod navigation_drawer;
mod navigation_rail;
mod pagination;
mod status_bar;
mod tab_row;
mod tabs;

pub use accordion::{Accordion, AccordionWithState};
pub use breadcrumb::Breadcrumb;
pub use bottom_app_bar::BottomAppBar;
pub use carousel::{Carousel, PageIndicator};
pub use common::NavItem;
pub use navigation_drawer::{NavigationDrawer, NavigationDrawerWithState};
pub use navigation_rail::{NavigationRail, NavigationRailWithState};
pub use pagination::{Pagination, PaginationWithState};
pub use status_bar::StatusBar;
pub use tab_row::{TabRow, TabRowWithState};
pub use tabs::{Tabs, TabsWithState};
