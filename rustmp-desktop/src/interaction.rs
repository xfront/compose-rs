//! 桌面事件路由：把 winit 事件翻译成 runtime 语义交互，再回退到领域组件与业务 handler。
//! 语义命中 / 捕获 / 键盘分发本体在 `rustmp-runtime`，这里只做平台适配与顺序编排。

use crate::winit::event::{ElementState, Ime, MouseButton, WindowEvent};
use crate::winit::window::{CursorIcon, ResizeDirection};

use rustmp_runtime::prelude::{
    clearCopy, dispatchHover, dispatchInteractionKey, dispatchPointer, dispatchWheel,
    hasPointerCapture, hitInteraction, providePaste, takeCopy, InteractionKey, PointerPhase,
};
use rustmp_runtime::runtime::WindowId;

use crate::key::interactionKeyWithModifiers;
use crate::window_components::{ComponentButton, WheelDelta};
use crate::DesktopApp;

/// 边缘热区宽度（逻辑/物理像素一致，边框 6px、角部 14px 加宽便于抓握）。
const RESIZE_EDGE: f64 = 6.0;
const RESIZE_CORNER: f64 = 14.0;

/// 无边框窗口边缘命中：返回 winit 原生缩放方向（8 向）。
///
/// 边缘 6px 触发单边；两轴同时进入 14px 内视为角部（四角 8 向）。
/// 小于 2×角宽的窗口不提供缩放区（全是角会盖满内容）。
pub(crate) fn resizeDirectionAt(w: f64, h: f64, x: f64, y: f64) -> Option<ResizeDirection> {
    if w < RESIZE_CORNER * 2.0 || h < RESIZE_CORNER * 2.0 {
        return None;
    }
    let nearL = x < RESIZE_CORNER;
    let nearR = x > w - RESIZE_CORNER;
    let nearT = y < RESIZE_CORNER;
    let nearB = y > h - RESIZE_CORNER;
    let edgeL = x < RESIZE_EDGE;
    let edgeR = x > w - RESIZE_EDGE;
    let edgeT = y < RESIZE_EDGE;
    let edgeB = y > h - RESIZE_EDGE;
    // 角部区域（两轴都在 14px 内）必然触发两个方向；单边只在 6px 内触发。
    let north = edgeT || (nearT && (nearL || nearR));
    let south = edgeB || (nearB && (nearL || nearR));
    let west = edgeL || (nearL && (nearT || nearB));
    let east = edgeR || (nearR && (nearT || nearB));
    match (west, east, north, south) {
        (true, false, true, false) => Some(ResizeDirection::NorthWest),
        (false, true, true, false) => Some(ResizeDirection::NorthEast),
        (true, false, false, true) => Some(ResizeDirection::SouthWest),
        (false, true, false, true) => Some(ResizeDirection::SouthEast),
        (true, false, false, false) => Some(ResizeDirection::West),
        (false, true, false, false) => Some(ResizeDirection::East),
        (false, false, true, false) => Some(ResizeDirection::North),
        (false, false, false, true) => Some(ResizeDirection::South),
        _ => None,
    }
}

/// 缩放方向对应的光标图标。
fn resizeCursorIcon(direction: ResizeDirection) -> CursorIcon {
    match direction {
        ResizeDirection::West | ResizeDirection::East => CursorIcon::EwResize,
        ResizeDirection::North | ResizeDirection::South => CursorIcon::NsResize,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::NwseResize,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::NeswResize,
    }
}

impl DesktopApp {
    /// 无边框窗口的边缘缩放区维护：命中时记录方向并切换光标图标，
    /// 离开 / 最大化 / 有系统边框时清除并恢复默认光标。
    fn updateResizeZone(&mut self, id: WindowId, x: f64, y: f64) {
        let zone = self
            .windows
            .get(&id)
            .filter(|state| state.config.undecorated && !state.winit.is_maximized())
            .and_then(|state| {
                let size = state.winit.inner_size();
                resizeDirectionAt(size.width as f64, size.height as f64, x, y)
            });
        match zone {
            Some(direction) => {
                if self.resizeZones.get(&id) != Some(&direction) {
                    if let Some(state) = self.windows.get(&id) {
                        state.winit.set_cursor(resizeCursorIcon(direction));
                    }
                }
                self.resizeZones.insert(id, direction);
            }
            None => {
                if self.resizeZones.remove(&id).is_some() {
                    if let Some(state) = self.windows.get(&id) {
                        state.winit.set_cursor(CursorIcon::Default);
                    }
                }
            }
        }
    }

