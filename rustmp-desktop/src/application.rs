//! Desktop 多窗口特化：只实现共享 `WinitSceneHost` 需要的窗口管理回调。
//! 通用事件循环 / 帧时钟在 `rustmp-platform::winit_adapter`。

#[cfg(target_os = "linux")]
use std::process::Command;
use std::sync::Arc;

use crate::winit::dpi::PhysicalSize;
use crate::winit::event::WindowEvent;
use crate::winit::event_loop::ActiveEventLoop;
#[cfg(target_os = "linux")]
use crate::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use crate::winit::window::Window as WinitWindow;
use crate::winit::window::WindowId as WinitWindowId;
use crate::winit::window::WindowLevel;

#[cfg(target_os = "linux")]
use x11rb::connection::Connection;
#[cfg(target_os = "linux")]
use x11rb::protocol::xproto::{
    AtomEnum, ButtonIndex, ClientMessageEvent, ConfigureWindowAux,
    ConnectionExt as XprotoConnectionExt, EventMask, InputFocus, PropMode, StackMode,
    BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT,
};
#[cfg(target_os = "linux")]
use x11rb::protocol::xtest;
#[cfg(target_os = "linux")]
use x11rb::CURRENT_TIME;

use rustmp_animation::driver::animationFrame;
use rustmp_platform::{initTextContext, valo::Refused, GpuRenderer, WinitApp, WinitSceneHost};
use rustmp_runtime::runtime::WindowId;

use crate::tray::{TrayAction, TrayHandle, TRAY_HIDE, TRAY_QUIT, TRAY_SHOW};
use crate::window::NativeWindow;
use crate::window_actions::{drainAppActions, postAppAction};
use crate::{DesktopApp, EventLoop};

impl DesktopApp {
    /// 运行桌面事件循环；循环本体来自 rustmp-platform。
    pub fn run(self, event_loop: EventLoop<()>) {
        // 注入跨线程唤醒钩子：异步执行器（tokio 定时器 / 阻塞池回投）就绪时
        // 经 EventLoopProxy 唤醒休眠中的事件循环，由 onUserEvent 泵一帧执行任务。
        let proxy = event_loop.create_proxy();
        rustmp_runtime::prelude::setMainWakeHook(move || {
            let _ = proxy.send_event(());
        });
        WinitApp::new(self).run(event_loop);
    }

    pub fn invalidateAll(&mut self, window: WindowId) {
        self.recomposer.invalidateAll(window);
    }

    pub fn invalidateAllWindows(&mut self) {
        self.recomposer.invalidateAllWindows();
    }

    pub fn performFrame(&mut self, now: i64) -> bool {
        self.recomposer.performFrame(|| animationFrame(now))
    }

    pub fn hasPendingWork(&self) -> bool {
        self.recomposer.hasPendingWork() || self.windows.values().any(|state| !state.rendered)
    }

    /// 安装系统托盘；左键点击与内置菜单项都作用于 `mainWindow`。
    pub fn setTray(&mut self, tray: TrayHandle, mainWindow: WindowId) {
        self.tray = Some(tray);
        self.trayMainWindow = Some(mainWindow);
        self.trayHidden = false;
    }

    fn trayWindow(&self) -> Option<WindowId> {
        self.trayMainWindow
            .or_else(|| {
                self.windows
                    .iter()
                    .find(|(_, state)| !state.config.isDialog)
                    .map(|(id, _)| *id)
            })
            .or_else(|| self.pending.first().map(|pending| pending.id))
    }

    /// 向 WM 发送 EWMH `_NET_ACTIVE_WINDOW`，解决托盘后台线程调用 `focus_window()` 被忽略的问题。
    #[cfg(target_os = "linux")]
    fn forceX11Focus(window: &WinitWindow) {
        let Ok(handle) = window.window_handle() else { return };
        let RawWindowHandle::Xlib(xlib) = handle.as_raw() else { return };
        let Ok((conn, screenNum)) = x11rb::connect(None) else { return };
        let Some(screen) = conn.setup().roots.get(screenNum).cloned() else { return };
        let Ok(atomCookie) = conn.intern_atom(false, b"_NET_ACTIVE_WINDOW") else { return };
        let Ok(atom) = atomCookie.reply() else { return };
        let message = ClientMessageEvent::new(
            32,
            xlib.window as u32,
            atom.atom,
            [2, 0, 0, 0, 0],
        );
        let _ = conn.send_event(
            false,
            screen.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            message,
        );
        let _ = conn.configure_window(
            xlib.window as u32,
            &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
        );
        let _ = conn.set_input_focus(InputFocus::POINTER_ROOT, xlib.window as u32, CURRENT_TIME);
        let _ = conn.flush();
    }

