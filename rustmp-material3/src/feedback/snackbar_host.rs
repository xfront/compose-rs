//! `SnackbarHost` / `SnackbarHostState`：一次性消息队列（复用 `containers::Snackbar`）。

use rustmp_ui::Modifier;
use std::time::Duration;

use rustmp_runtime::prelude::*;

use crate::containers::Snackbar;

/// 对齐 `SnackbarDuration`：Short / Long / Indefinite。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnackbarDuration {
    Short,
    Long,
    Indefinite,
}

impl SnackbarDuration {
    /// 对齐 `SnackbarDuration.toMillis()`。
    pub fn durationMillis(self) -> u64 {
        match self {
            SnackbarDuration::Short => 4000,
            SnackbarDuration::Long => 10000,
            SnackbarDuration::Indefinite => u64::MAX,
        }
    }
}

/// 对齐 `SnackbarResult`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnackbarResult {
    Dismissed,
    ActionPerformed,
}

/// 对齐 `SnackbarVisuals`。
#[derive(Clone, Debug, PartialEq)]
pub struct SnackbarVisuals {
    pub message: String,
    pub actionLabel: Option<String>,
    pub withDismissAction: bool,
    pub duration: SnackbarDuration,
}

/// 一条待展示的 snackbar 数据。
#[derive(Clone, Debug, PartialEq)]
pub struct SnackbarData {
    pub message: String,
    pub actionLabel: Option<String>,
    pub duration: SnackbarDuration,
}

/// 对齐 `SnackbarHostState`：持有当前待展示的 snackbar（Copy 句柄，内部 `MutableState`）。
///
/// `MutableState` 必须在 `ComposeContext::new()` 之后创建，故通过 [`rememberSnackbarHostState`]
/// 在组合内构造。
#[derive(Clone, Copy)]
pub struct SnackbarHostState {
    current: MutableState<Option<SnackbarData>>,
    result: MutableState<Option<SnackbarResult>>,
}

impl SnackbarHostState {
    /// 请求展示一条 snackbar（覆盖当前），默认 `SnackbarDuration::Short`。
    pub fn show(&self, message: impl Into<String>, actionLabel: Option<String>) {
        self.showVisuals(SnackbarVisuals {
            message: message.into(),
            actionLabel,
            withDismissAction: false,
            duration: SnackbarDuration::Short,
        });
    }

    /// 对齐 `showSnackbar`：按 visuals 展示，并用异步任务在 duration 到期后自动关闭。
    pub fn showVisuals(&self, visuals: SnackbarVisuals) {
        self.current.set(Some(SnackbarData {
            message: visuals.message.clone(),
            actionLabel: visuals.actionLabel.clone(),
            duration: visuals.duration,
        }));
        if visuals.duration == SnackbarDuration::Indefinite {
            return;
        }
        let current = self.current;
        let message = visuals.message;
        let result = self.result;
        let millis = visuals.duration.durationMillis();
        spawnTask(
            async move {
                sleep(Duration::from_millis(millis)).await;
                let matches = current
                    .peek()
                    .as_ref()
                    .is_some_and(|data| data.message == message);
                if matches {
                    current.set(None);
                    result.set(Some(SnackbarResult::Dismissed));
                }
            },
            None,
        );
    }

    /// 关闭当前 snackbar。
    pub fn dismiss(&self) {
        self.current.set(None);
        self.result.set(Some(SnackbarResult::Dismissed));
    }

    /// 用户点击 action：对齐 `SnackbarResult::ActionPerformed`。
    pub fn performAction(&self) {
        self.current.set(None);
        self.result.set(Some(SnackbarResult::ActionPerformed));
    }

    /// 最近一次展示的结果（由异步任务 / action 写入）。
    pub fn result(&self) -> Option<SnackbarResult> {
        self.result.get()
    }

    /// 响应式读取当前 snackbar（登记组合依赖，供 [`SnackbarHost`] 重绘）。
    pub fn current(&self) -> Option<SnackbarData> {
        self.current.get()
    }
}

/// 组合内创建并记住一个 [`SnackbarHostState`]。
pub fn rememberSnackbarHostState() -> SnackbarHostState {
    SnackbarHostState {
        current: remember(move || mutableStateOf(None::<SnackbarData>)),
        result: remember(move || mutableStateOf(None::<SnackbarResult>)),
    }
}

/// 对齐 `SnackbarHost`：有当前 snackbar 时在给定矩形内渲染 [`Snackbar`]。
#[allow(non_snake_case)]
#[composable]
pub fn SnackbarHost(modifier: Modifier, state: SnackbarHostState) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let _ = composer.addNode("snackbar_host");
    if let Some(data) = state.current() {
        Snackbar(Modifier::new().offset(x, y).size(width, height), data.message, data.actionLabel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::common::render;
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn snackbar_host_renders_current_message() {
        let commands = render(|| {
            let state = rememberSnackbarHostState();
            state.show("File saved", Some("Undo".to_string()));
            rustmp_call!(SnackbarHost, Modifier::new().offset(0.0_f32, 400.0_f32).size(320.0_f32, 48.0_f32), state);
        });
        assert!(commands.iter().any(|c| matches!(
            c,
            DrawCmd::Text { text, .. } if text == "File saved"
        )));
        assert!(commands.iter().any(|c| matches!(
            c,
            DrawCmd::Text { text, .. } if text == "Undo"
        )));
    }

    #[test]
    fn snackbar_contract_exposes_duration_and_result() {
        assert_eq!(SnackbarDuration::Short.durationMillis(), 4000);
        assert_eq!(SnackbarDuration::Long.durationMillis(), 10000);
        assert_eq!(SnackbarDuration::Indefinite.durationMillis(), u64::MAX);

        let _commands = render(|| {
            let state = rememberSnackbarHostState();
            state.showVisuals(SnackbarVisuals {
                message: "Saved".into(),
                actionLabel: Some("Undo".into()),
                withDismissAction: false,
                duration: SnackbarDuration::Indefinite,
            });
            assert_eq!(state.current().unwrap().duration, SnackbarDuration::Indefinite);
            state.performAction();
            assert_eq!(state.result(), Some(SnackbarResult::ActionPerformed));
        });
    }

    #[test]
    fn snackbar_host_empty_when_dismissed() {
        let commands = render(|| {
            let state = rememberSnackbarHostState();
            state.dismiss();
            rustmp_call!(SnackbarHost, Modifier::new().offset(0.0_f32, 400.0_f32).size(320.0_f32, 48.0_f32), state);
        });
        assert!(commands.iter().all(|c| !matches!(c, DrawCmd::Text { .. })));
    }
}
