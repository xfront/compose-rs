//! 原生平台对话框入口。
//!
//! 统一经 [`crate::platform::services::file_dialog`] 提供：
//! - [`NativeDialog`]：builder 参数 + 类型化结果 + 文件/文件夹/消息框；
//! - 老的 `open_file` / `open_files` / `save_file` / `open_folder` 保持兼容（折叠成 `None`）。
//!
//! 异步 `*_async` 变体把阻塞调用放到后台线程，结果经主线程任务队列回传，可在回调里直接
//! 更新 `MutableState`。旧文档里的 `compose::platform::Dialog::*` 大小写有误，实际模块名是
//! `compose::platform::dialog`。

pub use crate::platform::services::error::{ErrorKind, Result as DialogResult, ServiceError};
pub use crate::platform::services::file_dialog::{
    FileFilter, NativeDialog, NativeMessageButtons, NativeMessageLevel, NativeMessageResult,
    open_file, open_files, open_folder, save_file,
};