    /// 通过 wmctrl/xdotool 发送 WM 认可的激活请求；返回是否成功。
    #[cfg(target_os = "linux")]
    fn activateWithWm(window: &WinitWindow) -> bool {
        let Ok(handle) = window.window_handle() else { return false };
        let RawWindowHandle::Xlib(xlib) = handle.as_raw() else { return false };
        let id = format!("0x{:08x}", xlib.window);
        if Command::new("wmctrl")
            .args(["-ia", &id])
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
        {
            return true;
        }
        Command::new("xdotool")
            .args(["windowactivate", "--sync", &id])
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }

    /// 在标题栏补一次真实 XTEST 点击；某些 WM 只认用户输入带来的激活令牌。
    #[cfg(target_os = "linux")]
    fn forceX11Click(window: &WinitWindow) {
        let Ok(handle) = window.window_handle() else { return };
        let RawWindowHandle::Xlib(xlib) = handle.as_raw() else { return };
        let Ok((conn, screenNum)) = x11rb::connect(None) else { return };
        let Some(screen) = conn.setup().roots.get(screenNum).cloned() else { return };
        let Ok(reply) = conn.translate_coordinates(xlib.window as u32, screen.root, 0, 0) else { return };
        let Ok(pos) = reply.reply() else { return };
        if pos.dst_y <= 24 {
            return;
        }
        let x = pos.dst_x.saturating_add(20);
        let y = pos.dst_y - 12;
        let button = u8::from(ButtonIndex::M1);
        let _ = xtest::fake_input(
            &conn,
            BUTTON_PRESS_EVENT,
            button,
            CURRENT_TIME,
            screen.root,
            x,
            y,
            0,
        );
        let _ = xtest::fake_input(
            &conn,
            BUTTON_RELEASE_EVENT,
            button,
            CURRENT_TIME,
            screen.root,
            x,
            y,
            0,
        );
        let _ = conn.flush();
    }

    #[cfg(target_os = "linux")]
    fn x11WindowInfo(window: &WinitWindow) -> Option<(u32, u32, i16, i16)> {
        let handle = window.window_handle().ok()?;
        let RawWindowHandle::Xlib(xlib) = handle.as_raw() else { return None };
        let (conn, screenNum) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screenNum)?.root;
        let pos = conn
            .translate_coordinates(xlib.window as u32, root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        Some((xlib.window as u32, root, pos.dst_x, pos.dst_y))
    }

    #[cfg(target_os = "linux")]
    fn x11SetWindowPosition(window: u32, x: i32, y: i32) {
        let Ok((conn, _)) = x11rb::connect(None) else { return };
        let mut aux = ConfigureWindowAux::new();
        aux.x = Some(x);
        aux.y = Some(y);
        let _ = conn.configure_window(window, &aux);
        let _ = conn.flush();
    }

    #[cfg(target_os = "linux")]
    fn x11MapWindow(window: u32, visible: bool) {
        let Ok((conn, _)) = x11rb::connect(None) else { return };
        if visible {
            let _ = conn.map_window(window);
        } else {
            let _ = conn.unmap_window(window);
        }
        let _ = conn.flush();
    }

