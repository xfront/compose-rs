//! `material2`：`androidx.compose.material`（Material 2）有、而 `androidx.compose.material3`
//! 没有的公开组件与状态机。
//!
//! 对齐 KMP `compose/material/material/src/commonMain/kotlin/androidx/compose/material`：
//! * `SwipeableState` / `ThresholdConfig` / `ResistanceConfig` 等 M3 完全没有的基础设施；
//! * `BottomNavigation`、`ModalDrawer`、`BottomDrawer`、`ModalBottomSheetLayout`、
//!   `BottomSheetScaffold`、`BackdropScaffold`、`Scaffold`、`SwipeToDismiss`、
//!   `BadgedBox`、`DropdownMenu`、`PullRefreshIndicator` 等 M2 形态控件（M3 只有改名或重设计版本）。
//!
//! **主题不移植 M2 的 `Colors` / 内容强调 alpha / elevation overlay**：颜色、排版、形状
//! 一律复用本 crate 的 `ColorScheme` / `Typography` / `Shapes`。外观走 `DrawCmd` 近似；
//! 交互由控件内部经 `EventModifier` / `Composer::registerPointer` 自登记，状态句柄持有 `MutableState`。

mod common;
mod swipeable;
mod bottom_navigation;
mod badged_box;
mod dropdown_menu;
mod drawer;
mod sheets;
mod scaffold;
mod backdrop;
mod swipe_to_dismiss;
mod pull_refresh;
mod legacy;

pub use common::*;
pub use swipeable::*;
pub use bottom_navigation::*;
pub use badged_box::*;
pub use dropdown_menu::*;
pub use drawer::*;
pub use sheets::*;
pub use scaffold::*;
pub use backdrop::*;
pub use swipe_to_dismiss::*;
pub use pull_refresh::*;
pub use legacy::*;
