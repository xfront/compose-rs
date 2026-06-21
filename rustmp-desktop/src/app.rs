//! 宿主应用对象：持有组合上下文、重组器、窗口表与平台输入状态。
//! 各 impl 块按职责分布在 `application` / `frame` / `interaction` / `window` 模块。

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::winit::keyboard::ModifiersState;
use crate::winit::window::{ResizeDirection, WindowId as WinitWindowId};

use rustmp_runtime::composition::Recomposer;
use rustmp_runtime::runtime::{ComposeContext, MutableState, WindowId};

use rustmp_platform::{GpuRenderer, PlatformClipboard, SystemClipboard};

use crate::tray::TrayHandle;
use crate::window::{NativeWindow, PendingWindow};
use crate::window_components::{componentRegistry, ComponentRegistry};

/// desktop 模板应用：拥有 ComposeContext、待创建窗口、已创建的系统窗口与 GPU 渲染器。
pub struct DesktopApp {
    pub context: ComposeContext,
    /// 组合内容与重组调度（对应 Kotlin 的 Composition + Recomposer）。
    pub(crate) recomposer: Recomposer,
    pub(crate) pending: Vec<PendingWindow>,
    pub(crate) windows: HashMap<WindowId, NativeWindow>,
    pub(crate) winit_to_window: HashMap<WinitWindowId, WindowId>,
    pub(crate) closed: HashSet<WindowId>,
    pub(crate) renderer: Option<GpuRenderer>,
    /// 本轮 CloseRequested 是否被事件处理器取消（对齐 onCloseRequest 可取消语义）。
    pub(crate) closeCancelled: bool,
    /// 领域事件组件注册表 + 指针快照（按窗口隔离，挂在 runtime 扩展槽）。
    pub(crate) components: Rc<RefCell<ComponentRegistry>>,
    /// 本轮事件是否已被控件交互消费（键盘/点击路由在 dispatch_event 之前执行）。
    pub(crate) interactionConsumed: bool,
    /// 最近一次修饰键状态（ModifiersChanged 更新），供组合键映射使用。
    pub(crate) modifiers: ModifiersState,
    /// 系统剪贴板（无显示环境下可能为 None）。
    pub(crate) clipboard: Option<Box<dyn PlatformClipboard>>,
    /// 系统托盘句柄（drop 时移除图标）。
    pub(crate) tray: Option<TrayHandle>,
    /// 托盘左键打开的目标窗口。
    pub(crate) trayMainWindow: Option<WindowId>,
    /// 托盘隐藏状态：隐藏期间新建的窗口也保持隐藏，直到恢复。
    pub(crate) trayHidden: bool,
    /// 恢复后额外请求若干帧，确保窗口映射完成后真正提交一次画面。
    pub(crate) trayRestoreFrames: u8,
    /// X11 托盘隐藏前的位置（离屏隐藏用，避免 unmap 破坏 GPU surface）。
    pub(crate) trayWindowPositions: HashMap<WindowId, (i32, i32)>,
    /// 无边框窗口当前悬停的边缘缩放区（CursorMoved 更新，按下时发起原生 drag_resize）。
    pub(crate) resizeZones: HashMap<WindowId, ResizeDirection>,
}

impl DesktopApp {
    /// 当前修饰键 `(ctrl, shift)`：点击回调据此实现 Ctrl/Shift 多选。
    pub fn modifier_keys(&self) -> (bool, bool) {
        (self.modifiers.control_key(), self.modifiers.shift_key())
    }

    /// 读取状态（转发到 `ComposeContext::getState`）。
    /// 提供 `app.getState(...)` 简写，避免每处都写 `app.context.getState(...)`。
    pub fn getState<T: Clone + 'static>(&self, state: MutableState<T>) -> T {
        self.context.getState(state)
    }

    /// 写入状态（转发到 `ComposeContext::setState`）。
    pub fn setState<T: Clone + 'static>(&self, state: MutableState<T>, value: T) {
        self.context.setState(state, value);
    }

    pub fn new() -> Self {
        let context = ComposeContext::new();
        Self {
            context,
            recomposer: Recomposer::new(context),
            pending: Vec::new(),
            windows: HashMap::new(),
            winit_to_window: HashMap::new(),
            closed: HashSet::new(),
            renderer: None,
            closeCancelled: false,
            components: componentRegistry(),
            interactionConsumed: false,
            modifiers: ModifiersState::empty(),
            clipboard: SystemClipboard::new().map(|c| Box::new(c) as Box<dyn PlatformClipboard>),
            tray: None,
            trayMainWindow: None,
            trayHidden: false,
            trayRestoreFrames: 0,
            trayWindowPositions: HashMap::new(),
            resizeZones: HashMap::new(),
        }
    }
}
