//! 窗口事件组件：让应用领域把「指示器 / 滚动 / 快捷键 / 窗口命令」等逻辑
//! 以组件形式注册到 desktop，由 desktop 的事件骨架统一派发。
//!
//! 动机：过去每个应用都要在 `window_handler` 里写一遍
//! `match WindowEvent { CursorMoved | MouseInput | MouseWheel | KeyboardInput ... }`
//! 的巨大骨架，并把 dock / video / nav / 滚动条 / 模态 / 菜单逐个转发。
//! desktop 已经承担了控件自登记交互（`routeInteraction`），这里进一步把
//! 「领域组件对原始事件的响应」抽象为 trait，骨架只写一次。

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::winit::event::{MouseButton, MouseScrollDelta};
use crate::winit::keyboard::Key;

use crate::DesktopApp;
use rustmp_runtime::runtime::WindowId;

/// 指针按钮的统一语义（屏蔽 winit 与 extra 的差异，组件自行回映射）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComponentButton {
    Primary,
    Secondary,
    Other,
}

impl ComponentButton {
    pub fn fromWinit(button: MouseButton) -> Self {
        match button {
            MouseButton::Left => ComponentButton::Primary,
            MouseButton::Right => ComponentButton::Secondary,
            _ => ComponentButton::Other,
        }
    }

    pub fn isPrimary(self) -> bool {
        self == ComponentButton::Primary
    }
}

/// 滚轮动作的语义化描述。
///
/// `x` / `y` 统一为**滚动位置增量**：正值表示视口向右 / 向下滚动
/// （内容相应向左 / 上移动），可直接交给 `ScrollState::dispatchRawDelta`。
/// winit 报告的是「内容应移动的方向」，与该约定相反，故在入口统一取反。
#[derive(Clone, Copy, Debug)]
pub struct WheelDelta {
    /// 横向滚动位置增量（像素或行，按 `lines` 区分）。
    pub x: f32,
    /// 纵向滚动位置增量（正 = 向下滚动，内容与 `ScrollState.value` 同向）。
    pub y: f32,
    pub lines: bool,
}

impl WheelDelta {
    pub fn fromWinit(delta: MouseScrollDelta) -> Self {
        match delta {
            // winit: 正值表示内容向右/下移动（露出左/上方），等价于滚动位置减小。
            // 本工程 ScrollState 正值表示滚动位置增大，因此在平台入口翻转一次。
            // winit 已统一 macOS / Windows / Linux 的纵向符号；自然滚动只改变设备原始值，
            // winit 报告的内容移动方向保持一致，故无需按 target_os 分支。
            MouseScrollDelta::LineDelta(x, y) => WheelDelta { x: -x, y: -y, lines: true },
            MouseScrollDelta::PixelDelta(p) => {
                WheelDelta { x: -p.x as f32, y: -p.y as f32, lines: false }
            }
        }
    }

    /// 归一到像素：行增量按 48px 估算（与旧 story 行为一致）。
    pub fn pixels(&self) -> (f32, f32) {
        if self.lines {
            (self.x * 48.0, self.y * 48.0)
        } else {
            (self.x, self.y)
        }
    }
}

/// 窗口事件组件：desktop 在每次 `WindowEvent` 上按注册顺序调用。
///
/// 所有方法都有默认空实现，组件只重写自己关心的事件。
/// `app` 参数让组件可调用宿主能力（开/关窗口、原生窗口操作等），
/// 领域状态通过捕获的 `MutableState` / 句柄读写（见 story 注册点）。
pub trait WindowEventComponent {
    fn onResize(&mut self, _app: &mut DesktopApp, _window: WindowId, _width: f32, _height: f32) {}
    fn onKeyboard(
        &mut self,
        _app: &mut DesktopApp,
        _window: WindowId,
        _key: &Key<&str>,
        _interactionConsumed: bool,
    ) -> bool {
        false
    }
    fn onCursorMoved(&mut self, _app: &mut DesktopApp, _window: WindowId, _x: f64, _y: f64) {}
    fn onPointerDown(
        &mut self,
        _app: &mut DesktopApp,
        _window: WindowId,
        _button: ComponentButton,
        _x: f32,
        _y: f32,
    ) {
    }
    fn onPointerUp(
        &mut self,
        _app: &mut DesktopApp,
        _window: WindowId,
        _button: ComponentButton,
        _x: f32,
        _y: f32,
    ) {
    }
    fn onMouseWheel(&mut self, _app: &mut DesktopApp, _window: WindowId, _delta: WheelDelta, _x: f32, _y: f32) {}
    fn onFocusLost(&mut self, _app: &mut DesktopApp, _window: WindowId) {}
    fn onCloseRequested(&mut self, _app: &mut DesktopApp, _window: WindowId) {}
}