    #[cfg(target_os = "linux")]
    fn x11SetSkipTaskbar(window: u32, root: u32, skip: bool) {
        let Ok((conn, _)) = x11rb::connect(None) else { return };
        let Ok(stateAtom) = conn.intern_atom(false, b"_NET_WM_STATE") else { return };
        let Ok(stateAtom) = stateAtom.reply() else { return };
        let Ok(skipAtom) = conn.intern_atom(false, b"_NET_WM_STATE_SKIP_TASKBAR") else { return };
        let Ok(skipAtom) = skipAtom.reply() else { return };
        let message = ClientMessageEvent::new(
            32,
            window,
            stateAtom.atom,
            [if skip { 1 } else { 0 }, skipAtom.atom, 0, 0, 0],
        );
        let _ = conn.send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            message,
        );
        let _ = conn.flush();
    }

    /// 让 X11 窗口成为父窗口的模态对话框，并向 WM 声明 `_NET_WM_STATE_MODAL`。
    #[cfg(target_os = "linux")]
    fn x11SetModalDialog(window: u32, root: u32, parent: Option<u32>) {
        let Ok((conn, _)) = x11rb::connect(None) else { return };
        if let Some(parent) = parent {

            let _ = conn.change_property(
                PropMode::REPLACE,
                window,
                AtomEnum::WINDOW,
                AtomEnum::WINDOW,
                32,
                1,
                &parent.to_ne_bytes(),
            );
        }
        let Ok(stateAtom) = conn.intern_atom(false, b"_NET_WM_STATE") else { return };
        let Ok(stateAtom) = stateAtom.reply() else { return };
        let Ok(modalAtom) = conn.intern_atom(false, b"_NET_WM_STATE_MODAL") else { return };
        let Ok(modalAtom) = modalAtom.reply() else { return };
        let message = ClientMessageEvent::new(
            32,
            window,
            stateAtom.atom,
            [1, modalAtom.atom, 0, 0, 0],
        );
        let _ = conn.send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            message,
        );
        let _ = conn.flush();
    }

    /// 托盘左键 / 「显示主窗口」：恢复所有窗口，并把主窗口置前。
    pub fn restoreAllWindows(&mut self) -> bool {
        let ids: Vec<_> = self.windows.keys().copied().collect();
        if std::env::var_os("RUSTMP_TRAY_DEBUG").is_some() {
            eprintln!("[tray] show all: native={:?} pending={}", ids, self.pending.len());
        }
        if ids.is_empty() && self.pending.is_empty() {
            return false;
        }
        self.trayHidden = false;
        self.trayRestoreFrames = 6;
        let saved: Vec<_> = ids
            .iter()
            .filter_map(|id| self.trayWindowPositions.remove(id).map(|pos| (*id, pos)))
            .collect();
        #[cfg(target_os = "linux")]
        for (id, (x, y)) in saved {
            if let Some(info) = self
                .windows
                .get(&id)
                .and_then(|state| Self::x11WindowInfo(&state.winit))
            {
                Self::x11SetWindowPosition(info.0, x, y);
                Self::x11SetSkipTaskbar(info.0, info.1, false);
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = saved;

        for id in &ids {
            if let Some(state) = self.windows.get_mut(id) {
                #[cfg(target_os = "linux")]
                if let Some(info) = Self::x11WindowInfo(&state.winit) {
                    Self::x11MapWindow(info.0, true);
                }
                state.winit.set_minimized(false);
                state.winit.set_visible(true);
                // 仅主窗口临时置顶；模态/子窗口保持普通层级，不允许压住其它应用。
                if Some(*id) == self.trayMainWindow {
                    state.winit.set_window_level(WindowLevel::AlwaysOnTop);
                }
                // 强制下一次 RedrawRequested 真正提交一帧，不能沿用隐藏前的 rendered=true。
                state.rendered = false;
                state.winit.request_redraw();
            }
        }
        // 强制整窗重组，避免透出后面的应用。
        for id in &ids {
            self.recomposer.invalidateAll(*id);
        }

        let focusId = self.trayWindow().or_else(|| ids.first().copied());
        if let Some(focusId) = focusId {
            // X11 的 map 是异步的：立即 focus_window() 会被 WM 忽略。下一轮事件再置前并聚焦。
            postAppAction(move |app, _| {
                for id in &ids {
                    if let Some(state) = app.windows.get(id) {
                        state.winit.request_redraw();
                    }
                }
                let Some(state) = app.windows.get(&focusId) else { return };
                #[cfg(target_os = "linux")]
                {
                    Self::forceX11Focus(&state.winit);
                    if !Self::activateWithWm(&state.winit) {
                        postAppAction(move |app, _| {
                            if let Some(state) = app.windows.get(&focusId) {
                                Self::forceX11Click(&state.winit);
                                state.winit.request_redraw();
                            }
                        });
                    }
                }
                #[cfg(not(target_os = "linux"))]
                {
                    state.winit.set_window_level(WindowLevel::AlwaysOnTop);
                    state.winit.focus_window();
                    state.winit.set_window_level(WindowLevel::Normal);
                }
                state.winit.request_redraw();
            });
        }
        true
    }

    /// 托盘「隐藏主窗口」：取消映射所有窗口（标准托盘隐藏），不销毁 Compose 状态。
    pub fn hideAllWindows(&mut self) -> bool {
        let ids: Vec<_> = self.windows.keys().copied().collect();
        if std::env::var_os("RUSTMP_TRAY_DEBUG").is_some() {
            eprintln!("[tray] hide all: native={:?} pending={}", ids, self.pending.len());
        }
        if ids.is_empty() && self.pending.is_empty() {
            return false;
        }
        self.trayHidden = true;

        for id in ids {
            if let Some(state) = self.windows.get(&id) {
                state.winit.set_visible(false);
            }
        }
        true
    }

    /// 窗口映射完成后重建 GPU surface；X11 unmap 后旧 surface 可能不再有效。
    fn recreateTraySurfaces(&mut self) {
        for state in self.windows.values_mut() {
            let size = state.winit.inner_size();
            if let Some(surface) = state.surface.as_mut() {
                surface.resize([size.width, size.height]);
            }
            state.rendered = false;
        }
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.invalidateFrameCache();
        }
    }

    /// 恢复后的数帧内持续请求重绘，避免 map 完成前那次 request_redraw 被丢弃。
    pub(crate) fn pumpTrayRestoreFrames(&mut self) {
        if self.trayRestoreFrames == 0 {
            return;
        }
        if self.trayRestoreFrames == 6 {
            self.recreateTraySurfaces();
        }
        self.trayRestoreFrames -= 1;
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.invalidateFrameCache();
        }
        for state in self.windows.values() {
            state.winit.request_redraw();
        }
        if self.trayRestoreFrames == 0 {
            // 恢复帧结束后全部回到普通层级；模态/子窗口不允许一直压住其它应用。
            for state in self.windows.values() {
                state.winit.set_window_level(WindowLevel::Normal);
            }
        }
    }

    /// 托盘「退出」：关闭所有窗口；事件循环在窗口数归零后退出。
    pub fn quitFromTray(&mut self) {
        let ids: Vec<_> = self
            .windows
            .keys()
            .copied()
            .chain(self.pending.iter().map(|pending| pending.id))
            .collect();
        for id in ids {
            self.closeWindow(id);
        }
    }

    fn onTrayEvent(&mut self) {
        let Some(tray) = self.tray.clone() else { return };
        let actions = tray.drainActions();
        if actions.is_empty() {
            return;
        }
        for action in actions {
            match action {
                TrayAction::LeftClick => {
                    self.restoreAllWindows();
                }
                TrayAction::Menu(id) => match id.as_str() {
                    TRAY_SHOW => {
                        self.restoreAllWindows();
                    }
                    TRAY_HIDE => {
                        self.hideAllWindows();
                    }
                    TRAY_QUIT => {
                        self.quitFromTray();
                    }
                    _ => {}
                },
            }
        }
        if let Some(window) = self.trayWindow() {
            drainAppActions(self, window);
        }
    }

    fn close_by_winit_id(&mut self, winit_id: WinitWindowId) {
        if let Some(id) = self.winit_to_window.get(&winit_id).copied() {
            self.closeWindow(id);
        }
    }

    fn render_window(&mut self, id: WindowId) {
        let debug = std::env::var_os("RUSTMP_TRAY_DEBUG").is_some();
        let Some(state) = self.windows.get_mut(&id) else { return };
        let Some(surface) = state.surface.as_mut() else { return };
        let fonts = &mut state.fonts;
        let Some(renderer) = self.renderer.as_mut() else { return };
        let commands = self.context.takeDrawCommands(id);
        if debug {
            eprintln!("[render] id={id:?} cmds={} surface={:?}", commands.len(), surface.size());
        }
        let outcome = renderer.render(surface, fonts, &commands);
        if debug {
            eprintln!("[render] id={id:?} outcome={outcome:?}");
        }
        self.context.putDrawCommands(id, commands);
        if frameRendered(outcome) {
            if let Some(state) = self.windows.get_mut(&id) {
                state.rendered = true;
            }
        }
    }
}

