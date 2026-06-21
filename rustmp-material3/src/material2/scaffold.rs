//! M2 `Scaffold` / `ScaffoldState` / `FabPosition`（M3 `Scaffold` 去掉了
//! `scaffoldState` / `drawerContent` / `isFloatingActionButtonDocked` 等参数）。
//! 配色 / 形状取 material3 主题。

use std::rc::Rc;

use rustmp_runtime::prelude::*;
use rustmp_ui::DragOrientation;

use crate::common::drawContainer;
use crate::feedback::{SnackbarHost, SnackbarHostState};
use crate::material2::common::{drawScrim, scrimColor};
use crate::material2::drawer::{DrawerDefaults, DrawerState};
use crate::material2::swipeable::{FixedThreshold, SwipeableDefaults, ThresholdConfig};
use crate::theme::{currentColorScheme, currentShapes};

/// 对齐 M2 `FabPosition`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FabPosition {
    Start,
    Center,
    End,
}

/// 对齐 M2 `ScaffoldState`：`DrawerState` + `SnackbarHostState`。
#[derive(Clone)]
pub struct ScaffoldState {
    pub drawerState: DrawerState,
    pub snackbarHostState: SnackbarHostState,
}

impl ScaffoldState {
    pub fn new(drawerState: DrawerState, snackbarHostState: SnackbarHostState) -> Self {
        Self { drawerState, snackbarHostState }
    }
}

/// 组合内记住 `ScaffoldState`（对齐 `rememberScaffoldState`）。
pub fn rememberScaffoldState(
    drawerState: DrawerState,
    snackbarHostState: SnackbarHostState,
) -> ScaffoldState {
    remember(move || ScaffoldState::new(drawerState.clone(), snackbarHostState))
}

/// 对齐 M2 `Scaffold`：topBar / bottomBar / FAB / drawer / snackbarHost 五个槽位，
/// `content` 作为最后一个参数（宏约束）。
#[allow(non_snake_case)]
#[composable]
#[allow(clippy::too_many_arguments)]
pub fn Scaffold(
    state: ScaffoldState,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    topBarHeight: f32,
    bottomBarHeight: f32,
    floatingActionButtonPosition: FabPosition,
    isFloatingActionButtonDocked: bool,
    drawerGesturesEnabled: bool,
    topBar: Box<dyn FnOnce()>,
    bottomBar: Box<dyn FnOnce()>,
    floatingActionButton: Box<dyn FnOnce()>,
    drawerContent: Box<dyn FnOnce()>,
    content: impl FnOnce(),
) {
    content();
    let scheme = currentColorScheme();
    drawContainer(
        &composer,
        x,
        y,
        width,
        topBarHeight,
        scheme.surfaceContainer,
        currentShapes().extraSmall,
        None,
        4.0,
        scheme.scrim,
    );
    topBar();
    let bottomY = y + height - bottomBarHeight;
    drawContainer(
        &composer,
        x,
        bottomY,
        width,
        bottomBarHeight,
        scheme.surfaceContainer,
        currentShapes().extraSmall,
        None,
        8.0,
        scheme.scrim,
    );
    bottomBar();

    // FAB 位置 / 是否停靠在 bottomBar 上（M2 独有）。
    let fabSize = 56.0;
    let fabX = match floatingActionButtonPosition {
        FabPosition::Start => x + 16.0,
        FabPosition::Center => x + (width - fabSize) / 2.0,
        FabPosition::End => x + width - fabSize - 16.0,
    };
    let fabY = if isFloatingActionButtonDocked {
        bottomY - fabSize / 2.0
    } else {
        bottomY - fabSize - 16.0
    };
    floatingActionButton();
    drawContainer(
        &composer,
        fabX,
        fabY,
        fabSize,
        fabSize,
        scheme.primaryContainer,
        currentShapes().full,
        None,
        6.0,
        scheme.scrim,
    );

    // M2 `scaffoldState.snackbarHostState` 与 SnackbarHost 槽位。
    let snackbarHeight = 48.0;
    rustmp_call!(SnackbarHost, state.snackbarHostState, x + 16.0, bottomY - snackbarHeight - 16.0, (width - 32.0).max(0.0), snackbarHeight);

    // M2 的抽屉槽位由同一 Scaffold 承载（M3 改为独立 ModalNavigationDrawer）。
    let offset = state.drawerState.offset().clamp(0.0, DrawerDefaults::MODAL_WIDTH);
    if offset > 0.0 {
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
        let close = state.clone();
        rustmp_ui::EventModifier::clickable(true, move || close.drawerState.close())
            .applyTo(&composer, x + DrawerDefaults::MODAL_WIDTH, y, (width - DrawerDefaults::MODAL_WIDTH).max(0.0), height);
    }
    if drawerGesturesEnabled {
        let drawerX = x - DrawerDefaults::MODAL_WIDTH + offset;
        state.drawerState.inner.applySwipeable(
            &composer,
            drawerX.max(x - 8.0),
            y,
            DrawerDefaults::MODAL_WIDTH + 8.0,
            height,
            DragOrientation::Horizontal,
            true,
            SwipeableDefaults::resistanceConfig(&[0.0, DrawerDefaults::MODAL_WIDTH]),
            Rc::new(FixedThreshold(56.0)) as Rc<dyn ThresholdConfig>,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::rememberSnackbarHostState;
    use crate::material2::common::renderOn;
    use crate::material2::drawer::{rememberDrawerState, DrawerValue};
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn scaffold_state_keeps_drawer_and_snackbar() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        context.recompose(window, |_| {
            let drawer = rememberDrawerState(DrawerValue::Closed);
            let snackbar = rememberSnackbarHostState();
            let state = rememberScaffoldState(drawer, snackbar);
            assert!(state.drawerState.isClosed());
        });
    }

    #[test]
    fn scaffold_draws_bars_and_fab() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let commands = renderOn(window, || {
            let state = ScaffoldState::new(DrawerState::new(DrawerValue::Closed), rememberSnackbarHostState());
            rustmp_call!(
                Scaffold,
                state,
                0.0_f32,
                0.0_f32,
                400.0_f32,
                600.0_f32,
                56.0_f32,
                56.0_f32,
                FabPosition::End,
                false,
                true,
                Box::new(|| {}),
                Box::new(|| {}),
                Box::new(|| {}),
                Box::new(|| {}),
                || {}
            );
        });
        // topBar / bottomBar / FAB 至少三条容器命令。
        assert!(commands.len() >= 3, "实际 {} 条绘制命令", commands.len());
    }
}
