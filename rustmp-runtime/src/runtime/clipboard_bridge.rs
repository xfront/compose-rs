//! 剪贴板桥接：平台无关的"控件 ↔ 宿主"文本交换槽。
//!
//! material3 控件在组合期通过 [`InteractionKey::Copy`] / `Cut` / `Paste` 语义键处理剪贴板，
//! 但不能依赖具体平台。控件把"待复制文本"写入本槽、从本槽读"待粘贴文本"；宿主（desktop）
//! 在派发组合键前后用 arboard 等平台 API 与系统剪贴板对接。
//!
//! 状态挂在运行时扩展槽（与 `InteractionRegistry` 同生命周期），无新增 thread_local。

use std::cell::RefCell;

use crate::runtime::extension;

#[derive(Default)]
struct ClipboardBridge {
    /// 控件写入、宿主取走写入系统剪贴板。
    pendingCopy: Option<String>,
    /// 宿主写入、控件在 Paste 时取走。
    pendingPaste: Option<String>,
}

fn bridge() -> std::rc::Rc<RefCell<ClipboardBridge>> {
    extension::<ClipboardBridge>()
}

/// 控件请求复制 / 剪切：把文本交给宿主写入系统剪贴板。
pub fn offerCopy(text: String) {
    bridge().borrow_mut().pendingCopy = Some(text);
}

/// 宿主取走控件提交的复制文本。
pub fn takeCopy() -> Option<String> {
    bridge().borrow_mut().pendingCopy.take()
}

/// 宿主清空上一轮的复制请求（派发 Copy/Cut 前调用，避免陈旧文本被重复写入）。
pub fn clearCopy() {
    bridge().borrow_mut().pendingCopy = None;
}

/// 宿主把系统剪贴板文本提供给控件（派发 Paste 前调用）。
pub fn providePaste(text: String) {
    bridge().borrow_mut().pendingPaste = Some(text);
}

/// 控件在 Paste 语义键中取走宿主提供的文本。
pub fn takePaste() -> Option<String> {
    bridge().borrow_mut().pendingPaste.take()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_bridge_exchanges_both_directions() {
        clearCopy();
        let _ = takePaste();
        offerCopy("copied".to_string());
        assert_eq!(takeCopy().as_deref(), Some("copied"));
        assert!(takeCopy().is_none(), "取走后清空");

        providePaste("pasted".to_string());
        assert_eq!(takePaste().as_deref(), Some("pasted"));
        assert!(takePaste().is_none());
    }
}
