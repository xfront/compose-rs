//! 对齐 `androidx.compose.ui.focus` 的纯状态模型。
//!
//! 真正的焦点遍历依赖宿主窗口，这里只提供可被 Modifier/FocusManager 复用的状态与属性。

use rustmp_runtime::prelude::*;

/// 对齐 `FocusState`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusState {
    Unfocused,
    Focused,
    Captured,
}

impl FocusState {
    pub fn isFocused(self) -> bool {
        self != Self::Unfocused
    }
}

/// 对齐 `FocusDirection`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusDirection {
    Up,
    Down,
    Left,
    Right,
    Start,
    End,
    Previous,
    Next,
    Enter,
    Exit,
}

/// 对齐 `FocusProperties` 的可移植字段。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusProperties {
    pub canFocus: bool,
    pub canMoveFocus: bool,
    pub requiresInputSession: bool,
}

impl Default for FocusProperties {
    fn default() -> Self {
        Self {
            canFocus: true,
            canMoveFocus: true,
            requiresInputSession: false,
        }
    }
}

/// 焦点管理器：状态由外部 `MutableState` 持有，便于重组观察。
#[derive(Clone, Copy, Debug)]
pub struct FocusManager {
    state: MutableState<FocusState>,
}

impl FocusManager {
    pub fn new(state: MutableState<FocusState>) -> Self {
        Self { state }
    }

    pub fn state(&self) -> FocusState {
        self.state.get()
    }

    pub fn takeFocus(&self) -> bool {
        if self.state.get() == FocusState::Unfocused {
            self.state.set(FocusState::Focused);
            true
        } else {
            false
        }
    }

    pub fn releaseFocus(&self) -> bool {
        if self.state.get() != FocusState::Unfocused {
            self.state.set(FocusState::Unfocused);
            true
        } else {
            false
        }
    }

    pub fn captureFocus(&self) {
        self.state.set(FocusState::Captured);
    }

    pub fn freeFocus(&self) {
        if self.state.get() == FocusState::Captured {
            self.state.set(FocusState::Focused);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn focus_manager_tracks_take_release_and_capture() {
        let _context = ComposeContext::new();
        let manager = FocusManager::new(mutableStateOf(FocusState::Unfocused));
        assert!(manager.takeFocus());
        assert_eq!(manager.state(), FocusState::Focused);
        manager.captureFocus();
        assert_eq!(manager.state(), FocusState::Captured);
        manager.freeFocus();
        assert_eq!(manager.state(), FocusState::Focused);
        assert!(manager.releaseFocus());
        assert_eq!(manager.state(), FocusState::Unfocused);
    }
}
