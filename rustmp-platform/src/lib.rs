//! 跨平台宿主层：Android / iOS / OHOS / Web(wasm) / Desktop 的统一事件与生命周期契约。
//!
//! 本 crate **不绑定任何 OS SDK**：平台宿主（Kotlin/Swift/ArkTS/JS/winit）把原生事件翻译成
//! [`PlatformEvent`] 后交给 [`PlatformContext`]，组合层只消费与平台无关的模型。
//! 状态挂在运行时扩展表（不是独立 thread_local），因此与 `ComposeContext` 同生命周期，
//! 也不会破坏「除 Composable 外尽量无全局函数 / 全局变量」的约定。
//!
//! 渲染后端（wgpu/valo/Skia/平台 Canvas）仍由各平台宿主自行接入；本层只负责
//! 输入、生命周期、尺寸/安全区、IME 文本与重绘请求的可移植契约。

#![allow(non_snake_case)]

use rustmp_runtime::runtime::extension;

mod clipboard;
mod frame;
mod host;
mod key;
mod render;
mod text;
mod winit_adapter;

pub use clipboard::SystemClipboard;
pub use frame::minWakeDelay;
pub use host::{
    NoopRenderer, PlatformClipboard, PlatformEventComponent, PlatformHost, PlatformRenderer,
};
pub use key::{interactionKeyFromName, KeyModifiers};
pub use render::{GpuRenderer, GpuSurfaceRenderer};
pub use text::{defaultFontCollection, initTextContext};
pub use winit_adapter::{WinitApp, WinitSceneHost};
pub use valo;
pub use winit;
pub use wgpu;
pub use winit::event_loop::EventLoop;

/// 当前运行的平台（编译期判定，运行期以枚举传递）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Desktop,
    Android,
    Ios,
    Ohos,
    Web,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "android") {
            Platform::Android
        } else if cfg!(target_os = "ios") {
            Platform::Ios
        } else if cfg!(target_env = "ohos") {
            Platform::Ohos
        } else if cfg!(target_arch = "wasm32") {
            Platform::Web
        } else {
            Platform::Desktop
        }
    }

    /// 是否属于移动/嵌入式平台（需要安全区与返回键语义）。
    pub fn isMobile(self) -> bool {
        matches!(self, Platform::Android | Platform::Ios | Platform::Ohos)
    }

    /// 是否运行在浏览器容器（无原生窗口、DPR 可变）。
    pub fn isWeb(self) -> bool {
        self == Platform::Web
    }
}

/// 平台无关应用根：所有平台共用同一个 `content()`，对齐 compose-rs `App` trait。
pub trait AppRoot {
    fn content(&self);
}

/// 应用根工厂：Android 用链接符号，iOS/OHOS 用 setter，desktop/web 直接传实例。
pub type AppRootFactory = fn() -> Box<dyn AppRoot>;

#[derive(Default)]
struct IosAppFactorySlot(Option<AppRootFactory>);

#[derive(Default)]
struct OhosAppFactorySlot(Option<AppRootFactory>);

/// iOS 宿主在启动早期注册应用根工厂。
pub fn setIosAppFactory(factory: Option<AppRootFactory>) {
    extension::<IosAppFactorySlot>().borrow_mut().0 = factory;
}

pub fn iosAppFactory() -> Option<AppRootFactory> {
    extension::<IosAppFactorySlot>().borrow().0
}

/// OHOS 宿主在 Ability 启动早期注册应用根工厂。
pub fn setOhosAppFactory(factory: Option<AppRootFactory>) {
    extension::<OhosAppFactorySlot>().borrow_mut().0 = factory;
}

pub fn ohosAppFactory() -> Option<AppRootFactory> {
    extension::<OhosAppFactorySlot>().borrow().0
}

/// 指针设备类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    Touch,
    Mouse,
    Pen,
}

/// 指针阶段（对齐 W3C Pointer Events / Android MotionEvent）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerPhase {
    Down,
    Move,
    Up,
    Cancel,
}