    /// 无边框窗口边缘按下：发起 winit 原生 `drag_resize_window`（WM 接管缩放）。
    /// 平台不支持 / 已最大化时返回 false，回退到普通控件交互。
    fn beginWindowResize(&mut self, id: WindowId) -> bool {
        let direction = self.resizeZones.get(&id).copied();
        match direction {
            Some(direction) => self
                .windows
                .get(&id)
                .map(|state| state.winit.drag_resize_window(direction).is_ok())
                .unwrap_or(false),
            None => false,
        }
    }

    /// 本轮事件是否已被控件交互消费。事件处理器据此决定是否回退到应用级快捷键 / 点击逻辑。
    pub fn isInteractionConsumed(&self) -> bool {
        self.interactionConsumed
    }

    /// 指定窗口最近一次指针位置（逻辑像素）；未移动过时为 (0, 0)。
    pub fn pointer(&self, id: WindowId) -> (f64, f64) {
        self.components.borrow().pointers.get(id)
    }

    /// 注册一个窗口事件组件：领域逻辑（dock / video / nav / 滚动 / 模态 / 快捷键）
    /// 以组件形式挂接，由 desktop 的事件骨架统一派发，应用侧不再写 `window_handler`。
    pub fn registerEventComponent(&mut self, id: WindowId, component: Box<dyn crate::WindowEventComponent>) {
        self.components.borrow_mut().components.register(id, component);
    }

    /// 派发语义键：在 Copy/Cut/Paste 前后与系统剪贴板对接，其余键直接分发。
    fn dispatchClipboardKey(&mut self, id: WindowId, key: &InteractionKey) -> bool {
        match key {
            InteractionKey::Paste => {
                if let Some(text) = self.clipboard.as_mut().and_then(|c| c.get_text()) {
                    providePaste(text);
                }
                dispatchInteractionKey(id, key)
            }
            InteractionKey::Copy | InteractionKey::Cut => {
                clearCopy();
                let consumed = dispatchInteractionKey(id, key);
                if let Some(text) = takeCopy() {
                    if let Some(clipboard) = self.clipboard.as_mut() {
                        clipboard.set_text(&text);
                    }
                }
                consumed
            }
            _ => dispatchInteractionKey(id, key),
        }
    }