/// 帧提交结果 → 是否视为已渲染。
///
/// `Timeout` / `Occluded` 是显示层暂时拿不出 drawable（下一轮刷新会释放），
/// 保留 `rendered = false`，`hasPendingWork` 会驱动下一次重绘重试；
/// `Lost` 需重建 surface，不能反复自动重试以免无限请求重绘。
fn frameRendered(outcome: Result<(), Refused>) -> bool {
    !matches!(outcome, Err(Refused::Timeout) | Err(Refused::Occluded))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recoverable_frame_refusal_keeps_retry_pending() {
        assert!(frameRendered(Ok(())));
        assert!(!frameRendered(Err(Refused::Timeout)));
        assert!(!frameRendered(Err(Refused::Occluded)));
        assert!(frameRendered(Err(Refused::Lost)));
    }

    #[test]
    fn tray_quit_menu_closes_all_windows() {
        let mut app = DesktopApp::new();
        let id = app.openWindow(crate::WindowConfig::new("tray-test"), || {});
        app.setTray(
            TrayHandle::forTest(vec![TrayAction::Menu(TRAY_QUIT.into())]),
            id,
        );
        assert_eq!(app.windowCount(), 1);
        app.onUserEvent();
        assert_eq!(app.windowCount(), 0);
    }

    #[test]
    fn tray_hide_and_show_track_all_windows() {
        let mut app = DesktopApp::new();
        let main = app.openWindow(crate::WindowConfig::new("tray-main"), || {});
        app.openWindow(crate::WindowConfig::new("tray-second"), || {});
        app.setTray(TrayHandle::forTest(Vec::new()), main);
        assert_eq!(app.windowCount(), 2);
        assert!(app.hideAllWindows());
        assert!(app.trayHidden);
        assert!(app.restoreAllWindows());
        assert!(!app.trayHidden);
    }
}

