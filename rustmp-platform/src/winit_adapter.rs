//! 共享 winit 事件循环适配器（对齐 compose-rs `render::host`）：
//! desktop / web 都复用同一套循环、帧时钟与 ControlFlow 策略；
//! host trait 只暴露多窗口 / 平台特化回调，不再把事件循环写进 desktop。

use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId as WinitWindowId;

use rustmp_animation::driver::{takeAnimFramesRequest, takeWakeDelay};
use rustmp_runtime::prelude::takeTaskWakeDelay;
use rustmp_runtime::runtime::WindowId;

use crate::frame::minWakeDelay;

/// 宿主交给共享 winit 适配器的最小接口。
/// Desktop 实现多窗口 / 原生装饰 / 模态阻断；单 Surface 平台可直接实现为单窗口。
pub trait WinitSceneHost: Sized {
    fn initialize(&mut self);
    fn create_pending_windows(&mut self, event_loop: &ActiveEventLoop);
    fn window_id(&self, winit_id: WinitWindowId) -> Option<WindowId>;
    fn is_input_blocked(&self, id: WindowId) -> bool;
    /// 模态父窗口获得焦点时，立即把焦点还给模态子窗口（阻止任务栏切回父窗口）。
    fn focusModalForBlocked(&mut self, _id: WindowId) {}
    fn dispatch_event(&mut self, id: WindowId, event: &WindowEvent);
    fn request_redraw(&self, id: WindowId);
    fn request_redraw_all(&self);
    fn close_requested(
        &mut self,
        id: WindowId,
        winit_id: WinitWindowId,
        event_loop: &ActiveEventLoop,
    ) -> bool;
    fn resized(&mut self, id: WindowId, size: PhysicalSize<u32>);
    fn redraw_requested(&mut self, id: WindowId, now_ns: i64);
    fn has_pending_work(&self) -> bool;
    /// 失效驱动：只给「组合/状态刚失效」的窗口请求一帧（对齐 compose-rs `on_recompose`）。
    fn request_redraw_pending(&self) -> usize { 0 }
    fn window_count(&self) -> usize;
    fn has_closed_windows(&self) -> bool;
    /// `EventLoopProxy<()>` 唤醒的用户事件（系统托盘等宿主扩展）。
    fn onUserEvent(&mut self) {}
    /// 托盘恢复后额外泵送几帧重绘。
    fn pumpTrayRestoreFrames(&mut self) {}
}

/// winit 应用包装：平台循环只依赖 [`WinitSceneHost`]，不绑定具体窗口管理实现。
pub struct WinitApp<H: WinitSceneHost> {
    pub host: H,
}

impl<H: WinitSceneHost + 'static> WinitApp<H> {
    pub fn new(host: H) -> Self {
        Self { host }
    }

    /// 桌面 / 移动端 winit 阻塞入口。
    pub fn run(mut self, event_loop: EventLoop<()>) {
        self.host.initialize();
        event_loop.run_app(&mut self).expect("desktop event loop failed");
    }

    /// Web/wasm 非阻塞入口，对应 compose-rs `EventLoopExtWebSys::spawn_app`。
    #[cfg(target_arch = "wasm32")]
    pub fn spawn(mut self, event_loop: EventLoop<()>) {
        use winit::platform::web::EventLoopExtWebSys;
        self.host.initialize();
        event_loop.spawn_app(self);
    }
}

impl<H: WinitSceneHost> ApplicationHandler for WinitApp<H> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.host.create_pending_windows(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        winit_id: WinitWindowId,
        event: WindowEvent,
    ) {
        let Some(id) = self.host.window_id(winit_id) else { return };
        if matches!(event, WindowEvent::Focused(true)) {
            self.host.focusModalForBlocked(id);
        }
        let blocked = self.host.is_input_blocked(id)
            && !matches!(event, WindowEvent::RedrawRequested | WindowEvent::Resized(_));
        if !blocked {
            self.host.dispatch_event(id, &event);
        }
        if !matches!(&event, WindowEvent::RedrawRequested | WindowEvent::CloseRequested) {
            self.host.request_redraw(id);
        }
        match event {
            WindowEvent::CloseRequested => {
                if self.host.close_requested(id, winit_id, event_loop) {
                    event_loop.exit();
                }
            }
            WindowEvent::Resized(size) => self.host.resized(id, size),
            WindowEvent::RedrawRequested => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as i64)
                    .unwrap_or(0);
                self.host.redraw_requested(id, now);
            }
            _ => {}
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, _event: ()) {
        self.host.onUserEvent();
    }

    fn new_events(&mut self, _event_loop: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            self.host.request_redraw_all();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.host.create_pending_windows(event_loop);
        self.host.pumpTrayRestoreFrames();
        if self.host.has_closed_windows() && self.host.window_count() == 0 {
            event_loop.exit();
            return;
        }
        // 失效驱动：只给刚失效的窗口请求一帧，静态窗口不跟着空转（对齐 compose-rs `on_recompose`）。
        self.host.request_redraw_pending();
        // 连续动画帧请求（读取即清除）；动画到位即停驱。
        if takeAnimFramesRequest() {
            self.host.request_redraw_all();
        }
        if let Some(delay) = minWakeDelay(takeWakeDelay(), takeTaskWakeDelay()) {
            let duration = std::time::Duration::from_secs_f32(delay.max(0.0));
            #[cfg(target_arch = "wasm32")]
            let deadline = web_time::Instant::now() + duration;
            #[cfg(not(target_arch = "wasm32"))]
            let deadline = std::time::Instant::now() + duration;
            event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}
