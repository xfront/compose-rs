//! 对齐 `androidx.compose.foundation.interaction` 的交互数据模型。
//!
//! Kotlin 侧 `InteractionSource.interactions` 是 coroutines `Flow`，Rust 运行时没有协程；
//! 这里用 `SnapshotStateList<Interaction>` 承载已发射的交互事件，并用派生状态近似
//! `collectIsPressedAsState` 等 Flow 收集 API。交互开始/结束事件通过 id 配对，
//! 因此按下、悬停、拖拽、焦点状态都能从事件序列中还原。

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use rustmp_runtime::runtime::collections::SnapshotStateList;
use rustmp_runtime::runtime::derived::{derivedStateOf, DerivedState};

/// 对齐 Kotlin `Offset` 的二维坐标（像素）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offset {
    pub x: f32,
    pub y: f32,
}

impl Offset {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn zero() -> Self {
        Self { x: 0.0, y: 0.0 }
    }

    pub fn plus(self, other: Self) -> Self {
        Self { x: self.x + other.x, y: self.y + other.y }
    }

    pub fn minus(self, other: Self) -> Self {
        Self { x: self.x - other.x, y: self.y - other.y }
    }

    pub fn times(self, scalar: f32) -> Self {
        Self { x: self.x * scalar, y: self.y * scalar }
    }

    pub fn getDistance(self) -> f32 {
        self.x.hypot(self.y)
    }
}

/// `PressInteraction.Press` 的句柄：id 用于与 Release/Cancel 配对。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Press {
    pub id: u64,
    pub pressPosition: Offset,
}

/// 对齐 `PressInteraction.kt`：Press / Release / Cancel。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PressInteraction {
    Press(Press),
    Release(Press),
    Cancel(Press),
}

/// `HoverInteraction.Enter` 的句柄。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HoverEnter {
    pub id: u64,
}

/// 对齐 `HoverInteraction.kt`：Enter / Exit。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoverInteraction {
    Enter(HoverEnter),
    Exit(HoverEnter),
}

/// `DragInteraction.Start` 的句柄。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DragStart {
    pub id: u64,
}

/// 对齐 `DragInteraction.kt`：Start / Stop / Cancel。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragInteraction {
    Start(DragStart),
    Stop(DragStart),
    Cancel(DragStart),
}

/// `FocusInteraction.Focus` 的句柄。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Focus {
    pub id: u64,
}

/// 对齐 `FocusInteraction.kt`：Focus / Unfocus。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusInteraction {
    Focus(Focus),
    Unfocus(Focus),
}

/// 所有交互事件的统一载体；对应 Kotlin 的 `Interaction` 接口。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Interaction {
    Press(PressInteraction),
    Hover(HoverInteraction),
    Drag(DragInteraction),
    Focus(FocusInteraction),
}

impl From<PressInteraction> for Interaction {
    fn from(value: PressInteraction) -> Self {
        Self::Press(value)
    }
}

impl From<HoverInteraction> for Interaction {
    fn from(value: HoverInteraction) -> Self {
        Self::Hover(value)
    }
}

impl From<DragInteraction> for Interaction {
    fn from(value: DragInteraction) -> Self {
        Self::Drag(value)
    }
}

impl From<FocusInteraction> for Interaction {
    fn from(value: FocusInteraction) -> Self {
        Self::Focus(value)
    }
}

/// 对齐 `InteractionSource` 的只读观察面。
pub trait InteractionSource {
    /// 返回当前已发射的交互事件快照。
    fn interactions(&self) -> Vec<Interaction>;

    fn isPressed(&self) -> bool {
        activeIds(
            &self.interactions(),
            |interaction| match interaction {
                Interaction::Press(PressInteraction::Press(press)) => Some(press.id),
                _ => None,
            },
            |interaction| match interaction {
                Interaction::Press(PressInteraction::Release(press))
                | Interaction::Press(PressInteraction::Cancel(press)) => Some(press.id),
                _ => None,
            },
        )
    }

