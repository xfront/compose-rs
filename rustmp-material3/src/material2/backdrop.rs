//! M2 `BackdropScaffold` / `BackdropScaffoldState` / `BackdropValue`
//! （M3 完全没有对应物）。配色 / 形状取 material3 主题。

use std::rc::Rc;

use rustmp_runtime::prelude::*;
use rustmp_ui::DragOrientation;

use crate::common::drawContainer;
use crate::material2::swipeable::{FixedThreshold, SwipeableState, SwipeableDefaults, ThresholdConfig};
use crate::theme::{currentColorScheme, currentShapes, withAlpha};

/// 对齐 `BackdropValue`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackdropValue {
    Concealed,
    Revealed,
}

/// 对齐 `BackdropScaffoldDefaults`。
pub struct BackdropScaffoldDefaults;

impl BackdropScaffoldDefaults {
    pub const PEEK_HEIGHT: f32 = 56.0;
    pub const HEADER_HEIGHT: f32 = 128.0;
    pub const FRONT_LAYER_ELEVATION: f32 = 1.0;

    pub fn frontLayerScrimColor() -> crate::theme::Color {
        withAlpha(currentColorScheme().scrim, 0.32)
    }
}

/// 对齐 `BackdropScaffoldState`：`conceal` / `reveal` / `progress` / `requireOffset`。
#[derive(Clone)]
pub struct BackdropScaffoldState {
    pub(crate) inner: SwipeableState<BackdropValue>,
    height: f32,
    peekHeight: f32,
    headerHeight: f32,
}

impl BackdropScaffoldState {
    pub fn new(
        initialValue: BackdropValue,
        height: f32,
        peekHeight: f32,
        headerHeight: f32,
    ) -> Self {
        let extent = revealedExtent(height, peekHeight, headerHeight);
        let anchors = vec![(0.0, BackdropValue::Concealed), (extent, BackdropValue::Revealed)];
        let offset = anchors.iter().find(|(_, v)| *v == initialValue).map(|(o, _)| *o).unwrap_or(0.0);
        let inner = SwipeableState::new(initialValue, offset);
        inner.setAnchors(anchors);
        Self { inner, height, peekHeight, headerHeight }
    }

    fn revealedExtent(&self) -> f32 {
        revealedExtent(self.height, self.peekHeight, self.headerHeight)
    }

    pub(crate) fn updateAnchors(&self, height: f32, peekHeight: f32, headerHeight: f32) {
        self.inner.setAnchors(vec![
            (0.0, BackdropValue::Concealed),
            (revealedExtent(height, peekHeight, headerHeight), BackdropValue::Revealed),
        ]);
    }

    pub fn currentValue(&self) -> BackdropValue {
        self.inner.currentValue()
    }

    pub fn isRevealed(&self) -> bool {
        self.currentValue() == BackdropValue::Revealed
    }

    pub fn isConcealed(&self) -> bool {
        !self.isRevealed()
    }

    pub fn reveal(&self) {
        self.inner.animateTo(BackdropValue::Revealed);
    }

    pub fn conceal(&self) {
        self.inner.animateTo(BackdropValue::Concealed);
    }

    /// 对齐 `requireOffset()`：前层相对收起态上移的像素数。
    pub fn requireOffset(&self) -> f32 {
        self.inner.peekOffset()
    }

    /// 对齐 `BackdropScaffoldState.progress(from, to)`。
    pub fn progress(&self, from: BackdropValue, to: BackdropValue) -> f32 {
        self.inner.progress(&from, &to)
    }
}

fn revealedExtent(height: f32, peekHeight: f32, headerHeight: f32) -> f32 {
    (height - peekHeight - headerHeight).max(0.0)
}

/// 组合内记住 `BackdropScaffoldState`（对齐 `rememberBackdropScaffoldState`）。
pub fn rememberBackdropScaffoldState(
    initialValue: BackdropValue,
    height: f32,
    peekHeight: f32,
    headerHeight: f32,
) -> BackdropScaffoldState {
    remember(move || BackdropScaffoldState::new(initialValue, height, peekHeight, headerHeight))
}

