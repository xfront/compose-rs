//! M2 `ModalDrawer` / `BottomDrawer` 及状态族（M3 只有 `ModalNavigationDrawer`，无 BottomDrawer）。
//! 配色 / 形状取 material3 主题，行为用 `SwipeableState` 同步近似。

use rustmp_ui::Modifier;
use std::rc::Rc;

use rustmp_runtime::prelude::*;
use rustmp_ui::DragOrientation;

use crate::common::drawContainer;
use crate::material2::common::{drawScrim, scrimColor};
use crate::material2::swipeable::{FixedThreshold, SwipeableState, SwipeableDefaults};
use crate::theme::{currentColorScheme, currentShapes, ColorScheme};

/// 对齐 `DrawerDefaults`。
pub struct DrawerDefaults;

impl DrawerDefaults {
    pub const ELEVATION: f32 = 16.0;
    pub const MODAL_WIDTH: f32 = 280.0;
    pub const BOTTOM_OPEN_FRACTION: f32 = 0.5;
    pub const BOTTOM_EXPANDED_FRACTION: f32 = 0.9;

    pub fn backgroundColor(scheme: &ColorScheme) -> crate::theme::Color {
        scheme.surfaceContainerLow
    }
}

/// 对齐 `DrawerValue`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawerValue {
    Closed,
    Open,
}

/// 对齐 `DrawerState`：持有一个 `SwipeableState<DrawerValue>`。
#[derive(Clone)]
pub struct DrawerState {
    pub(crate) inner: SwipeableState<DrawerValue>,
}

impl DrawerState {
    pub fn new(initialValue: DrawerValue) -> Self {
        let initialOffset = match initialValue {
            DrawerValue::Closed => 0.0,
            DrawerValue::Open => DrawerDefaults::MODAL_WIDTH,
        };
        let inner = SwipeableState::new(initialValue, initialOffset);
        inner.setAnchors(vec![
            (0.0, DrawerValue::Closed),
            (DrawerDefaults::MODAL_WIDTH, DrawerValue::Open),
        ]);
        Self { inner }
    }

    pub fn isOpen(&self) -> bool {
        self.inner.peekCurrentValue() == DrawerValue::Open
    }

    pub fn isClosed(&self) -> bool {
        !self.isOpen()
    }

    pub fn offset(&self) -> f32 {
        self.inner.offset()
    }

    pub fn open(&self) {
        self.inner.animateTo(DrawerValue::Open);
    }

    pub fn close(&self) {
        self.inner.animateTo(DrawerValue::Closed);
    }

    /// 对齐 `DrawerState.progress`：Closed→Open 的锚点进度（组合期读取登记依赖）。
    pub fn progress(&self) -> f32 {
        self.inner.progress(&DrawerValue::Closed, &DrawerValue::Open)
    }
}

/// 组合内记住 `DrawerState`（对齐 `rememberDrawerState`）。
pub fn rememberDrawerState(initialValue: DrawerValue) -> DrawerState {
    remember(move || DrawerState::new(initialValue))
}

/// 对齐 `BottomDrawerValue`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BottomDrawerValue {
    Closed,
    Open,
    Expanded,
}

/// 对齐 `BottomDrawerState`：三档锚点 + `progress` / `expand` / `open` / `close`。
#[derive(Clone)]
pub struct BottomDrawerState {
    pub(crate) inner: SwipeableState<BottomDrawerValue>,
    height: f32,
}

impl BottomDrawerState {
    pub fn new(initialValue: BottomDrawerValue, height: f32) -> Self {
        let anchors = vec![
            (0.0, BottomDrawerValue::Closed),
            (height * DrawerDefaults::BOTTOM_OPEN_FRACTION, BottomDrawerValue::Open),
            (height * DrawerDefaults::BOTTOM_EXPANDED_FRACTION, BottomDrawerValue::Expanded),
        ];
        let initialOffset = anchors
            .iter()
            .find(|(_, v)| *v == initialValue)
            .map(|(o, _)| *o)
            .unwrap_or(0.0);
        let inner = SwipeableState::new(initialValue, initialOffset);
        inner.setAnchors(anchors);
        Self { inner, height }
    }

    pub(crate) fn updateAnchors(&self, height: f32) {
        self.inner.setAnchors(vec![
            (0.0, BottomDrawerValue::Closed),
            (height * DrawerDefaults::BOTTOM_OPEN_FRACTION, BottomDrawerValue::Open),
            (height * DrawerDefaults::BOTTOM_EXPANDED_FRACTION, BottomDrawerValue::Expanded),
        ]);
    }

    pub fn offset(&self) -> f32 {
        self.inner.offset()
    }

    pub fn peekHeight(&self) -> f32 {
        self.height
    }

    pub fn currentValue(&self) -> BottomDrawerValue {
        self.inner.currentValue()
    }

    pub fn open(&self) {
        self.inner.animateTo(BottomDrawerValue::Open);
    }

    pub fn expand(&self) {
        self.inner.animateTo(BottomDrawerValue::Expanded);
    }

    pub fn close(&self) {
        self.inner.animateTo(BottomDrawerValue::Closed);
    }

    /// 对齐 `BottomDrawerState.progress(from, to)`。
    pub fn progress(&self, from: BottomDrawerValue, to: BottomDrawerValue) -> f32 {
        self.inner.progress(&from, &to)
    }
}

/// 组合内记住 `BottomDrawerState`（对齐 `rememberBottomDrawerState`）。
pub fn rememberBottomDrawerState(initialValue: BottomDrawerValue, height: f32) -> BottomDrawerState {
    remember(move || BottomDrawerState::new(initialValue, height))
}