/// 平台无关指针事件；坐标为主窗口逻辑像素。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerEvent {
    pub pointerId: u64,
    pub kind: PointerKind,
    pub phase: PointerPhase,
    pub x: f32,
    pub y: f32,
    pub pressure: f32,
    /// 位掩码：1=主按键，2=右键，4=中键。
    pub buttons: u32,
}

/// 按键事件；`key` 为规范化值（如 "Escape" / "Back" / "a"）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: String,
    pub code: String,
    pub down: bool,
    pub modifiers: KeyModifiers,
}

impl KeyEvent {
    pub fn new(key: impl Into<String>, code: impl Into<String>, down: bool) -> Self {
        Self { key: key.into(), code: code.into(), down, modifiers: KeyModifiers::default() }
    }

    pub fn withModifiers(mut self, modifiers: KeyModifiers) -> Self {
        self.modifiers = modifiers;
        self
    }
}

/// 应用生命周期（对齐 Android Activity / iOS UIApplication / OHOS Ability / W3C visibility）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Created,
    Resumed,
    Paused,
    Destroyed,
    MemoryWarning,
}

/// 安全区边距（逻辑像素）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SafeArea {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// 跨平台事件联合类型。
#[derive(Clone, Debug, PartialEq)]
pub enum PlatformEvent {
    Pointer(PointerEvent),
    Key(KeyEvent),
    Lifecycle(Lifecycle),
    Resize { width: f32, height: f32 },
    /// 滚轮 / 触控板 / 惯性滚动增量，约定与 desktop `WheelDelta` 一致：
    /// `deltaY > 0` 表示向下滚动（`ScrollState.value` 增大）。
    Wheel { x: f32, y: f32, deltaX: f32, deltaY: f32 },
    /// Android/OHOS 系统返回键；iOS 为 NavBar 返回手势，Web 为 popstate。
    BackPressed,
    CloseRequested,
    /// IME 提交的一段文本（移动端/Web 软键盘）。
    ImeCommit(String),
    /// IME 组合中的预编辑文本。
    ImePreedit(String),
    /// IME 组合取消 / 输入法关闭。
    ImeDisabled,
}

#[derive(Debug)]
struct PlatformState {
    platform: Platform,
    events: Vec<PlatformEvent>,
    redrawRequested: bool,
    lifecycle: Lifecycle,
    safeArea: SafeArea,
    displayScale: f32,
    viewport: (f32, f32),
}

impl Default for PlatformState {
    fn default() -> Self {
        Self {
            platform: Platform::current(),
            events: Vec::new(),
            redrawRequested: false,
            lifecycle: Lifecycle::Created,
            safeArea: SafeArea::default(),
            displayScale: 1.0,
            viewport: (0.0, 0.0),
        }
    }
}

fn platformState() -> std::rc::Rc<std::cell::RefCell<PlatformState>> {
    extension::<PlatformState>()
}

/// 平台上下文句柄：无 Copy 状态、无独立 thread_local，所有状态落在运行时扩展表。
#[derive(Clone, Copy, Debug, Default)]
pub struct PlatformContext;

impl PlatformContext {
    pub fn current() -> Self {
        Self
    }

    pub fn platform(self) -> Platform {
        platformState().borrow().platform
    }

    /// 宿主把原生事件翻译后推入队列。
    pub fn pushEvent(self, event: PlatformEvent) {
        platformState().borrow_mut().events.push(event);
    }

    /// 组合/事件循环取出本帧待处理事件。
    pub fn drainEvents(self) -> Vec<PlatformEvent> {
        std::mem::take(&mut platformState().borrow_mut().events)
    }

    pub fn requestRedraw(self) {
        platformState().borrow_mut().redrawRequested = true;
    }

    pub fn takeRedrawRequest(self) -> bool {
        let handle = platformState();
        let mut state = handle.borrow_mut();
        let requested = state.redrawRequested;
        state.redrawRequested = false;
        requested
    }

    pub fn lifecycle(self) -> Lifecycle {
        platformState().borrow().lifecycle
    }

    pub fn setLifecycle(self, lifecycle: Lifecycle) {
        platformState().borrow_mut().lifecycle = lifecycle;
    }

