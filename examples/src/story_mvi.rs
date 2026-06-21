//! story 的 MVI 核心：Intent（用户意图）与纯映射函数。
//!
//! - Model：由 `StoryModel` 持有的一组 `MutableState`。
//! - View：composable 函数 `StoryPage` / `ExtraWindowPage` / `ModalDialogPage`。
//! - Intent：`StoryIntent`，由键盘事件映射而来。
//! - Reducer：`reduce`，把 Intent 应用到 Model，并产生打开/关闭窗口等副作用。
//!
//! 映射是纯函数，可在无 GUI 环境下单测。

#![allow(non_snake_case)]

use rustmp::material3::CheckboxState;
use winit::event::ElementState;
use winit::keyboard::{Key, NamedKey};

/// 页面编号：与 `PAGE_HELLO` / `PAGE_MULTI` / `PAGE_MODAL` / `PAGE_DOCK` / `PAGE_VIDEO` 对应。
pub const PAGE_HELLO: u32 = 0;
pub const PAGE_MULTI: u32 = 1;
pub const PAGE_MODAL: u32 = 2;
pub const PAGE_BUTTONS: u32 = 3;
pub const PAGE_DOCK: u32 = 4;
pub const PAGE_VIDEO: u32 = 5;
pub const PAGE_NAV: u32 = 6;

/// 用户意图：键盘事件翻译后的语义动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoryIntent {
    /// 切换到指定页面。
    SelectPage(u32),
    /// 打开附加窗口。
    OpenExtraWindow,
    /// 打开模态对话框。
    OpenModalDialog,
    /// Esc：关闭当前模态对话框（若存在）。
    Escape,
    /// 侧栏上/下移动（delta = -1 / +1）。
    MoveSelection(i32),
    /// Nav 页推详情。
    PushDetail(u32),
    /// Nav 页推内联对话框。
    PushAlertDialog,
    /// 无意图。
    Ignore,
}

/// MVI 的不可变 Model 快照：宿主从 `MutableState` 读取，reducer 只读它并返回新状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoryState {
    pub page: u32,
    pub openMenu: i8,
    pub modalOpen: bool,
    pub isMain: bool,
    pub navVisible: bool,
}

impl StoryState {
    pub fn new(page: u32, openMenu: i8, modalOpen: bool, isMain: bool, navVisible: bool) -> Self {
        Self { page, openMenu, modalOpen, isMain, navVisible }
    }

    pub fn with_page_and_menu(self, page: u32, openMenu: i8) -> Self {
        Self { page, openMenu, ..self }
    }
}

/// reducer 产生的纯副作用描述；宿主执行真正窗口/导航操作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoryEffect {
    None,
    OpenExtraWindow,
    OpenModalDialog,
    CloseModalDialog,
    DismissMenu,
    NavigateBack,
    DockEscape,
    MoveSelection(i32),
    PushDetail(u32),
    PushAlertDialog,
}

/// 纯 reducer：`(State, Intent) -> (State, Effect)`，不触碰 `MutableState` / 窗口 / runtime。
pub fn reduce(state: StoryState, intent: StoryIntent) -> (StoryState, StoryEffect) {
    let mut next = state;
    let effect = match intent {
        StoryIntent::SelectPage(page) => {
            next.page = page;
            next.openMenu = -1;
            StoryEffect::None
        }
        StoryIntent::OpenExtraWindow => StoryEffect::OpenExtraWindow,
        StoryIntent::OpenModalDialog if state.modalOpen => StoryEffect::None,
        StoryIntent::OpenModalDialog => StoryEffect::OpenModalDialog,
        StoryIntent::Escape => {
            if state.modalOpen {
                next.modalOpen = false;
                StoryEffect::CloseModalDialog
            } else if state.openMenu >= 0 {
                next.openMenu = -1;
                StoryEffect::DismissMenu
            } else if state.navVisible {
                StoryEffect::NavigateBack
            } else if state.isMain {
                StoryEffect::DockEscape
            } else {
                StoryEffect::None
            }
        }
        StoryIntent::MoveSelection(delta) => StoryEffect::MoveSelection(delta),
        StoryIntent::PushDetail(id) => StoryEffect::PushDetail(id),
        StoryIntent::PushAlertDialog => StoryEffect::PushAlertDialog,
        StoryIntent::Ignore => StoryEffect::None,
    };
    (next, effect)
}

