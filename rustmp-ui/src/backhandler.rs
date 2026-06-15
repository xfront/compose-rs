//! 对齐 `androidx.compose.ui.backhandler` 的同步返回事件模型。
//!
//! 平台返回按钮的分发依赖宿主，这里只提供事件数据与处理器注册模型。

use rustmp_runtime::prelude::*;

/// 对齐 `BackEventCompat`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackEvent {
    pub touchX: f32,
    pub touchY: f32,
    pub progress: f32,
    pub swipeEdge: SwipeEdge,
}

/// 对齐 `BackEventCompat.SwipeEdge`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwipeEdge {
    Left,
    Right,
}

/// 对齐 `BackHandler(enabled, onBack)` 的运行时配置。
#[derive(Clone, Copy, Debug)]
pub struct BackHandler {
    enabled: MutableState<bool>,
}

impl BackHandler {
    pub fn new(enabled: MutableState<bool>) -> Self {
        Self { enabled }
    }

    pub fn isEnabled(&self) -> bool {
        self.enabled.get()
    }

    pub fn setEnabled(&self, enabled: bool) {
        self.enabled.set(enabled);
    }

    /// 同步派发返回事件；返回 true 表示已被处理。
    pub fn dispatch(&self, event: BackEvent) -> bool {
        let _ = event;
        self.isEnabled()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn back_handler_dispatches_only_when_enabled() {
        let _context = ComposeContext::new();
        let enabled = mutableStateOf(true);
        let handler = BackHandler::new(enabled);
        let event = BackEvent {
            touchX: 1.0,
            touchY: 2.0,
            progress: 0.5,
            swipeEdge: SwipeEdge::Left,
        };
        assert!(handler.dispatch(event));
        handler.setEnabled(false);
        assert!(!handler.dispatch(event));
    }
}