    pub fn safeArea(self) -> SafeArea {
        platformState().borrow().safeArea
    }

    pub fn setSafeArea(self, safeArea: SafeArea) {
        platformState().borrow_mut().safeArea = safeArea;
    }

    pub fn displayScale(self) -> f32 {
        platformState().borrow().displayScale
    }

    pub fn setDisplayScale(self, scale: f32) {
        platformState().borrow_mut().displayScale = scale.max(0.1);
    }

    pub fn viewport(self) -> (f32, f32) {
        platformState().borrow().viewport
    }

    pub fn setViewport(self, width: f32, height: f32) {
        platformState().borrow_mut().viewport = (width.max(0.0), height.max(0.0));
    }

    /// 原生 resize 回调：同时更新视口状态并入队，宿主帧循环会据此重组布局。
    pub fn resize(self, width: f32, height: f32) {
        self.setViewport(width, height);
        self.pushEvent(PlatformEvent::Resize { width, height });
    }

    /// 统一滚动入口：`deltaY > 0` 表示向下滚动（与 desktop `WheelDelta` 一致）。
    pub fn wheel(self, x: f32, y: f32, deltaX: f32, deltaY: f32) {
        self.pushEvent(PlatformEvent::Wheel { x, y, deltaX, deltaY });
    }

    pub fn imeCommit(self, text: impl Into<String>) {
        self.pushEvent(PlatformEvent::ImeCommit(text.into()));
    }

    pub fn imePreedit(self, text: impl Into<String>) {
        self.pushEvent(PlatformEvent::ImePreedit(text.into()));
    }

    pub fn imeDisabled(self) {
        self.pushEvent(PlatformEvent::ImeDisabled);
    }
}

/// Android 宿主桥：把 MotionEvent / KeyEvent 翻译成 [`PlatformEvent`]。
pub struct AndroidBridge;

impl AndroidBridge {
    /// 对齐 `MotionEvent.ACTION_*`（DOWN=0, UP=1, MOVE=2, CANCEL=3）。
    pub fn motion(action: i32, x: f32, y: f32, pointerId: u64, pressure: f32) {
        let phase = match action {
            0 => PointerPhase::Down,
            1 => PointerPhase::Up,
            2 => PointerPhase::Move,
            3 => PointerPhase::Cancel,
            _ => return,
        };
        PlatformContext::current().pushEvent(PlatformEvent::Pointer(PointerEvent {
            pointerId,
            kind: PointerKind::Touch,
            phase,
            x,
            y,
            pressure: pressure.max(0.0),
            buttons: 1,
        }));
    }

    /// 对齐 `KeyEvent.KEYCODE_BACK = 4`。
    pub fn keyCode(keyCode: i32, down: bool) {
        let key = match keyCode {
            4 => "Back",
            66 => "Enter",
            67 => "Backspace",
            _ => return,
        };
        PlatformContext::current().pushEvent(PlatformEvent::Key(KeyEvent {
            key: key.to_string(),
            code: format!("Android/{keyCode}"),
            down,
            modifiers: KeyModifiers::default(),
        }));
    }

    pub fn backPressed() {
        PlatformContext::current().pushEvent(PlatformEvent::BackPressed);
    }

    /// 手势滚动：`deltaY > 0` 表示手指向上滑（内容向下，滚动位置增大）。
    pub fn scroll(deltaX: f32, deltaY: f32, x: f32, y: f32) {
        PlatformContext::current().wheel(x, y, deltaX, deltaY);
    }

    pub fn imeCommit(text: impl Into<String>) {
        PlatformContext::current().imeCommit(text);
    }

    pub fn imePreedit(text: impl Into<String>) {
        PlatformContext::current().imePreedit(text);
    }
}

/// iOS 宿主桥：把 UITouch / UIKeyCommand 翻译成 [`PlatformEvent`]。
pub struct IosBridge;