/// 可点击按钮的描述（纯数据）：View 用它绘制，handler 用它命中测试。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StoryButton {
    pub label: &'static str,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub intent: StoryIntent,
}

/// 主窗口控制条按钮（位于标题栏下方；9 个等宽排布，x = 40 + i*88：
/// 宽 84 + 间隙 4，右缘 828 适配 880 宽主窗口）。
pub const CONTROL_BUTTONS: &[StoryButton] = &[
    StoryButton { label: "Hello", x: 40.0, y: 166.0, width: 84.0, height: 32.0,
        intent: StoryIntent::SelectPage(PAGE_HELLO) },
    StoryButton { label: "Multi", x: 128.0, y: 166.0, width: 84.0, height: 32.0,
        intent: StoryIntent::SelectPage(PAGE_MULTI) },
    StoryButton { label: "Modal", x: 216.0, y: 166.0, width: 84.0, height: 32.0,
        intent: StoryIntent::SelectPage(PAGE_MODAL) },
    StoryButton { label: "Buttons", x: 304.0, y: 166.0, width: 84.0, height: 32.0,
        intent: StoryIntent::SelectPage(PAGE_BUTTONS) },
    StoryButton { label: "Dock", x: 392.0, y: 166.0, width: 84.0, height: 32.0,
        intent: StoryIntent::SelectPage(PAGE_DOCK) },
    StoryButton { label: "Video", x: 480.0, y: 166.0, width: 84.0, height: 32.0,
        intent: StoryIntent::SelectPage(PAGE_VIDEO) },
    StoryButton { label: "Nav", x: 568.0, y: 166.0, width: 84.0, height: 32.0,
        intent: StoryIntent::SelectPage(PAGE_NAV) },
    StoryButton { label: "New window", x: 656.0, y: 166.0, width: 84.0, height: 32.0,
        intent: StoryIntent::OpenExtraWindow },
    StoryButton { label: "Close", x: 744.0, y: 166.0, width: 84.0, height: 32.0,
        intent: StoryIntent::Escape },
];

/// 模态对话框内的关闭按钮（坐标相对于模态窗口 460x280）。
pub const MODAL_CLOSE_BUTTON: StoryButton = StoryButton {
    label: "Close",
    x: 28.0,
    y: 220.0,
    width: 120.0,
    height: 40.0,
    intent: StoryIntent::Escape,
};

/// 命中主窗口控制条；返回 `CONTROL_BUTTONS` 中的下标。
pub fn controlButtonAt(px: f64, py: f64) -> Option<usize> {
    CONTROL_BUTTONS.iter().position(|button| {
        px >= button.x as f64 && px <= (button.x + button.width) as f64
            && py >= button.y as f64 && py <= (button.y + button.height) as f64
    })
}

/// 按下与松开命中同一控制条按钮时才产生点击意图（正则化为纯函数便于单测）。
pub fn controlClickIntent(pressed: Option<usize>, hovered: Option<usize>) -> Option<StoryIntent> {
    match (pressed, hovered) {
        (Some(pressed), Some(hovered)) if pressed == hovered => {
            CONTROL_BUTTONS.get(pressed).map(|button| button.intent)
        }
        _ => None,
    }
}

/// 命中模态对话框的关闭按钮。
pub fn modalCloseAt(px: f64, py: f64) -> bool {
    let button = MODAL_CLOSE_BUTTON;
    px >= button.x as f64 && px <= (button.x + button.width) as f64
        && py >= button.y as f64 && py <= (button.y + button.height) as f64
}

/// 三态复选框的推进顺序：Unchecked → Checked → Indeterminate → Unchecked。
pub fn nextCheckboxState(state: CheckboxState) -> CheckboxState {
    match state {
        CheckboxState::Unchecked => CheckboxState::Checked,
        CheckboxState::Checked => CheckboxState::Indeterminate,
        CheckboxState::Indeterminate => CheckboxState::Unchecked,
    }
}

/// 滑杆点击位置到值域的映射（纯函数，供 dispatch 与单测共用）。
pub fn sliderValueAt(px: f32, track_x: f32, track_w: f32, min: f32, max: f32) -> f32 {
    if track_w <= 0.0 {
        return min;
    }
    let fraction = ((px - track_x) / track_w).clamp(0.0, 1.0);
    min + fraction * (max - min)
}

/// 把逻辑键与按键状态映射为意图（纯函数，可独立测试）。
pub fn intentFromKey(key: &Key<&str>, state: ElementState) -> StoryIntent {
    intentFromKeyWithContext(key, state, false)
}