/// 对齐 `ModalDrawer`：内容 + 遮罩 + 左侧抽屉，`content` 为最后一个参数。
#[allow(non_snake_case)]
#[composable]
pub fn ModalDrawer(modifier: Modifier, state: DrawerState, gesturesEnabled: bool, drawerContent: Box<dyn FnOnce()>, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    content();
    let offset = state.offset().clamp(0.0, DrawerDefaults::MODAL_WIDTH);
    if offset <= 0.0 {
        return;
    }
    let scheme = currentColorScheme();
    drawScrim(&composer, x, y, width, height, scrimColor());
    let drawerX = x - DrawerDefaults::MODAL_WIDTH + offset;
    drawContainer(
        &composer,
        drawerX,
        y,
        DrawerDefaults::MODAL_WIDTH,
        height,
        DrawerDefaults::backgroundColor(&scheme),
        currentShapes().large,
        None,
        DrawerDefaults::ELEVATION,
        scheme.scrim,
    );
    drawerContent();
    let closeTarget = state.clone();
    rustmp_ui::EventModifier::clickable(true, move || closeTarget.close())
        .applyTo(&composer, x + DrawerDefaults::MODAL_WIDTH, y, (width - DrawerDefaults::MODAL_WIDTH).max(0.0), height);
    if gesturesEnabled {
        state.inner.applySwipeable(
            &composer,
            drawerX,
            y,
            DrawerDefaults::MODAL_WIDTH,
            height,
            DragOrientation::Horizontal,
            true,
            SwipeableDefaults::resistanceConfig(&[0.0, DrawerDefaults::MODAL_WIDTH]),
            Rc::new(FixedThreshold(56.0)) as Rc<dyn crate::material2::swipeable::ThresholdConfig>,
        );
    }
}

/// 对齐 `BottomDrawer`：底部三档抽屉（Closed / Open / Expanded）。
#[allow(non_snake_case)]
#[composable]
pub fn BottomDrawer(modifier: Modifier, state: BottomDrawerState, gesturesEnabled: bool, drawerContent: Box<dyn FnOnce()>, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    content();
    state.updateAnchors(height);
    let offset = state.offset().clamp(0.0, height * DrawerDefaults::BOTTOM_EXPANDED_FRACTION);
    if offset <= 0.0 {
        return;
    }
    let scheme = currentColorScheme();
    drawScrim(&composer, x, y, width, height - offset, scrimColor());
    let sheetY = y + height - offset;
    drawContainer(
        &composer,
        x,
        sheetY,
        width,
        offset,
        DrawerDefaults::backgroundColor(&scheme),
        currentShapes().extraLarge,
        None,
        DrawerDefaults::ELEVATION,
        scheme.scrim,
    );
    drawerContent();
    let closeTarget = state.clone();
    rustmp_ui::EventModifier::clickable(true, move || closeTarget.close())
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
            SwipeableDefaults::resistanceConfig(&[0.0, height * DrawerDefaults::BOTTOM_OPEN_FRACTION, height * DrawerDefaults::BOTTOM_EXPANDED_FRACTION]),
            Rc::new(FixedThreshold(56.0)) as Rc<dyn crate::material2::swipeable::ThresholdConfig>,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material2::common::{render, renderOn};
    use rustmp_runtime::runtime::ComposeContext;

    fn label() -> Box<dyn FnOnce()> {
        Box::new(|| {
            rustmp_call!(crate::text::Text, Modifier::new().offset(12.0_f32, 24.0_f32), "drawer item".to_string(), Default::default());
        })
    }

    #[test]
    fn drawer_state_opens_closes_and_reports_progress() {
        let context = ComposeContext::new();
        let _ = context.createWindow();
        let state = DrawerState::new(DrawerValue::Closed);
        assert!(state.isClosed());
        state.open();
        assert!(state.isOpen());
        assert_eq!(state.offset(), DrawerDefaults::MODAL_WIDTH);
        assert_eq!(state.progress(), 1.0);
        state.close();
        assert!(state.isClosed());
    }

    #[test]
    fn bottom_drawer_has_three_anchors() {
        let context = ComposeContext::new();
        let _ = context.createWindow();
        let state = BottomDrawerState::new(BottomDrawerValue::Closed, 600.0);
        state.open();
        assert_eq!(state.currentValue(), BottomDrawerValue::Open);
        state.expand();
        assert_eq!(state.currentValue(), BottomDrawerValue::Expanded);
        assert_eq!(state.offset(), 540.0);
    }

    #[test]
    fn closed_modal_drawer_only_draws_content() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let state = rememberState(window, DrawerValue::Closed);
        let commands = renderOn(window, || {
            rustmp_call!(ModalDrawer, Modifier::new().offset(0.0_f32, 0.0_f32).size(400.0_f32, 600.0_f32), state, true, label(), || {});
        });
        assert!(commands.is_empty(), "关闭态不应绘制遮罩或抽屉");
    }

    #[test]
    fn open_modal_drawer_draws_scrim_and_content() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let state = rememberState(window, DrawerValue::Open);
        let commands = renderOn(window, || {
            rustmp_call!(ModalDrawer, Modifier::new().offset(0.0_f32, 0.0_f32).size(400.0_f32, 600.0_f32), state, true, label(), || {});
        });
        assert!(commands.len() >= 2);
        assert!(crate::material2::common::texts(&commands).contains(&"drawer item".to_string()));
    }

    #[test]
    fn render_helper_is_available() {
        assert!(render(|| {}).is_empty());
    }

    fn rememberState(window: rustmp_runtime::runtime::WindowId, value: DrawerValue) -> DrawerState {
        let _ = window;
        DrawerState::new(value)
    }
}
