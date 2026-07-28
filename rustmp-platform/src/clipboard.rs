//! 平台剪贴板实现：桌面用 arboard，移动/Web 走宿主 channel（当前 no-op，接口已统一）。

use crate::PlatformClipboard;

#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios"),
    not(target_env = "ohos")
))]
pub struct SystemClipboard(arboard::Clipboard);

#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios"),
    not(target_env = "ohos")
))]
impl SystemClipboard {
    pub fn new() -> Option<Self> {
        arboard::Clipboard::new().ok().map(Self)
    }
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios"),
    not(target_env = "ohos")
))]
impl PlatformClipboard for SystemClipboard {
    fn get_text(&mut self) -> Option<String> {
        self.0.get_text().ok()
    }

    fn set_text(&mut self, text: &str) {
        let _ = self.0.set_text(text);
    }
}

#[cfg(any(
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_env = "ohos"
))]
pub struct SystemClipboard;

#[cfg(any(
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_env = "ohos"
))]
impl SystemClipboard {
    pub fn new() -> Option<Self> {
        Some(Self)
    }
}

#[cfg(any(
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_env = "ohos"
))]
impl PlatformClipboard for SystemClipboard {
    fn get_text(&mut self) -> Option<String> { None }
    fn set_text(&mut self, _text: &str) {}
}