/// 每个窗口注册的组件列表。
#[derive(Default)]
pub struct WindowComponents {
    components: HashMap<WindowId, Vec<Box<dyn WindowEventComponent>>>,
}

impl WindowComponents {
    pub fn register(&mut self, window: WindowId, component: Box<dyn WindowEventComponent>) {
        self.components.entry(window).or_default().push(component);
    }

    pub fn remove(&mut self, window: WindowId) {
        self.components.remove(&window);
    }

    pub fn has(&self, window: WindowId) -> bool {
        self.components.contains_key(&window)
    }

    /// 把事件派发给该窗口的所有组件（take/put 以支持组件回调内增删窗口）。
    pub fn dispatch<F>(&mut self, window: WindowId, mut f: F)
    where
        F: FnMut(&mut dyn WindowEventComponent),
    {
        let Some(mut list) = self.components.remove(&window) else {
            return;
        };
        for component in &mut list {
            f(component.as_mut());
        }
        self.components.insert(window, list);
    }
}

/// 事件期共享的指针快照（组件读，desktop 写；避免各组件重复缓存）。
#[derive(Default)]
pub struct PointerState {
    cursors: HashMap<WindowId, (f64, f64)>,
}

impl PointerState {
    pub fn set(&mut self, window: WindowId, x: f64, y: f64) {
        self.cursors.insert(window, (x, y));
    }

    pub fn get(&self, window: WindowId) -> (f64, f64) {
        self.cursors.get(&window).copied().unwrap_or((0.0, 0.0))
    }

    pub fn clear(&mut self, window: WindowId) {
        self.cursors.remove(&window);
    }
}

/// 组件注册表与指针快照共用同一 `Rc<RefCell<_>>` 句柄，挂在 runtime 扩展槽上
/// （按 runtime 生命周期，无新增 thread_local）。
#[derive(Default)]
pub struct ComponentRegistry {
    pub components: WindowComponents,
    pub pointers: PointerState,
}

/// 取得组件注册表的共享句柄（惰性创建）。
pub fn componentRegistry() -> Rc<RefCell<ComponentRegistry>> {
    rustmp_runtime::runtime::extension::<ComponentRegistry>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustmp_runtime::prelude::{mutableStateOf, MutableState};

    struct WheelProbe {
        dy: MutableState<f32>,
    }

    impl WindowEventComponent for WheelProbe {
        fn onMouseWheel(&mut self, _app: &mut DesktopApp, _window: WindowId, delta: WheelDelta, _x: f32, _y: f32) {
            let (_, dy) = delta.pixels();
            self.dy.set(dy);
        }
    }

    #[test]
    fn wheel_delta_line_and_pixel_normalize() {
        // winit 正值表示内容移动方向；入口翻转为「滚动位置增量」。
        let line = WheelDelta::fromWinit(MouseScrollDelta::LineDelta(1.0, 2.0));
        assert!(line.lines);
        assert_eq!(line.pixels(), (-48.0, -96.0));
        let pixel = WheelDelta::fromWinit(MouseScrollDelta::PixelDelta(crate::winit::dpi::PhysicalPosition::new(3.0, 4.0)));
        assert!(!pixel.lines);
        assert_eq!(pixel.pixels(), (-3.0, -4.0));

        // Windows/Linux 滚轮下滑是 winit 负 y，应转为正滚动位置增量。
        let wheel_down = WheelDelta::fromWinit(MouseScrollDelta::LineDelta(0.0, -1.0));
        assert_eq!(wheel_down.pixels(), (0.0, 48.0));
    }

    #[test]
    fn component_registry_dispatches_to_all_components() {
        // DesktopApp::new 会重置 state arena，须先建 app 再建 state。
        let mut app = DesktopApp::new();
        let registry = componentRegistry();
        let window = WindowId(9901);
        let a = mutableStateOf(0.0_f32);
        let b = mutableStateOf(0.0_f32);
        {
            let mut r = registry.borrow_mut();
            r.components.remove(window);
            r.components.register(window, Box::new(WheelProbe { dy: a }));
            r.components.register(window, Box::new(WheelProbe { dy: b }));
        }
        {
            let mut r = registry.borrow_mut();
            r.components.dispatch(window, |c| {
                c.onMouseWheel(&mut app, window, WheelDelta { x: 0.0, y: 5.0, lines: false }, 0.0, 0.0);
            });
        }
        assert_eq!(a.get(), 5.0);
        assert_eq!(b.get(), 5.0);
    }
}
