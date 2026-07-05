//! M2 `ModalBottomSheetLayout` / `BottomSheetScaffold` 及状态族
//! （M3 为 `ModalBottomSheet` + `SheetState`，状态体系完全不同）。
//! 配色 / 形状取 material3 主题，拖拽吸附复用 `SwipeableState`。

use rustmp_ui::Modifier;
use std::rc::Rc;

use rustmp_runtime::prelude::*;
use rustmp_ui::DragOrientation;

use crate::common::drawContainer;
use crate::feedback::SnackbarHostState;
use crate::material2::common::{drawScrim, scrimColor};
use crate::material2::swipeable::{FixedThreshold, SwipeableState, SwipeableDefaults, ThresholdConfig};
use crate::material2::scaffold::FabPosition;
use crate::theme::{currentColorScheme, currentShapes};

/// 对齐 `ModalBottomSheetValue`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalBottomSheetValue {
    Hidden,
    HalfExpanded,
    Expanded,
}

/// 对齐 `BottomSheetValue`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BottomSheetValue {
    Collapsed,
    Expanded,
}

/// 对齐 `ModalBottomSheetState`（含 `skipHalfExpanded`）。
#[derive(Clone)]
pub struct ModalBottomSheetState {
    pub(crate) inner: SwipeableState<ModalBottomSheetValue>,
    pub skipHalfExpanded: bool,
}

impl ModalBottomSheetState {
    pub fn new(initialValue: ModalBottomSheetValue, height: f32, skipHalfExpanded: bool) -> Self {
        let state = Self { inner: SwipeableState::new(initialValue, 0.0), skipHalfExpanded };
        let anchors = state.anchors(height);
        let offset = anchors.iter().find(|(_, v)| *v == initialValue).map(|(o, _)| *o).unwrap_or(0.0);
        state.inner.setOffset(offset);
        state.inner.setAnchors(anchors);
        state
    }

    fn anchors(&self, height: f32) -> Vec<(f32, ModalBottomSheetValue)> {
        let mut anchors = vec![(0.0, ModalBottomSheetValue::Hidden)];
        if !self.skipHalfExpanded {
            anchors.push((height * 0.5, ModalBottomSheetValue::HalfExpanded));
        }
        anchors.push((height * 0.9, ModalBottomSheetValue::Expanded));
        anchors
    }

    pub(crate) fn updateAnchors(&self, height: f32) {
        let anchors = self.anchors(height);
        self.inner.setAnchors(anchors);
    }

    pub fn currentValue(&self) -> ModalBottomSheetValue {
        self.inner.currentValue()
    }

    pub fn offset(&self) -> f32 {
        self.inner.offset()
    }

    pub fn show(&self) {
        self.inner.animateTo(if self.skipHalfExpanded {
            ModalBottomSheetValue::Expanded
        } else {
            ModalBottomSheetValue::HalfExpanded
        });
    }

    pub fn expand(&self) {
        self.inner.animateTo(ModalBottomSheetValue::Expanded);
    }

    pub fn hide(&self) {
        self.inner.animateTo(ModalBottomSheetValue::Hidden);
    }

    /// 对齐 `ModalBottomSheetState.progress`。
    pub fn progress(&self) -> f32 {
        self.inner.progress(&ModalBottomSheetValue::Hidden, &ModalBottomSheetValue::Expanded)
    }

    pub fn isVisible(&self) -> bool {
        self.inner.peekOffset() > 0.0
    }
}

/// 对齐 `BottomSheetState`（`progress` / `requireOffset` 语义）。
#[derive(Clone)]
pub struct BottomSheetState {
    pub(crate) inner: SwipeableState<BottomSheetValue>,
    peekHeight: f32,
    height: f32,
}

impl BottomSheetState {
    pub fn new(initialValue: BottomSheetValue, peekHeight: f32, height: f32) -> Self {
        let anchors = Self::anchorsOf(peekHeight, height);
        let offset = anchors.iter().find(|(_, v)| *v == initialValue).map(|(o, _)| *o).unwrap_or(peekHeight);
        let inner = SwipeableState::new(initialValue, offset);
        inner.setAnchors(anchors);
        Self { inner, peekHeight, height }
    }