impl IosBridge {
    pub fn touch(phase: &str, x: f32, y: f32, pointerId: u64) {
        let phase = match phase {
            "began" => PointerPhase::Down,
            "moved" => PointerPhase::Move,
            "ended" => PointerPhase::Up,
            "cancelled" => PointerPhase::Cancel,
            _ => return,
        };
        PlatformContext::current().pushEvent(PlatformEvent::Pointer(PointerEvent {
            pointerId,
            kind: PointerKind::Touch,
            phase,
            x,
            y,
            pressure: 1.0,
            buttons: 1,
        }));
    }

    pub fn keyboard(key: impl Into<String>, down: bool) {
        PlatformContext::current().pushEvent(PlatformEvent::Key(KeyEvent {
            key: key.into(),
            code: String::new(),
            down,
            modifiers: KeyModifiers::default(),
        }));
    }

    /// UIScrollView 滚动增量，约定同 [`PlatformContext::wheel`]。
    pub fn scroll(deltaX: f32, deltaY: f32, x: f32, y: f32) {
        PlatformContext::current().wheel(x, y, deltaX, deltaY);
    }

    pub fn imeCommit(text: impl Into<String>) {
        PlatformContext::current().imeCommit(text);
    }

    pub fn imePreedit(text: impl Into<String>) {
        PlatformContext::current().imePreedit(text);
    }
}

/// 鸿蒙 OHOS 宿主桥：把 ArkTS 触摸 / 返回事件翻译成 [`PlatformEvent`]。
pub struct OhosBridge;

impl OhosBridge {
    pub fn touch(phase: &str, x: f32, y: f32, pointerId: u64) {
        let phase = match phase {
            "down" => PointerPhase::Down,
            "move" => PointerPhase::Move,
            "up" => PointerPhase::Up,
            "cancel" => PointerPhase::Cancel,
            _ => return,
        };
        PlatformContext::current().pushEvent(PlatformEvent::Pointer(PointerEvent {
            pointerId,
            kind: PointerKind::Touch,
            phase,
            x,
            y,
            pressure: 1.0,
            buttons: 1,
        }));
    }

    pub fn backPressed() {
        PlatformContext::current().pushEvent(PlatformEvent::BackPressed);
    }

    /// ArkTS PanGesture 滚动增量，约定同 [`PlatformContext::wheel`]。
    pub fn scroll(deltaX: f32, deltaY: f32, x: f32, y: f32) {
        PlatformContext::current().wheel(x, y, deltaX, deltaY);
    }

    pub fn imeCommit(text: impl Into<String>) {
        PlatformContext::current().imeCommit(text);
    }
}

/// Web(wasm) 宿主桥：把 W3C Pointer/Keyboard 事件翻译成 [`PlatformEvent`]。
/// JS 侧只需调用这些入口，不要求 Rust 依赖 web-sys。
pub struct WebBridge;

impl WebBridge {
    /// `type`: "pointerdown" / "pointermove" / "pointerup" / "pointercancel"。
    pub fn pointer(eventType: &str, x: f32, y: f32, pointerId: u64, pointerType: &str) {
        let phase = match eventType {
            "pointerdown" => PointerPhase::Down,
            "pointermove" => PointerPhase::Move,
            "pointerup" => PointerPhase::Up,
            "pointercancel" => PointerPhase::Cancel,
            _ => return,
        };
        let kind = match pointerType {
            "touch" => PointerKind::Touch,
            "pen" => PointerKind::Pen,
            _ => PointerKind::Mouse,
        };
        PlatformContext::current().pushEvent(PlatformEvent::Pointer(PointerEvent {
            pointerId,
            kind,
            phase,
            x,
            y,
            pressure: 1.0,
            buttons: if phase == PointerPhase::Down || phase == PointerPhase::Move { 1 } else { 0 },
        }));
    }

    /// `type`: "keydown" / "keyup"。
    pub fn keyboard(eventType: &str, key: impl Into<String>, code: impl Into<String>) {
        let down = eventType == "keydown";
        if !down && eventType != "keyup" {
            return;
        }
        PlatformContext::current().pushEvent(PlatformEvent::Key(KeyEvent {
            key: key.into(),
            code: code.into(),
            down,
            modifiers: KeyModifiers::default(),
        }));
    }