/// 带页面上下文的意图映射：Nav 页的 D/A 与方向键在此分支生效。
pub fn intentFromKeyWithContext(key: &Key<&str>, state: ElementState, navVisible: bool) -> StoryIntent {
    if state != ElementState::Pressed {
        return StoryIntent::Ignore;
    }
    match key {
        Key::Character("1") => StoryIntent::SelectPage(PAGE_HELLO),
        Key::Character("2") => StoryIntent::SelectPage(PAGE_MULTI),
        Key::Character("3") => StoryIntent::SelectPage(PAGE_MODAL),
        Key::Character("4") => StoryIntent::SelectPage(PAGE_BUTTONS),
        Key::Character("5") => StoryIntent::SelectPage(PAGE_DOCK),
        Key::Character("6") => StoryIntent::SelectPage(PAGE_VIDEO),
        Key::Character("7") => StoryIntent::SelectPage(PAGE_NAV),
        Key::Character("n") | Key::Character("N") => StoryIntent::OpenExtraWindow,
        Key::Character("m") | Key::Character("M") => StoryIntent::OpenModalDialog,
        Key::Named(NamedKey::Escape) => StoryIntent::Escape,
        Key::Named(NamedKey::ArrowUp) => StoryIntent::MoveSelection(-1),
        Key::Named(NamedKey::ArrowDown) => StoryIntent::MoveSelection(1),
        Key::Character("d") | Key::Character("D") if navVisible => StoryIntent::PushDetail(0),
        Key::Character("a") | Key::Character("A") if navVisible => StoryIntent::PushAlertDialog,
        Key::Character(s) if s.len() == 1 && s.chars().next().is_some_and(|c| c.is_ascii_digit()) => {
            let digit = s.chars().next().unwrap().to_digit(10).unwrap();
            StoryIntent::SelectPage(if digit == 0 { 9 } else { digit - 1 })
        }
        _ => StoryIntent::Ignore,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::SmolStr;

    fn key(ch: &'static str) -> Key<SmolStr> {
        Key::Character(SmolStr::new(ch))
    }

    #[test]
    fn maps_number_keys_to_page_selection() {
        assert_eq!(
            intentFromKey(&key("1").as_ref(), ElementState::Pressed),
            StoryIntent::SelectPage(PAGE_HELLO)
        );
        assert_eq!(
            intentFromKey(&key("2").as_ref(), ElementState::Pressed),
            StoryIntent::SelectPage(PAGE_MULTI)
        );
        assert_eq!(
            intentFromKey(&key("3").as_ref(), ElementState::Pressed),
            StoryIntent::SelectPage(PAGE_MODAL)
        );
        assert_eq!(
            intentFromKey(&key("4").as_ref(), ElementState::Pressed),
            StoryIntent::SelectPage(PAGE_BUTTONS)
        );
        assert_eq!(
            intentFromKey(&key("5").as_ref(), ElementState::Pressed),
            StoryIntent::SelectPage(PAGE_DOCK)
        );
        assert_eq!(
            intentFromKey(&key("6").as_ref(), ElementState::Pressed),
            StoryIntent::SelectPage(PAGE_VIDEO)
        );
    }

    #[test]
    fn maps_shortcut_keys_case_insensitively() {
        assert_eq!(
            intentFromKey(&key("n").as_ref(), ElementState::Pressed),
            StoryIntent::OpenExtraWindow
        );
        assert_eq!(
            intentFromKey(&key("N").as_ref(), ElementState::Pressed),
            StoryIntent::OpenExtraWindow
        );
        assert_eq!(
            intentFromKey(&key("m").as_ref(), ElementState::Pressed),
            StoryIntent::OpenModalDialog
        );
        assert_eq!(
            intentFromKey(&key("M").as_ref(), ElementState::Pressed),
            StoryIntent::OpenModalDialog
        );
    }

    #[test]
    fn control_button_hit_test_maps_to_intents() {
        let first = &CONTROL_BUTTONS[0];
        assert_eq!(
            controlButtonAt((first.x + 1.0) as f64, (first.y + 1.0) as f64),
            Some(0)
        );
        assert_eq!(controlButtonAt(10.0, 10.0), None);
        assert_eq!(controlButtonAt(999.0, 999.0), None);

        let new_index = CONTROL_BUTTONS
            .iter()
            .position(|b| b.intent == StoryIntent::OpenExtraWindow)
            .unwrap();
        let new_button = &CONTROL_BUTTONS[new_index];
        assert_eq!(controlButtonAt((new_button.x + 5.0) as f64, (new_button.y + 5.0) as f64),
            Some(new_index));
        let close = CONTROL_BUTTONS.last().unwrap();
        assert_eq!(close.intent, StoryIntent::Escape);
    }

    #[test]
    fn click_requires_press_and_release_on_same_button() {
        assert_eq!(controlClickIntent(Some(0), Some(0)), Some(StoryIntent::SelectPage(PAGE_HELLO)));
        // Dock 页按钮（控制条第 5 个）。
        assert_eq!(controlClickIntent(Some(4), Some(4)), Some(StoryIntent::SelectPage(PAGE_DOCK)));
        let new_index = CONTROL_BUTTONS
            .iter()
            .position(|b| b.intent == StoryIntent::OpenExtraWindow)
            .unwrap();
        assert_eq!(
            controlClickIntent(Some(new_index), Some(new_index)),
            Some(StoryIntent::OpenExtraWindow)
        );
        // 按下后移出按钮再松开：不触发。
        assert_eq!(controlClickIntent(Some(0), Some(1)), None);
        assert_eq!(controlClickIntent(Some(0), None), None);
        assert_eq!(controlClickIntent(None, Some(0)), None);
        assert_eq!(controlClickIntent(Some(99), Some(99)), None);
    }

    #[test]
    fn modal_close_hit_test_covers_only_button_rect() {
        assert!(modalCloseAt(MODAL_CLOSE_BUTTON.x as f64 + 5.0, MODAL_CLOSE_BUTTON.y as f64 + 5.0));
        assert!(!modalCloseAt(5.0, 5.0));
        assert!(!modalCloseAt(300.0, 250.0));
    }

    #[test]
    fn ignores_released_and_unknown_keys() {
        assert_eq!(
            intentFromKey(&key("2").as_ref(), ElementState::Released),
            StoryIntent::Ignore
        );
        assert_eq!(
            intentFromKey(&key("x").as_ref(), ElementState::Pressed),
            StoryIntent::Ignore
        );
        assert_eq!(
            intentFromKey(&Key::Named(NamedKey::Escape).as_ref(), ElementState::Pressed),
            StoryIntent::Escape
        );
    }

    #[test]
    fn reducer_is_pure_and_returns_effects() {
        let state = StoryState::new(0, 1, false, true, false);
        let (next, effect) = reduce(state, StoryIntent::SelectPage(3));
        assert_eq!(next.page, 3);
        assert_eq!(next.openMenu, -1);
        assert_eq!(effect, StoryEffect::None);
        assert_eq!(state.page, 0, "原状态不被修改");

        let (next, effect) = reduce(next, StoryIntent::Escape);
        assert_eq!(effect, StoryEffect::DockEscape);
        assert_eq!(next, state.with_page_and_menu(3, -1));

        let modal = StoryState::new(2, -1, true, true, false);
        let (next, effect) = reduce(modal, StoryIntent::Escape);
        assert!(!next.modalOpen);
        assert_eq!(effect, StoryEffect::CloseModalDialog);

        let nav = StoryState::new(PAGE_NAV, -1, false, true, true);
        assert_eq!(reduce(nav, StoryIntent::Escape).1, StoryEffect::NavigateBack);
        assert_eq!(reduce(nav, StoryIntent::PushAlertDialog).1, StoryEffect::PushAlertDialog);
    }

    #[test]
    fn tri_state_and_slider_mappings_match_compose_expectations() {
        assert_eq!(nextCheckboxState(CheckboxState::Unchecked), CheckboxState::Checked);
        assert_eq!(nextCheckboxState(CheckboxState::Checked), CheckboxState::Indeterminate);
        assert_eq!(nextCheckboxState(CheckboxState::Indeterminate), CheckboxState::Unchecked);
        assert_eq!(sliderValueAt(75.0, 50.0, 100.0, 0.0, 10.0), 2.5);
        assert_eq!(sliderValueAt(10.0, 50.0, 100.0, 0.0, 10.0), 0.0);
        assert_eq!(sliderValueAt(200.0, 50.0, 100.0, 0.0, 10.0), 10.0);
        assert_eq!(sliderValueAt(80.0, 0.0, 0.0, 1.0, 2.0), 1.0);
    }
}
