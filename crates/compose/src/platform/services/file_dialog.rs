//! 原生系统对话框：统一 `NativeDialog` 抽象（对齐 flutter-rs 的 Options 聚合，但不阻塞 GUI）。
//!
//! - **阻塞 API**：`NativeDialog::pick_file` / `save_file` / `open_folder` / `message_box`，
//!   桌面用 `rfd` 弹真实系统对话框；非桌面返回 `ServiceError::Unavailable`。
//! - **异步 API**：`*_async` 变体在后台线程调用阻塞 API，结果经
//!   `compose::runtime::post_to_main` 回到主线程后执行回调，回调内可安全读写 `MutableState`。
//! - 老的 `open_file` / `open_files` / `save_file` / `open_folder` 自由函数保留为薄封装，
//!   取消与错误统一折叠成 `None`（新代码建议用 `NativeDialog` 的类型化结果）。
//!
//! 与 flutter-rs 的取舍：借鉴其 `FileDialogOptions { title, initial_directory, filters,
//! suggested_name }` 聚合结构和过滤器约定（扩展名不含点），但不照搬同步阻塞调用与
//! `Option<String>` 三义合一；取消用 `ErrorKind::Cancelled`，平台缺口用 `ErrorKind::Unavailable`。

use std::path::{Path, PathBuf};

use crate::platform::services::error::{ErrorKind, Result, ServiceError};

/// 桌面后端条件：非 wasm / Android / iOS / OHOS。
macro_rules! cfg_desktop {
    ($($item:item)*) => {
        $(
            #[cfg(all(
                not(target_arch = "wasm32"),
                not(target_os = "android"),
                not(target_os = "ios"),
                not(target_env = "ohos")
            ))]
            $item
        )*
    };
}

/// 非桌面后端条件。
macro_rules! cfg_other {
    ($($item:item)*) => {
        $(
            #[cfg(any(
                target_arch = "wasm32",
                target_os = "android",
                target_os = "ios",
                target_env = "ohos"
            ))]
            $item
        )*
    };
}

/// 文件过滤器（跨平台共用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFilter {
    /// 过滤器显示名（如 `"图片"`）。
    pub name: String,
    /// 扩展名列表（不含点，如 `["png", "jpg"]`）。
    pub extensions: Vec<String>,
}

impl FileFilter {
    /// 构造过滤器。
    pub fn new(name: &str, extensions: &[&str]) -> Self {
        Self {
            name: name.to_string(),
            extensions: extensions.iter().map(|s| s.to_string()).collect(),
        }
    }
}

/// 原生对话框参数（对齐 flutter-rs `FileDialogOptions`，字段可按需留空）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeDialog {
    /// 对话框标题。
    pub title: String,
    /// 初始目录；空则交给系统默认位置。
    pub initial_directory: Option<PathBuf>,
    /// 文件类型过滤器。
    pub filters: Vec<FileFilter>,
    /// 保存对话框的建议文件名。
    pub suggested_name: Option<String>,
}

impl Default for NativeDialog {
    fn default() -> Self {
        Self {
            title: "选择文件".to_string(),
            initial_directory: None,
            filters: Vec::new(),
            suggested_name: None,
        }
    }
}