    fn isHovered(&self) -> bool {
        activeIds(
            &self.interactions(),
            |interaction| match interaction {
                Interaction::Hover(HoverInteraction::Enter(enter)) => Some(enter.id),
                _ => None,
            },
            |interaction| match interaction {
                Interaction::Hover(HoverInteraction::Exit(enter)) => Some(enter.id),
                _ => None,
            },
        )
    }

    fn isDragged(&self) -> bool {
        activeIds(
            &self.interactions(),
            |interaction| match interaction {
                Interaction::Drag(DragInteraction::Start(start)) => Some(start.id),
                _ => None,
            },
            |interaction| match interaction {
                Interaction::Drag(DragInteraction::Stop(start))
                | Interaction::Drag(DragInteraction::Cancel(start)) => Some(start.id),
                _ => None,
            },
        )
    }

    fn isFocused(&self) -> bool {
        activeIds(
            &self.interactions(),
            |interaction| match interaction {
                Interaction::Focus(FocusInteraction::Focus(focus)) => Some(focus.id),
                _ => None,
            },
            |interaction| match interaction {
                Interaction::Focus(FocusInteraction::Unfocus(focus)) => Some(focus.id),
                _ => None,
            },
        )
    }
}

fn activeIds(
    interactions: &[Interaction],
    start: impl Fn(Interaction) -> Option<u64>,
    end: impl Fn(Interaction) -> Option<u64>,
) -> bool {
    let mut active = HashSet::new();
    for interaction in interactions {
        if let Some(id) = start(*interaction) {
            active.insert(id);
        }
        if let Some(id) = end(*interaction) {
            active.remove(&id);
        }
    }
    !active.is_empty()
}

/// 对齐 `MutableInteractionSource`，但用同步集合替代 `MutableSharedFlow`。
#[derive(Clone)]
pub struct MutableInteractionSource {
    interactions: SnapshotStateList<Interaction>,
    next_id: Rc<Cell<u64>>,
}

impl Default for MutableInteractionSource {
    fn default() -> Self {
        Self::new()
    }
}

impl MutableInteractionSource {
    pub fn new() -> Self {
        Self {
            interactions: SnapshotStateList::new(),
            next_id: Rc::new(Cell::new(1)),
        }
    }

    fn nextId(&self) -> u64 {
        let id = self.next_id.get();
        self.next_id.set(id.wrapping_add(1));
        id
    }

    /// 对齐 `tryEmit`：同步实现总是成功。
    pub fn tryEmit(&self, interaction: Interaction) -> bool {
        self.interactions.add(interaction);
        true
    }

    /// 对齐 `emit`；运行时无挂起点，直接转发到 `tryEmit`。
    pub fn emit(&self, interaction: Interaction) {
        self.tryEmit(interaction);
    }

    /// 发射一次按下，并返回与 Release/Cancel 配对的句柄。
    pub fn press(&self, pressPosition: Offset) -> Press {
        let press = Press { id: self.nextId(), pressPosition };
        self.emit(PressInteraction::Press(press).into());
        press
    }

    pub fn release(&self, press: Press) {
        self.emit(PressInteraction::Release(press).into());
    }

    pub fn cancelPress(&self, press: Press) {
        self.emit(PressInteraction::Cancel(press).into());
    }

    pub fn enterHover(&self) -> HoverEnter {
        let enter = HoverEnter { id: self.nextId() };
        self.emit(HoverInteraction::Enter(enter).into());
        enter
    }

    pub fn exitHover(&self, enter: HoverEnter) {
        self.emit(HoverInteraction::Exit(enter).into());
    }

    pub fn startDrag(&self) -> DragStart {
        let start = DragStart { id: self.nextId() };
        self.emit(DragInteraction::Start(start).into());
        start
    }

    pub fn stopDrag(&self, start: DragStart) {
        self.emit(DragInteraction::Stop(start).into());
    }

