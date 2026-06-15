//! 对齐 `androidx.compose.ui.input.pointer` 的纯事件模型。
//!
//! KMP 的 `AwaitPointerEventScope` 是 suspend API；这里用同步作用域和状态机近似，
//! 保留事件字段与传递阶段，供控件层转换为 `InputActions`。

use rustmp_foundation::Offset;

use crate::InputActions;

/// 对齐 `PointerId`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PointerId(pub u64);

impl PointerId {
    pub fn raw(self) -> u64 {
        self.0
    }
}

/// 对齐 `PointerEventType`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerEventType {
    Press,
    Release,
    Move,
    Enter,
    Exit,
    Scroll,
    Zoom,
}

/// 对齐 `PointerButton`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Primary,
    Secondary,
    Tertiary,
    Back,
    Forward,
}

/// 对齐 `KeyboardModifiers`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyboardModifiers {
    pub altPressed: bool,
    pub ctrlPressed: bool,
    pub metaPressed: bool,
    pub shiftPressed: bool,
}

/// 对齐 `PointerInputChange`：当前/上一次位置与按压状态。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerInputChange {
    pub id: PointerId,
    pub uptimeMillis: u64,
    pub position: Offset,
    pub pressed: bool,
    pub pressure: f32,
    pub previousPosition: Offset,
    pub previousPressed: bool,
    pub previousPressure: f32,
    pub eventType: PointerEventType,
    pub scrollDelta: Offset,
    pub scaleFactor: f32,
    pub panOffset: Offset,
    pub consumed: bool,
}

impl PointerInputChange {
    pub fn new(
        id: PointerId,
        eventType: PointerEventType,
        position: Offset,
        pressed: bool,
        previousPosition: Offset,
        previousPressed: bool,
    ) -> Self {
        Self {
            id,
            uptimeMillis: 0,
            position,
            pressed,
            pressure: if pressed { 1.0 } else { 0.0 },
            previousPosition,
            previousPressed,
            previousPressure: if previousPressed { 1.0 } else { 0.0 },
            eventType,
            scrollDelta: Offset::zero(),
            scaleFactor: 1.0,
            panOffset: Offset::zero(),
            consumed: false,
        }
    }

    pub fn changedToDown(&self) -> bool {
        !self.previousPressed && self.pressed
    }

    pub fn changedToUp(&self) -> bool {
        self.previousPressed && !self.pressed
    }

    pub fn positionChange(&self) -> Offset {
        self.position.minus(self.previousPosition)
    }

    pub fn consume(&mut self) {
        self.consumed = true;
    }
}

/// 对齐 `PointerEvent`。
#[derive(Clone, Debug, PartialEq)]
pub struct PointerEvent {
    pub changes: Vec<PointerInputChange>,
    pub eventType: PointerEventType,
    pub buttons: Vec<PointerButton>,
    pub keyboardModifiers: KeyboardModifiers,
    pub pass: PointerEventPass,
}

impl PointerEvent {
    pub fn new(eventType: PointerEventType, pass: PointerEventPass) -> Self {
        Self {
            changes: Vec::new(),
            eventType,
            buttons: Vec::new(),
            keyboardModifiers: KeyboardModifiers::default(),
            pass,
        }
    }

    pub fn withChange(mut self, change: PointerInputChange) -> Self {
        self.changes.push(change);
        self
    }
}

/// 对齐 `PointerEventPass`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerEventPass {
    Initial,
    Main,
    Final,
}

/// 对齐 `Modifier.pointerInput` 的纯配置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointerInputConfig {
    pub key: u64,
    pub pass: PointerEventPass,
}

/// 同步版 `AwaitPointerEventScope`：按 pass 取下一个事件。
pub struct PointerInputScope<'a> {
    events: &'a [PointerEvent],
    pass: PointerEventPass,
}

impl<'a> PointerInputScope<'a> {
    pub fn new(events: &'a [PointerEvent], pass: PointerEventPass) -> Self {
        Self { events, pass }
    }

    pub fn awaitPointerEvent(&self) -> Option<PointerEvent> {
        self.events
            .iter()
            .find(|event| event.pass == self.pass)
            .cloned()
    }
}

/// Press -> focus / Release -> unfocus / Scroll -> scroll 的简化映射。
pub fn pointerEventToActions(event: &PointerEvent) -> Vec<InputActions> {
    let mut actions = Vec::new();
    match event.eventType {
        PointerEventType::Press => actions.push(InputActions::focused(true)),
        PointerEventType::Release => actions.push(InputActions::focused(false)),
        PointerEventType::Scroll => {
            for change in &event.changes {
                actions.push(InputActions::scroll(change.scrollDelta.y));
            }
        }
        _ => {}
    }
    actions
}

/// 同步点击检测状态机：按下后在同一 id 上抬手视为一次点击。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PressGestureDetector {
    pressed: Option<PointerId>,
}

impl PressGestureDetector {
    pub fn process(&mut self, event: &PointerEvent) -> bool {
        for change in &event.changes {
            if change.changedToDown() {
                self.pressed = Some(change.id);
            } else if change.changedToUp() && self.pressed == Some(change.id) {
                self.pressed = None;
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(eventType: PointerEventType, pressed: bool, x: f32) -> PointerInputChange {
        PointerInputChange::new(
            PointerId(1),
            eventType,
            Offset::new(x, 0.0),
            pressed,
            Offset::new(x - 1.0, 0.0),
            !pressed,
        )
    }

    #[test]
    fn pointer_change_reports_edges_and_delta() {
        let down = change(PointerEventType::Press, true, 5.0);
        assert!(down.changedToDown());
        assert!(!down.changedToUp());
        assert_eq!(down.positionChange(), Offset::new(1.0, 0.0));
    }

    #[test]
    fn pointer_scope_respects_event_pass() {
        let main_event = PointerEvent::new(PointerEventType::Move, PointerEventPass::Main)
            .withChange(change(PointerEventType::Move, true, 2.0));
        let events = vec![main_event.clone()];
        let scope = PointerInputScope::new(&events, PointerEventPass::Main);
        assert_eq!(scope.awaitPointerEvent(), Some(main_event));
        let initial = PointerInputScope::new(&events, PointerEventPass::Initial);
        assert_eq!(initial.awaitPointerEvent(), None);
    }

    #[test]
    fn press_detector_emits_click_on_matching_release() {
        let mut detector = PressGestureDetector::default();
        let down = PointerEvent::new(PointerEventType::Press, PointerEventPass::Main)
            .withChange(change(PointerEventType::Press, true, 1.0));
        let up = PointerEvent::new(PointerEventType::Release, PointerEventPass::Main)
            .withChange(change(PointerEventType::Release, false, 1.0));
        assert!(!detector.process(&down));
        assert!(detector.process(&up));
    }
}