impl NativeDialog {
    /// 新建默认对话框。
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置标题（builder 风格）。
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// 设置初始目录。
    pub fn initial_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.initial_directory = Some(dir.into());
        self
    }

    /// 追加一个文件类型过滤器。
    pub fn filter(mut self, filter: FileFilter) -> Self {
        self.filters.push(filter);
        self
    }

    /// 批量设置过滤器。
    pub fn filters(mut self, filters: impl IntoIterator<Item = FileFilter>) -> Self {
        self.filters = filters.into_iter().collect();
        self
    }

    /// 设置保存对话框的建议文件名。
    pub fn suggested_name(mut self, name: impl Into<String>) -> Self {
        self.suggested_name = Some(name.into());
        self
    }

    /// 选择一个文件；取消返回 `ErrorKind::Cancelled`。
    pub fn pick_file(&self) -> Result<PathBuf> {
        backend::pick_file(self)
    }

    /// 选择多个文件；取消返回 `ErrorKind::Cancelled`。
    pub fn pick_files(&self) -> Result<Vec<PathBuf>> {
        backend::pick_files(self)
    }

    /// 选择保存路径；取消返回 `ErrorKind::Cancelled`。
    pub fn save_file(&self) -> Result<PathBuf> {
        backend::save_file(self)
    }

    /// 选择文件夹；取消返回 `ErrorKind::Cancelled`。
    pub fn pick_folder(&self) -> Result<PathBuf> {
        backend::pick_folder(self)
    }

    /// 后台弹原生对话框，结果回主线程后调用 `on_result`。
    pub fn pick_file_async(
        &self,
        on_result: impl FnOnce(Result<PathBuf>) + Send + 'static,
    ) {
        let dialog = self.clone();
        backend::spawn(move || dialog.pick_file(), on_result);
    }

    /// 多选版本，回调语义同 [`Self::pick_file_async`]。
    pub fn pick_files_async(
        &self,
        on_result: impl FnOnce(Result<Vec<PathBuf>>) + Send + 'static,
    ) {
        let dialog = self.clone();
        backend::spawn(move || dialog.pick_files(), on_result);
    }

    /// 保存版本，回调语义同 [`Self::pick_file_async`]。
    pub fn save_file_async(
        &self,
        on_result: impl FnOnce(Result<PathBuf>) + Send + 'static,
    ) {
        let dialog = self.clone();
        backend::spawn(move || dialog.save_file(), on_result);
    }

    /// 文件夹版本，回调语义同 [`Self::pick_file_async`]。
    pub fn pick_folder_async(
        &self,
        on_result: impl FnOnce(Result<PathBuf>) + Send + 'static,
    ) {
        let dialog = self.clone();
        backend::spawn(move || dialog.pick_folder(), on_result);
    }

    /// 显示原生消息框，返回用户按下的按钮；非桌面返回 `ErrorKind::Unavailable`。
    pub fn message_box(
        &self,
        message: &str,
        level: NativeMessageLevel,
        buttons: NativeMessageButtons,
    ) -> Result<NativeMessageResult> {
        backend::message_box(self, message, level, buttons)
    }

    /// 异步消息框，回调语义同 [`Self::pick_file_async`]。
    pub fn message_box_async(
        &self,
        message: impl Into<String>,
        level: NativeMessageLevel,
        buttons: NativeMessageButtons,
        on_result: impl FnOnce(Result<NativeMessageResult>) + Send + 'static,
    ) {
        let dialog = self.clone();
        let message = message.into();
        backend::spawn(
            move || dialog.message_box(&message, level, buttons),
            on_result,
        );
    }
}

/// 消息框级别（对齐 `rfd::MessageLevel`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeMessageLevel {
    Info,
    Warning,
    Error,
}

/// 消息框按钮组合（对齐 `rfd::MessageButtons` 的标准组合）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeMessageButtons {
    Ok,
    OkCancel,
    YesNo,
    YesNoCancel,
}

/// 消息框结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeMessageResult {
    Ok,
    Cancel,
    Yes,
    No,
}

fn cancelled() -> ServiceError {
    ServiceError::cancelled()
}

fn unavailable() -> ServiceError {
    ServiceError::unavailable("native dialog is not available on this platform")
}

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