    pub fn cancelDrag(&self, start: DragStart) {
        self.emit(DragInteraction::Cancel(start).into());
    }

    pub fn focus(&self) -> Focus {
        let focus = Focus { id: self.nextId() };
        self.emit(FocusInteraction::Focus(focus).into());
        focus
    }

    pub fn unfocus(&self, focus: Focus) {
        self.emit(FocusInteraction::Unfocus(focus).into());
    }

    /// 移除一条已发射的事件；返回是否命中。
    pub fn remove(&self, interaction: &Interaction) -> bool {
        let items = self.interactions.snapshot();
        let Some(index) = items.iter().position(|item| item == interaction) else {
            return false;
        };
        self.interactions.removeAt(index);
        true
    }

    pub fn clear(&self) {
        self.interactions.clear();
    }
}

impl InteractionSource for MutableInteractionSource {
    fn interactions(&self) -> Vec<Interaction> {
        self.interactions.snapshot()
    }
}

/// 对齐 `MutableInteractionSource()` 工厂函数。
pub fn mutableInteractionSourceOf() -> MutableInteractionSource {
    MutableInteractionSource::new()
}

/// `InteractionSource.collectIsPressedAsState()` 的同步近似。
pub fn collectIsPressedAsState(
    source: &MutableInteractionSource,
) -> DerivedState<bool> {
    let source = source.clone();
    derivedStateOf(move || source.isPressed())
}

/// `InteractionSource.collectIsHoveredAsState()` 的同步近似。
pub fn collectIsHoveredAsState(
    source: &MutableInteractionSource,
) -> DerivedState<bool> {
    let source = source.clone();
    derivedStateOf(move || source.isHovered())
}

/// `InteractionSource.collectIsDraggedAsState()` 的同步近似。
pub fn collectIsDraggedAsState(
    source: &MutableInteractionSource,
) -> DerivedState<bool> {
    let source = source.clone();
    derivedStateOf(move || source.isDragged())
}

/// `InteractionSource.collectIsFocusedAsState()` 的同步近似。
pub fn collectIsFocusedAsState(
    source: &MutableInteractionSource,
) -> DerivedState<bool> {
    let source = source.clone();
    derivedStateOf(move || source.isFocused())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn press_state_follows_press_release_and_cancel() {
        let _context = ComposeContext::new();
        let source = mutableInteractionSourceOf();
        let pressed = collectIsPressedAsState(&source);

        assert!(!pressed.value());
        let first = source.press(Offset::new(4.0, 8.0));
        assert!(pressed.value());
        let second = source.press(Offset::new(5.0, 9.0));
        assert!(pressed.value());
        source.release(first);
        assert!(pressed.value());
        source.cancelPress(second);
        assert!(!pressed.value());
    }

    #[test]
    fn hover_drag_and_focus_states_are_derived_from_events() {
        let _context = ComposeContext::new();
        let source = mutableInteractionSourceOf();
        let hovered = collectIsHoveredAsState(&source);
        let dragged = collectIsDraggedAsState(&source);
        let focused = collectIsFocusedAsState(&source);

        let enter = source.enterHover();
        let start = source.startDrag();
        let focus = source.focus();
        assert!(hovered.value());
        assert!(dragged.value());
        assert!(focused.value());

        source.exitHover(enter);
        source.stopDrag(start);
        source.unfocus(focus);
        assert!(!hovered.value());
        assert!(!dragged.value());
        assert!(!focused.value());
    }

    #[test]
    fn emitted_events_can_be_removed_and_cleared() {
        let _context = ComposeContext::new();
        let source = mutableInteractionSourceOf();
        let event: Interaction = PressInteraction::Press(Press {
            id: 9,
            pressPosition: Offset::new(0.0, 0.0),
        })
        .into();
        source.emit(event);
        assert_eq!(source.interactions().len(), 1);
        assert!(source.remove(&event));
        assert!(!source.remove(&event));
        source.emit(event);
        source.clear();
        assert!(source.interactions().is_empty());
    }
}
