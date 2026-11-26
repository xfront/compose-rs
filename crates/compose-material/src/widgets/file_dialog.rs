//! 系统文件对话框的 Material 兼容层。
//!
//! 真正的实现已收口到 `compose::platform::dialog::NativeDialog`：Options 聚合、类型化结果、
//! 主线程回调、消息框与多文件/保存/文件夹选择都在那里。本模块保留旧函数签名，并转发
//! `FileFilter` / `NativeDialog` 等类型，避免调用方迁移成本。

pub use compose::platform::dialog::{
    FileFilter, NativeDialog, NativeMessageButtons, NativeMessageLevel, NativeMessageResult,
};

use std::path::PathBuf;

/// 打开单个文件（兼容旧 API）：取消 / 错误统一折叠为 `None`。
///
/// 回调在主线程执行，可安全写 `MutableState`；需要区分取消与平台不支持请直接用
/// [`NativeDialog::pick_file_async`]。
pub fn open_file_dialog(
    title: &str,
    filters: &[FileFilter],
    on_result: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
    NativeDialog::new()
        .title(title)
        .filters(filters.iter().cloned())
        .pick_file_async(move |result| on_result(result.ok()));
}

/// 便捷封装：打开「图片」文件对话框（png/jpg/jpeg/gif/bmp/webp）。
pub fn open_image_dialog(on_result: impl FnOnce(Option<PathBuf>) + Send + 'static) {
    open_file_dialog(
        "打开图片",
        &[FileFilter::new(
            "图片",
            &["png", "jpg", "jpeg", "gif", "bmp", "webp"],
        )],
        on_result,
    );
}