impl WinitSceneHost for DesktopApp {
    fn initialize(&mut self) {
        initTextContext();
        self.renderer = Some(GpuRenderer::new());
    }

    fn create_pending_windows(&mut self, event_loop: &ActiveEventLoop) {
        let pending = std::mem::take(&mut self.pending);
        for pending in pending {
            let isModal = pending.config.isModal;
            let mut attrs = WinitWindow::default_attributes()
                .with_title(pending.config.title.clone())
                .with_inner_size(crate::winit::dpi::LogicalSize::new(
                    pending.config.width,
                    pending.config.height,
                ))
                .with_decorations(!pending.config.undecorated);
            if let Some(position) = self.centered_over_parent(&pending.config) {
                attrs = attrs.with_position(position);
            }
            let window = event_loop
                .create_window(attrs)
                .expect("failed to create native window");
            let window = Arc::new(window);
            window.set_ime_allowed(true);
            if self.trayHidden {
                window.set_visible(false);
            }
            let winit_id = window.id();
            // 帧间隔对齐显示器刷新率：60Hz 屏上请求 90fps 只会丢帧且照常烧 CPU。
            // 上限 90fps（`setFrameInterval` 内部钳制），无 RandR 信息时保持 90fps 默认。
            if let Some(millihertz) = window.current_monitor().and_then(|m| m.refresh_rate_millihertz()).filter(|r| *r > 0) {
                if std::env::var_os("RUSTMP_TRAY_DEBUG").is_some() {
                    eprintln!("[frame] monitor refresh = {} mHz", millihertz);
                }
                rustmp_animation::driver::setFrameInterval(1000.0 / millihertz as f32);
            }
            let surface = self.renderer.as_ref().map(|renderer| renderer.surfaceForWinit(window.clone()));
            self.winit_to_window.insert(winit_id, pending.id);
            self.windows.insert(
                pending.id,
                NativeWindow {
                    winit: window,
                    surface,
                    fonts: rustmp_platform::defaultFontCollection(),
                    config: pending.config,
                    handler: Some(pending.handler),
                    rendered: false,
                },
            );
            self.recomposer.recompose(pending.id);
            if isModal {
                self.syncModalTaskbarState();
            }
        }
    }

    fn window_id(&self, winit_id: WinitWindowId) -> Option<WindowId> {
        self.winit_to_window.get(&winit_id).copied()
    }

    fn is_input_blocked(&self, id: WindowId) -> bool {
        self.hasModalChild(id)
    }

    fn dispatch_event(&mut self, id: WindowId, event: &WindowEvent) {
        self.closeCancelled = false;
        self.interactionConsumed = self.routeInteraction(id, event);
        self.dispatchComponents(id, event);
        self.dispatch_event(id, event);
        drainAppActions(self, id);
    }

    fn request_redraw(&self, id: WindowId) {
        if let Some(state) = self.windows.get(&id) {
            state.winit.request_redraw();
        }
    }

    fn request_redraw_all(&self) {
        for state in self.windows.values() {
            state.winit.request_redraw();
        }
    }