    fn anchorsOf(peekHeight: f32, height: f32) -> Vec<(f32, BottomSheetValue)> {
        vec![(peekHeight, BottomSheetValue::Collapsed), (height * 0.9, BottomSheetValue::Expanded)]
    }

    pub(crate) fn updateAnchors(&self, peekHeight: f32, height: f32) {
        self.inner.setAnchors(Self::anchorsOf(peekHeight, height));
    }

    pub fn currentValue(&self) -> BottomSheetValue {
        self.inner.currentValue()
    }

    /// 对齐 `BottomSheetState.requireOffset()`。
    pub fn requireOffset(&self) -> f32 {
        self.inner.peekOffset()
    }

    /// 对齐 `BottomSheetState.progress`。
    pub fn progress(&self) -> f32 {
        self.inner.progress(&BottomSheetValue::Collapsed, &BottomSheetValue::Expanded)
    }

    pub fn expand(&self) {
        self.inner.animateTo(BottomSheetValue::Expanded);
    }

    pub fn collapse(&self) {
        self.inner.animateTo(BottomSheetValue::Collapsed);
    }

    pub fn peekHeight(&self) -> f32 {
        self.peekHeight
    }

    pub(crate) fn extent(&self) -> f32 {
        self.height
    }
}

/// 对齐 `BottomSheetScaffoldState`：`BottomSheetState` + `SnackbarHostState`。
#[derive(Clone)]
pub struct BottomSheetScaffoldState {
    pub bottomSheetState: BottomSheetState,
    pub snackbarHostState: SnackbarHostState,
}

/// 组合内记住 `ModalBottomSheetState`（对齐 `rememberModalBottomSheetState`）。
pub fn rememberModalBottomSheetState(
    initialValue: ModalBottomSheetValue,
    height: f32,
    skipHalfExpanded: bool,
) -> ModalBottomSheetState {
    remember(move || ModalBottomSheetState::new(initialValue, height, skipHalfExpanded))
}

/// 组合内记住 `BottomSheetState`（对齐 `rememberBottomSheetState`）。
pub fn rememberBottomSheetState(initialValue: BottomSheetValue, peekHeight: f32, height: f32) -> BottomSheetState {
    remember(move || BottomSheetState::new(initialValue, peekHeight, height))
}

/// 组合内记住 `BottomSheetScaffoldState`（对齐 `rememberBottomSheetScaffoldState`）。
pub fn rememberBottomSheetScaffoldState(
    bottomSheetState: BottomSheetState,
    snackbarHostState: SnackbarHostState,
) -> BottomSheetScaffoldState {
    remember(move || BottomSheetScaffoldState {
        bottomSheetState: bottomSheetState.clone(),
        snackbarHostState,
    })
}

/// 对齐 `ModalBottomSheetLayout`：内容 + 遮罩 + 底部 sheet，`content` 最后。
#[allow(non_snake_case)]
#[composable]
pub fn ModalBottomSheetLayout(modifier: Modifier, state: ModalBottomSheetState, gesturesEnabled: bool, sheetContent: Box<dyn FnOnce()>, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    content();
    state.updateAnchors(height);
    let offset = state.offset().clamp(0.0, height * 0.9);
    if !state.isVisible() {
        return;
    }
    let scheme = currentColorScheme();
    drawScrim(&composer, x, y, width, (height - offset).max(0.0), scrimColor());
    let sheetY = y + height - offset;
    drawContainer(
        &composer,
        x,
        sheetY,
        width,
        offset,
        scheme.surfaceContainerLow,
        currentShapes().extraLarge,
        None,
        16.0,
        scheme.scrim,
    );
    sheetContent();
    let hide = state.clone();
    rustmp_ui::EventModifier::clickable(true, move || hide.hide())
        .applyTo(&composer, x, y, width, (height - offset).max(0.0));
    if gesturesEnabled {
        state.inner.applySwipeable(
            &composer,
            x,
            sheetY,
            width,
            offset,
            DragOrientation::Vertical,
            true,
            SwipeableDefaults::resistanceConfig(&[0.0, height * 0.5, height * 0.9]),
            Rc::new(FixedThreshold(56.0)) as Rc<dyn ThresholdConfig>,
        );
    }
}

