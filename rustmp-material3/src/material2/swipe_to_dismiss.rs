//! M2 `SwipeToDismiss` / `DismissState` / `DismissValue` / `DismissDirection`
//! （M3 改名为 `SwipeToDismissBox`，状态体系不同）。配色取 material3 主题。

use rustmp_ui::Modifier;
use std::rc::Rc;

use rustmp_runtime::prelude::*;
use rustmp_ui::DragOrientation;

use crate::material2::swipeable::{FixedThreshold, SwipeableState, SwipeableDefaults, ThresholdConfig};
use crate::theme::currentColorScheme;

/// 对齐 `DismissDirection`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DismissDirection {
    StartToEnd,
    EndToStart,
}

/// 对齐 `DismissValue`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DismissValue {
    Default,
    DismissedToEnd,
    DismissedToStart,
}

/// 对齐 `DismissState`（继承 `SwipeableState<DismissValue>` 的语义）。
#[derive(Clone)]
pub struct DismissState {
    pub(crate) inner: SwipeableState<DismissValue>,
}

impl DismissState {
    pub fn new(initialValue: DismissValue, width: f32) -> Self {
        let inner = SwipeableState::new(initialValue, 0.0);
        inner.setAnchors(Self::anchors(width, &[DismissDirection::StartToEnd, DismissDirection::EndToStart]));
        Self { inner }
    }

    /// 对齐 `SwipeToDismiss` 里的 anchors 构造：按允许的方向加 `±width`。
    pub fn anchors(width: f32, directions: &[DismissDirection]) -> Vec<(f32, DismissValue)> {
        let mut anchors = vec![(0.0, DismissValue::Default)];
        for direction in directions {
            match direction {
                DismissDirection::StartToEnd => anchors.push((width, DismissValue::DismissedToEnd)),
                DismissDirection::EndToStart => anchors.push((-width, DismissValue::DismissedToStart)),
            }
        }
        anchors
    }

    pub(crate) fn updateAnchors(&self, width: f32, directions: &[DismissDirection]) {
        self.inner.setAnchors(Self::anchors(width, directions));
    }

    pub fn currentValue(&self) -> DismissValue {
        self.inner.currentValue()
    }

    pub fn offset(&self) -> f32 {
        self.inner.offset()
    }

    /// 对齐 `DismissState.dismissDirection`：按当前 offset 判定方向。
    pub fn dismissDirection(&self) -> Option<DismissDirection> {
        let offset = self.inner.peekOffset();
        if offset > 0.0 {
            Some(DismissDirection::StartToEnd)
        } else if offset < 0.0 {
            Some(DismissDirection::EndToStart)
        } else {
            None
        }
    }

    /// 对齐 `DismissState.isDismissed`。
    pub fn isDismissed(&self) -> bool {
        self.inner.peekCurrentValue() != DismissValue::Default
    }

    /// 对齐 `DismissState.reset()`。
    pub fn reset(&self) {
        self.inner.animateTo(DismissValue::Default);
    }

    /// 对齐 `DismissState.dismiss(direction)`。
    pub fn dismiss(&self, direction: DismissDirection) {
        self.inner.animateTo(match direction {
            DismissDirection::StartToEnd => DismissValue::DismissedToEnd,
            DismissDirection::EndToStart => DismissValue::DismissedToStart,
        });
    }
}

/// 组合内记住 `DismissState`（对齐 `rememberDismissState`）。
pub fn rememberDismissState(initialValue: DismissValue, width: f32) -> DismissState {
    remember(move || DismissState::new(initialValue, width))
}

/// 对齐 `SwipeToDismiss`：背景铺满，内容随 offset 横移；`content` 最后。
#[allow(non_snake_case)]
#[composable]
pub fn SwipeToDismiss(modifier: Modifier, state: DismissState, directions: &[DismissDirection], dismissThreshold: f32, background: Box<dyn FnOnce()>, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    state.updateAnchors(width, directions);
    let offset = state.offset();
    let scheme = currentColorScheme();
    // 背景色按方向给语义色（M3 error / primary 容器）。
    crate::common::drawRRect(
        &composer,
        x,
        y,
        width,
        height,
        0.0,
        if offset < 0.0 { scheme.errorContainer } else { scheme.primaryContainer },
    );
    background();
    composer.withTransform(
        DrawTransform { tx: offset, ..DrawTransform::default() },
        content,
    );
    let anchors: Vec<f32> = state.inner.anchors().iter().map(|(o, _)| *o).collect();
    state.inner.applySwipeable(
        &composer,
        x,
        y,
        width,
        height,
        DragOrientation::Horizontal,
        !state.isDismissed(),
        SwipeableDefaults::resistanceConfigWith(
            &anchors,
            SwipeableDefaults::STIFF_RESISTANCE_FACTOR,
            SwipeableDefaults::STANDARD_RESISTANCE_FACTOR,
        ),
        Rc::new(FixedThreshold(dismissThreshold)) as Rc<dyn ThresholdConfig>,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material2::common::{renderOn, texts};
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn dismiss_state_tracks_direction_and_reset() {
        let context = ComposeContext::new();
        let _ = context.createWindow();
        let state = DismissState::new(DismissValue::Default, 200.0);
        state.dismiss(DismissDirection::StartToEnd);
        assert!(state.isDismissed());
        assert_eq!(state.dismissDirection(), Some(DismissDirection::StartToEnd));
        assert_eq!(state.offset(), 200.0);
        state.reset();
        assert!(!state.isDismissed());
    }

    #[test]
    fn anchors_follow_allowed_directions() {
        let all = DismissState::anchors(200.0, &[DismissDirection::StartToEnd, DismissDirection::EndToStart]);
        assert_eq!(all.len(), 3);
        let single = DismissState::anchors(200.0, &[DismissDirection::EndToStart]);
        assert_eq!(single.len(), 2);
        assert_eq!(single[1].0, -200.0);
    }

    #[test]
    fn swipe_to_dismiss_draws_background_and_content() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let directions = [DismissDirection::StartToEnd, DismissDirection::EndToStart];
        let commands = renderOn(window, || {
            let state = DismissState::new(DismissValue::Default, 200.0);
            rustmp_call!(SwipeToDismiss, Modifier::new().offset(0.0_f32, 0.0_f32).size(200.0_f32, 60.0_f32), state, &directions, 56.0_f32, Box::new(|| {}), || {
                rustmp_call!(crate::text::Text, Modifier::new().offset(10.0_f32, 20.0_f32), "row".to_string(), Default::default());
            });
        });
        assert!(texts(&commands).contains(&"row".to_string()));
        assert!(commands.iter().any(|c| matches!(c, DrawCmd::Rect { .. })));
    }
}