    fn close_requested(
        &mut self,
        id: WindowId,
        winit_id: WinitWindowId,
        _event_loop: &ActiveEventLoop,
    ) -> bool {
        if self.closeCancelled {
            return false;
        }
        self.close_by_winit_id(winit_id);
        let _ = id;
        self.windowCount() == 0
    }

    fn resized(&mut self, id: WindowId, size: PhysicalSize<u32>) {
        if let Some(state) = self.windows.get_mut(&id) {
            if let Some(surface) = state.surface.as_mut() {
                surface.resize([size.width, size.height]);
            }
            if let Some(windowState) = state.config.windowState.as_mut() {
                windowState.size = (size.width as f32, size.height as f32);
            }
            state.rendered = false;
        }
    }

    fn redraw_requested(&mut self, id: WindowId, now_ns: i64) {
        let frameChanged = self.performFrame(now_ns);
        let rendered = self.windows.get(&id).map(|s| s.rendered).unwrap_or(true);
        // 托盘恢复期间不信任缓存命中；每个 RedrawRequested 都强制提交一帧，
        // 否则 X11 上子窗口/模态窗口可能残留隐藏前的像素。
        if frameChanged || !rendered || self.trayRestoreFrames > 0 {
            self.render_window(id);
        }
    }

    fn has_pending_work(&self) -> bool {
        self.hasPendingWork()
    }

    /// 消费运行时的失效队列，按窗口请求重绘（替代 `has_pending_work` 轮询）。
    fn request_redraw_pending(&self) -> usize {
        let ids = rustmp_runtime::runtime::takeRedrawRequests();
        let count = ids.len();
        for id in ids {
            self.request_redraw(id);
        }
        count
    }

    fn window_count(&self) -> usize {
        self.windowCount()
    }

    fn has_closed_windows(&self) -> bool {
        !self.closed.is_empty()
    }

    fn onUserEvent(&mut self) {
        self.onTrayEvent();
        // 异步任务唤醒（tokio 定时器到期 / 后台回投）也走该事件：
        // 泵一帧让 performFrame 排空主线程任务并推进 Future。
        self.request_redraw_all();
    }

    fn focusModalForBlocked(&mut self, id: WindowId) {
        self.focusModalForBlocked(id);
    }

    fn pumpTrayRestoreFrames(&mut self) {
        DesktopApp::pumpTrayRestoreFrames(self);
    }
}

impl DesktopApp {
    /// 模态父窗口被任务栏 / WM 激活时，立即把焦点还给模态子窗口。
    pub(crate) fn focusModalForBlocked(&mut self, id: WindowId) {
        let Some(modal) = self
            .windows
            .iter()
            .find(|(_, state)| state.config.isModal && state.config.parent == Some(id))
            .map(|(id, _)| *id)
        else { return };
        if let Some(state) = self.windows.get(&modal) {
            state.winit.focus_window();
            state.winit.request_redraw();
        }
        postAppAction(move |app, _| {
            if let Some(state) = app.windows.get(&modal) {
                #[cfg(target_os = "linux")]
                {
                    if !Self::activateWithWm(&state.winit) {
                        Self::forceX11Click(&state.winit);
                    }
                }
                state.winit.request_redraw();
            }
        });
    }

    /// 同步 WM 中的模态状态：模态窗口声明 modal/transient，其父窗口从任务栏隐藏。
    pub fn syncModalTaskbarState(&mut self) {
        #[cfg(target_os = "linux")]
        {
            let entries: Vec<_> = self
                .windows
                .iter()
                .map(|(id, state)| {
                    (*id, state.config.isModal, state.config.parent, Self::x11WindowInfo(&state.winit))
                })
                .collect();
            let modalParents: Vec<_> = entries
                .iter()
                .filter(|entry| entry.1)
                .filter_map(|entry| entry.2)
                .collect();
            for (id, isModal, parent, info) in entries {
                let Some((window, root, _, _)) = info else { continue };
                if isModal {
                    let parentWindow = parent.and_then(|parent| {
                        self.windows.get(&parent).and_then(|state| {
                            Self::x11WindowInfo(&state.winit).map(|info| info.0)
                        })
                    });
                    Self::x11SetModalDialog(window, root, parentWindow);
                }
                Self::x11SetSkipTaskbar(window, root, modalParents.contains(&id));
            }
        }
    }
}