/// 对齐 M2 `BottomSheetScaffold`：底栏 sheet 常驻 peekHeight，可展开 / 收起。
#[allow(non_snake_case)]
#[composable]
pub fn BottomSheetScaffold(modifier: Modifier, state: BottomSheetState, sheetPeekHeight: f32, gesturesEnabled: bool, floatingActionButtonPosition: FabPosition, sheetContent: Box<dyn FnOnce()>, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    content();
    state.updateAnchors(sheetPeekHeight, height);
    let offset = state.requireOffset().clamp(sheetPeekHeight, state.extent() * 0.9);
    let scheme = currentColorScheme();
    let sheetY = y + height - offset;
    drawContainer(
        &composer,
        x,
        sheetY,
        width,
        offset,
        scheme.surfaceContainerLow,
        currentShapes().extraLarge,
        None,
        8.0,
        scheme.scrim,
    );
    sheetContent();
    // FAB 位置（M2 独有参数）：按 Start / Center / End 贴着 sheet 上沿绘制。
    let fabSize = 56.0;
    let fabX = match floatingActionButtonPosition {
        FabPosition::Start => x + 16.0,
        FabPosition::Center => x + (width - fabSize) / 2.0,
        FabPosition::End => x + width - fabSize - 16.0,
    };
    drawContainer(
        &composer,
        fabX,
        sheetY - fabSize / 2.0,
        fabSize,
        fabSize,
        scheme.primaryContainer,
        currentShapes().full,
        None,
        6.0,
        scheme.scrim,
    );
    if gesturesEnabled {
        state.inner.applySwipeable(
            &composer,
            x,
            sheetY,
            width,
            offset,
            DragOrientation::Vertical,
            true,
            SwipeableDefaults::resistanceConfig(&[sheetPeekHeight, height * 0.9]),
            Rc::new(FixedThreshold(56.0)) as Rc<dyn ThresholdConfig>,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material2::common::renderOn;
    use rustmp_runtime::runtime::ComposeContext;

    fn newContext() -> (ComposeContext, rustmp_runtime::runtime::WindowId) {
        let context = ComposeContext::new();
        let window = context.createWindow();
        (context, window)
    }

    #[test]
    fn modal_sheet_state_respects_skip_half_expanded() {
        let (_context, _window) = newContext();
        let state = ModalBottomSheetState::new(ModalBottomSheetValue::Hidden, 600.0, true);
        state.show();
        assert_eq!(state.currentValue(), ModalBottomSheetValue::Expanded);
        let half = ModalBottomSheetState::new(ModalBottomSheetValue::Hidden, 600.0, false);
        half.show();
        assert_eq!(half.currentValue(), ModalBottomSheetValue::HalfExpanded);
        assert_eq!(half.offset(), 300.0);
    }

    #[test]
    fn bottom_sheet_state_progress_and_offset() {
        let (_context, _window) = newContext();
        let state = BottomSheetState::new(BottomSheetValue::Collapsed, 56.0, 600.0);
        assert_eq!(state.requireOffset(), 56.0);
        assert_eq!(state.progress(), 0.0);
        state.expand();
        assert_eq!(state.currentValue(), BottomSheetValue::Expanded);
        assert_eq!(state.progress(), 1.0);
    }

    #[test]
    fn hidden_modal_sheet_only_draws_content() {
        let (_context, window) = newContext();
        let state = ModalBottomSheetState::new(ModalBottomSheetValue::Hidden, 600.0, false);
        let commands = renderOn(window, || {
            rustmp_call!(ModalBottomSheetLayout, Modifier::new().offset(0.0_f32, 0.0_f32).size(400.0_f32, 600.0_f32), state, true, Box::new(|| {}), || {});
        });
        assert!(commands.is_empty());
    }

    #[test]
    fn scaffold_always_draws_peek_sheet_and_fab() {
        let (_context, window) = newContext();
        let state = BottomSheetState::new(BottomSheetValue::Collapsed, 56.0, 600.0);
        let commands = renderOn(window, || {
            rustmp_call!(BottomSheetScaffold, Modifier::new().offset(0.0_f32, 0.0_f32).size(400.0_f32, 600.0_f32), state, 56.0_f32, true, FabPosition::End, Box::new(|| {}), || {});
        });
        assert!(commands.len() >= 2, "peek sheet 与 FAB 都应绘制");
    }
}