    pub fn visibility(hidden: bool) {
        PlatformContext::current().setLifecycle(if hidden {
            Lifecycle::Paused
        } else {
            Lifecycle::Resumed
        });
    }

    pub fn keyboardWithModifiers(
        eventType: &str,
        key: impl Into<String>,
        code: impl Into<String>,
        modifiers: KeyModifiers,
    ) {
        let down = eventType == "keydown";
        if !down && eventType != "keyup" {
            return;
        }
        PlatformContext::current().pushEvent(
            PlatformEvent::Key(
                KeyEvent::new(key, code, down).withModifiers(modifiers),
            ),
        );
    }

    /// W3C `wheel` 事件：`deltaY > 0` 即浏览器默认向下滚动，直接透传。
    pub fn wheel(deltaX: f32, deltaY: f32, x: f32, y: f32) {
        PlatformContext::current().wheel(x, y, deltaX, deltaY);
    }

    pub fn imeCommit(text: impl Into<String>) {
        PlatformContext::current().imeCommit(text);
    }

    pub fn imePreedit(text: impl Into<String>) {
        PlatformContext::current().imePreedit(text);
    }

    pub fn imeDisabled() {
        PlatformContext::current().imeDisabled();
    }

    pub fn popState() {
        PlatformContext::current().pushEvent(PlatformEvent::BackPressed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_detection_and_capabilities() {
        let platform = Platform::current();
        assert!(matches!(
            platform,
            Platform::Desktop | Platform::Android | Platform::Ios | Platform::Ohos | Platform::Web
        ));
        assert!(Platform::Android.isMobile());
        assert!(Platform::Ohos.isMobile());
        assert!(!Platform::Desktop.isMobile());
        assert!(Platform::Web.isWeb());
    }

    #[test]
    fn android_bridge_translates_motion_and_back() {
        let context = PlatformContext::current();
        let _ = context.drainEvents();
        AndroidBridge::motion(0, 10.0, 20.0, 7, 0.5);
        AndroidBridge::motion(2, 12.0, 22.0, 7, 0.5);
        AndroidBridge::backPressed();
        let events = context.drainEvents();
        assert_eq!(events.len(), 3);
        match &events[0] {
            PlatformEvent::Pointer(pointer) => {
                assert_eq!(pointer.phase, PointerPhase::Down);
                assert_eq!(pointer.kind, PointerKind::Touch);
                assert!((pointer.x - 10.0).abs() < 0.001);
            }
            _ => panic!("down 应翻译为指针事件"),
        }
        assert_eq!(events[2], PlatformEvent::BackPressed);
    }

    #[test]
    fn web_bridge_translates_pointer_keyboard_and_visibility() {
        let context = PlatformContext::current();
        let _ = context.drainEvents();
        WebBridge::pointer("pointerdown", 3.0, 4.0, 1, "mouse");
        WebBridge::keyboard("keydown", "Escape", "Escape");
        WebBridge::visibility(true);
        WebBridge::popState();
        let events = context.drainEvents();
        assert_eq!(events.len(), 3);
        assert_eq!(context.lifecycle(), Lifecycle::Paused);
        assert!(matches!(events[1], PlatformEvent::Key(_)));
        assert_eq!(events[2], PlatformEvent::BackPressed);
        context.setLifecycle(Lifecycle::Created);
    }

    #[test]
    fn context_owns_redraw_safe_area_and_viewport() {
        let context = PlatformContext::current();
        let _ = context.takeRedrawRequest();
        context.requestRedraw();
        assert!(context.takeRedrawRequest());
        assert!(!context.takeRedrawRequest());
        context.setSafeArea(SafeArea { top: 24.0, ..SafeArea::default() });
        assert!((context.safeArea().top - 24.0).abs() < 0.001);
        context.setViewport(390.0, 844.0);
        assert_eq!(context.viewport(), (390.0, 844.0));
        context.setDisplayScale(2.0);
        assert!((context.displayScale() - 2.0).abs() < 0.001);
    }
}