cfg_desktop! {
    mod backend {
        use super::*;

        fn file_dialog(dialog: &NativeDialog) -> rfd::FileDialog {
            let mut d = rfd::FileDialog::new();
            if !dialog.title.is_empty() {
                d = d.set_title(&dialog.title);
            }
            if let Some(dir) = &dialog.initial_directory {
                d = d.set_directory(dir);
            }
            for f in &dialog.filters {
                d = d.add_filter(&f.name, &f.extensions);
            }
            if let Some(name) = &dialog.suggested_name {
                d = d.set_file_name(name);
            }
            d
        }

        pub(super) fn pick_file(dialog: &NativeDialog) -> Result<PathBuf> {
            file_dialog(dialog).pick_file().ok_or_else(cancelled)
        }

        pub(super) fn pick_files(dialog: &NativeDialog) -> Result<Vec<PathBuf>> {
            file_dialog(dialog).pick_files().ok_or_else(cancelled)
        }

        pub(super) fn save_file(dialog: &NativeDialog) -> Result<PathBuf> {
            file_dialog(dialog).save_file().ok_or_else(cancelled)
        }

        pub(super) fn pick_folder(dialog: &NativeDialog) -> Result<PathBuf> {
            file_dialog(dialog).pick_folder().ok_or_else(cancelled)
        }

        pub(super) fn message_box(
            dialog: &NativeDialog,
            message: &str,
            level: NativeMessageLevel,
            buttons: NativeMessageButtons,
        ) -> Result<NativeMessageResult> {
            let level = match level {
                NativeMessageLevel::Info => rfd::MessageLevel::Info,
                NativeMessageLevel::Warning => rfd::MessageLevel::Warning,
                NativeMessageLevel::Error => rfd::MessageLevel::Error,
            };
            let buttons = match buttons {
                NativeMessageButtons::Ok => rfd::MessageButtons::Ok,
                NativeMessageButtons::OkCancel => rfd::MessageButtons::OkCancel,
                NativeMessageButtons::YesNo => rfd::MessageButtons::YesNo,
                NativeMessageButtons::YesNoCancel => rfd::MessageButtons::YesNoCancel,
            };
            let result = rfd::MessageDialog::new()
                .set_title(&dialog.title)
                .set_description(message)
                .set_level(level)
                .set_buttons(buttons)
                .show();
            Ok(match result {
                rfd::MessageDialogResult::Yes => NativeMessageResult::Yes,
                rfd::MessageDialogResult::No => NativeMessageResult::No,
                rfd::MessageDialogResult::Cancel => NativeMessageResult::Cancel,
                rfd::MessageDialogResult::Ok | rfd::MessageDialogResult::Custom(_) => {
                    NativeMessageResult::Ok
                }
            })
        }

        pub(super) fn spawn<R, F>(f: F, on_result: impl FnOnce(Result<R>) + Send + 'static)
        where
            R: Send + 'static,
            F: FnOnce() -> Result<R> + Send + 'static,
        {
            std::thread::spawn(move || {
                let result = f();
                crate::runtime::post_to_main(move || on_result(result));
            });
        }
    }
}

cfg_other! {
    mod backend {
        use super::*;

        pub(super) fn pick_file(_dialog: &NativeDialog) -> Result<PathBuf> {
            Err(unavailable())
        }

        pub(super) fn pick_files(_dialog: &NativeDialog) -> Result<Vec<PathBuf>> {
            Err(unavailable())
        }

        pub(super) fn save_file(_dialog: &NativeDialog) -> Result<PathBuf> {
            Err(unavailable())
        }

        pub(super) fn pick_folder(_dialog: &NativeDialog) -> Result<PathBuf> {
            Err(unavailable())
        }

        pub(super) fn message_box(
            _dialog: &NativeDialog,
            _message: &str,
            _level: NativeMessageLevel,
            _buttons: NativeMessageButtons,
        ) -> Result<NativeMessageResult> {
            Err(unavailable())
        }

        pub(super) fn spawn<R, F>(_f: F, on_result: impl FnOnce(Result<R>) + Send + 'static)
        where
            R: Send + 'static,
            F: FnOnce() -> Result<R> + Send + 'static,
        {
            crate::runtime::post_to_main(move || on_result(Err(unavailable())));
        }
    }
}

/// 兼容旧 API：打开单个文件，取消/失败返回 `None`。
pub fn open_file(title: &str, filters: &[FileFilter]) -> Option<String> {
    NativeDialog::new()
        .title(title)
        .filters(filters.iter().cloned())
        .pick_file()
        .ok()
        .map(|p| path_to_string(&p))
}

/// 兼容旧 API：打开多个文件，取消/失败返回空 `Vec`。
pub fn open_files(title: &str, filters: &[FileFilter]) -> Vec<String> {
    NativeDialog::new()
        .title(title)
        .filters(filters.iter().cloned())
        .pick_files()
        .unwrap_or_default()
        .iter()
        .map(|p| path_to_string(p))
        .collect()
}

/// 兼容旧 API：保存文件，取消/失败返回 `None`。
pub fn save_file(title: &str, filters: &[FileFilter]) -> Option<String> {
    NativeDialog::new()
        .title(title)
        .filters(filters.iter().cloned())
        .save_file()
        .ok()
        .map(|p| path_to_string(&p))
}

/// 兼容旧 API：选择文件夹，取消/失败返回 `None`。
pub fn open_folder(title: &str) -> Option<String> {
    NativeDialog::new()
        .title(title)
        .pick_folder()
        .ok()
        .map(|p| path_to_string(&p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_keeps_all_options() {
        let d = NativeDialog::new()
            .title("保存快照")
            .initial_dir("/tmp")
            .filter(FileFilter::new("PNG", &["png"]))
            .suggested_name("frame.png");
        assert_eq!(d.title, "保存快照");
        assert_eq!(d.initial_directory.as_deref(), Some(Path::new("/tmp")));
        assert_eq!(d.filters, vec![FileFilter::new("PNG", &["png"])]);
        assert_eq!(d.suggested_name.as_deref(), Some("frame.png"));
    }

    #[test]
    fn filter_extensions_are_stored_without_dot() {
        let f = FileFilter::new("图片", &["png", "jpg"]);
        assert_eq!(f.name, "图片");
        assert_eq!(f.extensions, vec!["png".to_string(), "jpg".to_string()]);
    }

    #[test]
    fn default_dialog_has_non_empty_title() {
        assert!(!NativeDialog::new().title.is_empty());
    }

    #[test]
    fn cancelled_error_uses_service_error_kind() {
        assert_eq!(cancelled().kind, ErrorKind::Cancelled);
        assert_eq!(unavailable().kind, ErrorKind::Unavailable);
    }
}
