//! M2 `pullrefresh` 包：`PullRefreshState` / `PullRefreshIndicator` /
//! `rememberPullRefreshState`（M3 重设计为 `pulltorefresh`）。配色取 material3 主题。

use rustmp_ui::Modifier;
use std::cell::RefCell;
use std::rc::Rc;

use rustmp_runtime::prelude::*;
use rustmp_ui::EventModifier;

use crate::common::drawRRect;
use crate::theme::{currentColorScheme, currentShapes};

/// 对齐 `PullRefreshDefaults`。
pub struct PullRefreshDefaults;

impl PullRefreshDefaults {
    pub const REFRESH_THRESHOLD: f32 = 80.0;
    pub const INDICATOR_SIZE: f32 = 40.0;
    pub const MAX_PROGRESS: f32 = 1.0;
}

/// 对齐 `PullRefreshState`：刷新标记 + 下拉进度。
#[derive(Clone, Copy)]
pub struct PullRefreshState {
    refreshing: MutableState<bool>,
    progress: MutableState<f32>,
}

impl PullRefreshState {
    pub fn new(refreshing: bool) -> Self {
        Self { refreshing: mutableStateOf(refreshing), progress: mutableStateOf(0.0) }
    }

    pub fn isRefreshing(&self) -> bool {
        self.refreshing.get()
    }

    pub fn peekRefreshing(&self) -> bool {
        self.refreshing.peek()
    }

    pub fn setRefreshing(&self, value: bool) {
        self.refreshing.setIfChanged(value);
    }

    pub fn progress(&self) -> f32 {
        self.progress.get()
    }

    /// 下拉位移换算为 0..1 进度（对齐 `PullRefreshState.onPull`）。
    pub fn onPull(&self, delta: f32) {
        let next = (self.progress.peek() + delta / PullRefreshDefaults::REFRESH_THRESHOLD)
            .clamp(0.0, PullRefreshDefaults::MAX_PROGRESS);
        self.progress.setIfChanged(next);
    }

    pub fn onRelease(&self) {
        let shouldRefresh = self.progress.peek() >= 1.0;
        self.setRefreshing(shouldRefresh);
        self.progress.setIfChanged(if shouldRefresh { 1.0 } else { 0.0 });
    }

    pub fn reset(&self) {
        self.setRefreshing(false);
        self.progress.setIfChanged(0.0);
    }
}

/// 组合内记住 `PullRefreshState`（对齐 `rememberPullRefreshState`）。
pub fn rememberPullRefreshState(refreshing: bool) -> PullRefreshState {
    remember(move || PullRefreshState::new(refreshing))
}

/// 对齐 `PullRefreshIndicator`：圆环折线近似 + 背景圆，`scale` 控制按进度缩放。
#[allow(non_snake_case)]
#[composable]
pub fn PullRefreshIndicator(modifier: Modifier, state: PullRefreshState, scale: bool) {
    let (x, y) = modifier.offsetValue();
    let size = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let progress = state.progress();
    let radius = size / 2.0;
    let indicatorSize = if scale { size * (0.6 + 0.4 * progress) } else { size };
    let cx = x + radius;
    let cy = y + radius;
    drawRRect(
        &composer,
        cx - indicatorSize / 2.0,
        cy - indicatorSize / 2.0,
        indicatorSize,
        indicatorSize,
        indicatorSize / 2.0,
        scheme.surfaceContainerHigh,
    );
    // 进度弧：用折线 Path 近似（起点随 progress 旋转）。
    let segments = 18;
    let sweep = std::f32::consts::TAU * progress.max(0.08);
    let points: Vec<(f32, f32)> = (0..=segments)
        .map(|i| {
            let angle = -std::f32::consts::FRAC_PI_2 + sweep * i as f32 / segments as f32;
            (cx + (indicatorSize * 0.32) * angle.cos(), cy + (indicatorSize * 0.32) * angle.sin())
        })
        .collect();
    composer.draw(DrawCmd::Path {
        points,
        closed: false,
        fill: None,
        stroke: Some(scheme.primary),
        strokeWidth: 3.0,
    });
    let _ = currentShapes();
}

/// 对齐 `Modifier.pullRefresh` + `Modifier.pullRefreshIndicatorTransform` 的同步近似：
/// 在内容矩形上登记纵向下拉手势并写回 `PullRefreshState`。
#[allow(non_snake_case)]
#[composable]
pub fn PullRefreshGesture(modifier: Modifier, state: PullRefreshState, enabled: bool) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    if !enabled {
        return;
    }
    let lastY = Rc::new(RefCell::new(0.0_f32));
    let handler = move |event: &PointerInputEvent| -> bool {
        match event.phase {
            PointerPhase::Down => {
                *lastY.borrow_mut() = event.y;
                true
            }
            PointerPhase::Move => {
                let previous = *lastY.borrow();
                *lastY.borrow_mut() = event.y;
                let delta = event.y - previous;
                if delta > 0.0 {
                    state.onPull(delta);
                }
                true
            }
            PointerPhase::Up => {
                state.onRelease();
                true
            }
            PointerPhase::Cancel => {
                state.reset();
                false
            }
        }
    };
    EventModifier::pointerInput(0, handler).applyTo(&currentComposer(), x, y, width, height);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material2::common::renderOn;
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn pull_progress_reaches_threshold_and_triggers_refresh() {
        let context = ComposeContext::new();
        let _ = context.createWindow();
        let state = PullRefreshState::new(false);
        state.onPull(40.0);
        assert_eq!(state.progress(), 0.5);
        state.onPull(100.0);
        assert_eq!(state.progress(), 1.0);
        state.onRelease();
        assert!(state.peekRefreshing());
        state.reset();
        assert!(!state.peekRefreshing());
        assert_eq!(state.progress(), 0.0);
    }

    #[test]
    fn indicator_draws_background_and_arc() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let commands = renderOn(window, || {
            let state = PullRefreshState::new(true);
            state.onPull(80.0);
            rustmp_call!(PullRefreshIndicator, Modifier::new().offset(0.0_f32, 0.0_f32).size(40.0_f32, 40.0_f32), state, true);
        });
        assert!(commands.iter().any(|c| matches!(c, DrawCmd::RRect { .. })));
        assert!(commands.iter().any(|c| matches!(c, DrawCmd::Path { .. })));
    }
}