/// 对齐 `BackdropScaffold`：背层 + 前层，前层随 reveal 上移，`content` 为前层内容。
#[allow(non_snake_case)]
#[composable]
#[allow(clippy::too_many_arguments)]
pub fn BackdropScaffold(
    state: BackdropScaffoldState,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    peekHeight: f32,
    headerHeight: f32,
    gesturesEnabled: bool,
    persistentAppBar: bool,
    stickyFrontLayer: bool,
    appBar: Box<dyn FnOnce()>,
    backLayerContent: Box<dyn FnOnce()>,
    content: impl FnOnce(),
) {
    let scheme = currentColorScheme();
    state.updateAnchors(height, peekHeight, headerHeight);
    let offset = state.inner.offset().clamp(0.0, revealedExtent(height, peekHeight, headerHeight));
    let frontY = y + height - peekHeight - offset;

    // 背层：M3 primary 容器；appBar 常驻或随背层过渡。
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        scheme.primary,
        currentShapes().extraSmall,
        None,
        0.0,
        scheme.scrim,
    );
    if persistentAppBar {
        appBar();
    }
    backLayerContent();

    // 前层：M3 surface，顶部大圆角；stickyFrontLayer=false 时随 reveal 逐渐缩小。
    let frontHeight = if stickyFrontLayer {
        (height - (frontY - y)).max(peekHeight)
    } else {
        (height - (frontY - y) - offset * 0.5).max(peekHeight)
    };
    drawContainer(
        &composer,
        x,
        frontY,
        width,
        frontHeight,
        scheme.surface,
        currentShapes().extraLarge,
        None,
        BackdropScaffoldDefaults::FRONT_LAYER_ELEVATION,
        scheme.scrim,
    );
    if state.isRevealed() {
        crate::common::drawRRect(
            &composer,
            x,
            frontY,
            width,
            frontHeight,
            currentShapes().extraLarge.radius(width, frontHeight),
            BackdropScaffoldDefaults::frontLayerScrimColor(),
        );
    }
    content();

    // 点击前层 peek 区在 reveal / conceal 之间切换。
    let toggle = state.clone();
    rustmp_ui::EventModifier::clickable(true, move || {
        if toggle.isRevealed() { toggle.conceal() } else { toggle.reveal() }
    })
    .applyTo(&composer, x, frontY, width, peekHeight.min(frontHeight));

    if gesturesEnabled {
        state.inner.applySwipeable(
            &composer,
            x,
            frontY,
            width,
            frontHeight,
            DragOrientation::Vertical,
            true,
            SwipeableDefaults::resistanceConfig(&[0.0, state.revealedExtent()]),
            Rc::new(FixedThreshold(56.0)) as Rc<dyn ThresholdConfig>,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material2::common::renderOn;
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn backdrop_state_reveal_conceal_and_progress() {
        let context = ComposeContext::new();
        let _ = context.createWindow();
        let state = BackdropScaffoldState::new(BackdropValue::Concealed, 600.0, 56.0, 128.0);
        assert!(state.isConcealed());
        assert_eq!(state.revealedExtent(), 416.0);
        state.reveal();
        assert!(state.isRevealed());
        assert_eq!(state.requireOffset(), 416.0);
        assert_eq!(state.progress(BackdropValue::Concealed, BackdropValue::Revealed), 1.0);
        state.conceal();
        assert_eq!(state.requireOffset(), 0.0);
    }

    #[test]
    fn backdrop_scaffold_draws_back_and_front_layers() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let commands = renderOn(window, || {
            let state = BackdropScaffoldState::new(BackdropValue::Concealed, 600.0, 56.0, 128.0);
            rustmp_call!(
                BackdropScaffold,
                state,
                0.0_f32,
                0.0_f32,
                400.0_f32,
                600.0_f32,
                56.0_f32,
                128.0_f32,
                true,
                true,
                true,
                Box::new(|| {}),
                Box::new(|| {}),
                || {}
            );
        });
        assert!(commands.len() >= 2, "背层与前层都应绘制");
    }
}
