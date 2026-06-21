//! Material3 反馈类控件（绝对坐标近似的子集）。
//!
//! 每个控件独立成文件；共享的 [`AlertKind`] 语义类别、单字形图标绘制与测试工具见 `common`。

mod alert_dialog;
mod banner;
mod bottom_sheet;
mod common;
mod empty_state;
mod hover_card;
mod inline_alert;
mod notification;
mod popover;
mod shimmer_placeholder;
mod skeleton;
mod skeleton_text;
mod snackbar_host;
mod spinner;
mod tooltip;

pub use alert_dialog::AlertDialog;
pub use banner::Banner;
pub use bottom_sheet::BottomSheet;
pub use common::AlertKind;
pub use empty_state::EmptyState;
pub use hover_card::HoverCard;
pub use inline_alert::InlineAlert;
pub use notification::{Notification, NotificationData, NotificationStack};
pub use popover::Popover;
pub use shimmer_placeholder::ShimmerPlaceholder;
pub use skeleton::Skeleton;
pub use skeleton_text::SkeletonText;
pub use snackbar_host::{
    SnackbarData, SnackbarDuration, SnackbarHost, SnackbarHostState, SnackbarResult,
    SnackbarVisuals, rememberSnackbarHostState,
};
pub use spinner::{Spinner, SpinnerDefaults};
pub use tooltip::Tooltip;