    /// 宿主级控件交互路由：把原始窗口事件翻译为控件语义并优先派发。
    /// 返回本轮事件是否被控件消费；`CursorMoved` 同时更新指针快照。
    pub(crate) fn routeInteraction(&mut self, id: WindowId, event: &WindowEvent) -> bool {
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.components.borrow_mut().pointers.set(id, position.x, position.y);
                // 无边框窗口：维护边缘缩放区并切换光标（不消费移动事件）。
                self.updateResizeZone(id, position.x, position.y);
                // 拖动捕获期间，移动继续派发给捕获控件（即使指针移出原矩形）；
                // 无捕获时把移动派发给纯悬停观察区（hoverable 的进入边沿）。
                if hasPointerCapture(id) {
                    dispatchPointer(id, PointerPhase::Move, position.x as f32, position.y as f32)
                } else {
                    dispatchHover(id, position.x as f32, position.y as f32)
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
                false
            }
            WindowEvent::KeyboardInput { event: key, .. }
                if key.state == ElementState::Pressed =>
            {
                let interactionKey =
                    interactionKeyWithModifiers(&key.logical_key.as_ref(), self.modifiers);
                self.dispatchClipboardKey(id, &interactionKey)
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                dispatchInteractionKey(id, &InteractionKey::Commit(text.clone()))
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                dispatchInteractionKey(id, &InteractionKey::Preedit(text.clone()))
            }
            WindowEvent::Ime(Ime::Disabled) => {
                dispatchInteractionKey(id, &InteractionKey::ImeDisabled)
            }
            WindowEvent::Ime(Ime::Enabled) => false,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                // 无边框窗口边缘优先：命中缩放区则交给 WM 原生缩放，不派发控件交互。
                if self.beginWindowResize(id) {
                    return true;
                }
                let (px, py) = self.pointer(id);
                dispatchPointer(id, PointerPhase::Down, px as f32, py as f32)
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } => {
                let (px, py) = self.pointer(id);
                // 拖动中：Up 结束捕获；否则视为普通点击命中。
                if hasPointerCapture(id) {
                    dispatchPointer(id, PointerPhase::Up, px as f32, py as f32)
                } else {
                    hitInteraction(id, px as f32, py as f32)
                }
            }
            WindowEvent::Focused(false) if hasPointerCapture(id) => {
                dispatchPointer(id, PointerPhase::Cancel, 0.0, 0.0)
            }
            _ => false,
        }
    }

    /// 调用窗口的业务事件处理器；take/put 以支持回调内增删窗口。
    pub(crate) fn dispatch_event(&mut self, id: WindowId, event: &WindowEvent) {
        let Some(mut handler) = self.windows.get_mut(&id).and_then(|state| state.handler.take()) else {
            return;
        };
        handler(self, id, event);
        if let Some(state) = self.windows.get_mut(&id) {
            state.handler = Some(handler);
        }
    }

    /// 把原始事件派发给该窗口注册的领域组件。
    /// 顺序与 story 旧 `window_handler` 一致：指针/滚轮/键盘/焦点/关闭/尺寸。
    pub(crate) fn dispatchComponents(&mut self, id: WindowId, event: &WindowEvent) {
        let consumed = self.interactionConsumed;
        let components = self.components.clone();
        match event {
            WindowEvent::Resized(size) => {
                let (w, h) = (size.width as f32, size.height as f32);
                components.borrow_mut().components.dispatch(id, |c| c.onResize(self, id, w, h));
            }
            WindowEvent::KeyboardInput { event: key, .. } => {
                if key.state != ElementState::Pressed {
                    return;
                }
                let key = key.logical_key.as_ref();
                let mut handled = false;
                components.borrow_mut().components.dispatch(id, |c| {
                    if c.onKeyboard(self, id, &key, consumed) {
                        handled = true;
                    }
                });
                self.interactionConsumed |= handled;
            }
            WindowEvent::CursorMoved { position, .. } => {
                let (x, y) = (position.x, position.y);
                components.borrow_mut().components.dispatch(id, |c| c.onCursorMoved(self, id, x, y));
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let button = ComponentButton::fromWinit(*button);
                let (px, py) = self.pointer(id);
                let (px, py) = (px as f32, py as f32);
                match state {
                    ElementState::Pressed => components.borrow_mut().components.dispatch(id, |c| {
                        c.onPointerDown(self, id, button, px, py)
                    }),
                    ElementState::Released => components.borrow_mut().components.dispatch(id, |c| {
                        c.onPointerUp(self, id, button, px, py)
                    }),
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let delta = WheelDelta::fromWinit(*delta);
                let (px, py) = self.pointer(id);
                // WheelDelta 已归一为滚动位置增量（正 = 向下滚动），与 ScrollState 同向。
                let (_, dy) = delta.pixels();
                // 控件自登记滚轮区优先；未被消费才回退到领域组件。
                let wheel_consumed = dispatchWheel(id, px as f32, py as f32, dy);
                if !wheel_consumed {
                    components.borrow_mut().components.dispatch(id, |c| {
                        c.onMouseWheel(self, id, delta, px as f32, py as f32)
                    });
                }
            }
            WindowEvent::Focused(false) => {
                components.borrow_mut().components.dispatch(id, |c| c.onFocusLost(self, id));
            }
            WindowEvent::CloseRequested => {
                components.borrow_mut().components.dispatch(id, |c| c.onCloseRequested(self, id));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DesktopApp;

    #[test]
    fn desktop_app_interaction_defaults_are_inert() {
        let app = DesktopApp::new();
        assert!(!app.isInteractionConsumed(), "初始无控件消费");
        assert_eq!(app.pointer(WindowId(42)), (0.0, 0.0), "未移动过的窗口指针为原点");
    }

    #[test]
    fn resize_direction_covers_edges_and_corners() {
        use crate::winit::window::ResizeDirection;
        let (w, h) = (800.0, 600.0);
        // 四条边（6px 内）。
        assert!(matches!(
            resizeDirectionAt(w, h, 3.0, 300.0),
            Some(ResizeDirection::West)
        ));
        assert!(matches!(
            resizeDirectionAt(w, h, 798.0, 300.0),
            Some(ResizeDirection::East)
        ));
        assert!(matches!(
            resizeDirectionAt(w, h, 400.0, 2.0),
            Some(ResizeDirection::North)
        ));
        assert!(matches!(
            resizeDirectionAt(w, h, 400.0, 598.0),
            Some(ResizeDirection::South)
        ));
        // 四角（两轴 14px 内）。
        assert!(matches!(
            resizeDirectionAt(w, h, 4.0, 4.0),
            Some(ResizeDirection::NorthWest)
        ));
        assert!(matches!(
            resizeDirectionAt(w, h, 796.0, 4.0),
            Some(ResizeDirection::NorthEast)
        ));
        assert!(matches!(
            resizeDirectionAt(w, h, 4.0, 596.0),
            Some(ResizeDirection::SouthWest)
        ));
        assert!(matches!(
            resizeDirectionAt(w, h, 796.0, 596.0),
            Some(ResizeDirection::SouthEast)
        ));
        // 内部 / 8..14px 的单轴带不触发；小窗口无缩放区。
        assert!(resizeDirectionAt(w, h, 400.0, 300.0).is_none());
        assert!(resizeDirectionAt(w, h, 10.0, 300.0).is_none());
        assert!(resizeDirectionAt(20.0, 20.0, 1.0, 1.0).is_none());
    }
}
