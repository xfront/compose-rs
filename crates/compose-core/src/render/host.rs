//! 跨平台 winit 宿主循环 — 桌面 / Web 共用（iOS / OHOS / Android 由各自平台后端驱动）。
//!
//! 本模块属于「平台层之上」共享宿主：组合/布局/绘制/事件派发公共管线在
//! [`crate::render::kernel::Kernel`](crate::render::kernel::Kernel)（四端共用），此处只负责：
//! - 桌面字体扫描（linux 系统字体目录，简化版）
//! - winit 事件翻译（鼠标/滚轮/键盘 → `Kernel` 派发原语）
//! - 帧调度门控（交互立即渲染；动画连续帧；空闲 Wait）
//!
//! # 多窗口
//!
//! 每个窗口一个 [`Kernel`]（自己的组合根 / 保留模式缓存 / GPU 表面），共享同一线程的
//! 运行时 arena（节点与作用域 id 全局唯一），对齐 Compose「单 Recomposer + 多 ComposeScene」。
//! 由此本模块额外负责：
//! - 窗口注册表：按 `WindowId` 路由事件到对应 `Kernel`；
//! - 全局帧时钟：每轮事件循环只 `advance_frame` 一次（否则 N 个窗口动画快 N 倍）；
//! - 续帧只给「有动画 / 有待重组」的窗口请求重绘，其余窗口保持休眠；
//! - 开窗 / 关窗请求先进队列，由下一轮事件循环统一执行（组合期不能同步建窗）。
//!
//! Web（wasm32）用 `EventLoopExtWebSys::spawn_app`（`run_app` 非阻塞，main 立即返回）；
//! Android 走 `android-activity` 事件循环（见 `crate::platform::android`）；
//! iOS / OHOS 由宿主驱动（UIKit CADisplayLink / ArkTS vsync）调 `Kernel::frame`，不跑 winit。

use compose::runtime::Recomposer;
use crate::render::gpu::GpuRenderer;
use crate::render::kernel::Kernel;

// 与应用入口同名的 trait/初始化 re-export（业务侧 `use compose::{App, init_text_context}`）。
pub use crate::render::kernel::{init_text_context, App};

// iOS / OHOS / Android 由宿主驱动，不跑 winit 事件循环，故本段整体不编译。
#[cfg(all(
    not(target_os = "android"),
    not(target_env = "ohos"),
    not(target_os = "ios")
))]
mod winit_host {
    use super::*;
    use compose::runtime::NavKey;
    use std::sync::Arc;
    #[cfg(all(
        not(target_arch = "wasm32"),
        not(target_os = "android"),
        not(target_env = "ohos"),
        not(target_os = "ios")
    ))]
    use raw_window_handle::HasWindowHandle;

    /// 把 X11 窗口裁成圆角形状。
    ///
    /// 无 compositor 的 X11 上真透明窗口的 alpha=0 像素会被渲成黑角，
    /// 而仅靠清屏色继承父窗口又会在 Dialog 覆盖其它窗口时露出方形色块。
    /// XShape 在服务端把圆角外区域从窗口可见/输入区域中剔除，四角直接露出
    /// 下方窗口内容，彻底消除“白方块 / 残影”，且不依赖 compositor。
    #[cfg(target_os = "linux")]
    fn apply_rounded_window_shape(
        window: &winit::window::Window,
        size: (u32, u32),
        radius_logical: f32,
    ) {
        use raw_window_handle::RawWindowHandle;
        use x11rb::protocol::shape::{SK, SO};
        use x11rb::protocol::xproto::{ClipOrdering, Rectangle};
        use x11rb::connection::Connection;

        let xid = match window.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Xlib(h)) => h.window as u32,
            Ok(RawWindowHandle::Xcb(h)) => h.window.get(),
            _ => return,
        };
        let (w, h) = size;
        if w == 0 || h == 0 {
            return;
        }
        let scale = window.scale_factor() as f32;
        let radius = (radius_logical * scale)
            .min(w as f32 * 0.5)
            .min(h as f32 * 0.5)
            .max(1.0);
        let r2 = radius * radius;
        // 逐扫描线近似圆角：每行一条矩形，按 Y 排序即可（YXBanded）。
        let mut rects = Vec::with_capacity(h as usize);
        for y in 0..h {
            let cy = y as f32 + 0.5;
            let inset = if cy < radius {
                let dy = radius - cy;
                radius - (r2 - dy * dy).max(0.0).sqrt()
            } else if cy > h as f32 - radius {
                let dy = cy - (h as f32 - radius);
                radius - (r2 - dy * dy).max(0.0).sqrt()
            } else {
                0.0
            };
            let x0 = inset.ceil() as i16;
            let x1 = (w as f32 - inset).floor() as i16;
            if x1 > x0 {
                rects.push(Rectangle {
                    x: x0,
                    y: y as i16,
                    width: (x1 - x0) as u16,
                    height: 1,
                });
            }
        }
        let Ok((conn, _)) = x11rb::connect(None) else { return };
        let _ = x11rb::protocol::shape::rectangles(
            &conn,
            SO::SET,
            SK::BOUNDING,
            ClipOrdering::YX_BANDED,
            xid,
            0,
            0,
            &rects,
        );
        let _ = x11rb::protocol::shape::rectangles(
            &conn,
            SO::SET,
            SK::CLIP,
            ClipOrdering::YX_BANDED,
            xid,
            0,
            0,
            &rects,
        );
        let _ = conn.flush();
    }

    // winit 在 wasm32 下用 web_time::Instant（ControlFlow::WaitUntil 的参数类型），
    // 桌面用 std::time::Instant；统一别名避免两套 cfg 分支。
    #[cfg(target_arch = "wasm32")]
    use web_time::{Duration, Instant};
    #[cfg(not(target_arch = "wasm32"))]
    use std::time::{Duration, Instant};

    // ── winit 事件处理 ───────────────────────────────────────────────────────

    thread_local! {
        static KMOD_SHIFT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static KMOD_CTRL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static KMOD_ALT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// macOS 的 Command / 其它平台的 Super（winit 叫 logo/super）。
        static KMOD_META: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// 当前修饰键 `(Ctrl, Shift, Alt, Meta)`。
    ///
    /// 点击回调只给坐标、不给修饰键，应用层要判断「按住 Ctrl/Command 再点」就得有个
    /// 能随时读的地方。这里读的是 `WE::ModifiersChanged` 写进来的状态，三个桌面平台同源。
    pub fn modifier_state() -> (bool, bool, bool, bool) {
        (
            KMOD_CTRL.with(|c| c.get()),
            KMOD_SHIFT.with(|s| s.get()),
            KMOD_ALT.with(|a| a.get()),
            KMOD_META.with(|m| m.get()),
        )
    }

    /// 窗口初始配置（标题 + 逻辑尺寸），由宿主入口注入，库内不写死。
    ///
    /// 尺寸语义对齐 Jetpack Compose for Desktop 的 `WindowState`：
    /// `None` 相当于 `Dp.Unspecified` —— 不强制尺寸，交由平台默认；
    /// `Some(w, h)` 相当于显式 `rememberWindowState(width = …, height = …)`。
    #[derive(Clone, Debug)]
    pub struct WindowConfig {
        pub title: String,
        pub width: Option<f64>,
        pub height: Option<f64>,
        pub decorations: bool,
        /// Border thickness (logical px) that starts an OS resize drag; 0 disables.
        pub resize_border: f32,
        /// Window insets injected into `LocalWindowInsets` for this composition.
        pub insets: crate::foundation::WindowInsets,
        /// Desktop modal parent: the child is created as a platform window parented to it,
        /// and the parent is disabled while the dialog is alive.
        pub parent: Option<WindowHandle>,
        pub modal: bool,
        /// Center the window on its parent (desktop modal dialogs). Applied at creation.
        pub center_on_parent: bool,
        /// Transparent window background: rounded dialogs must not expose the
        /// native white square at their four corners.
        pub transparent: bool,
    }

    impl Default for WindowConfig {
        fn default() -> Self {
            Self {
                title: "compose — Jetpack Compose style GUI for Rust".into(),
                width: None,
                height: None,
                decorations: true,
                resize_border: 0.0,
                insets: crate::foundation::WindowInsets::none(),
                parent: None,
                modal: false,
                center_on_parent: false,
                transparent: false,
            }
        }
    }

    impl WindowConfig {
        /// 显式指定逻辑尺寸。
        pub fn sized(title: impl Into<String>, width: f64, height: f64) -> Self {
            Self {
                title: title.into(),
                width: Some(width),
                height: Some(height),
                decorations: true,
                resize_border: 0.0,
                insets: crate::foundation::WindowInsets::none(),
                parent: None,
                modal: false,
                center_on_parent: false,
                transparent: false,
            }
        }

        /// 注入窗口边距（Android/iOS 后端可把系统栏 / IME 高度传进来）。
        pub fn with_insets(mut self, insets: crate::foundation::WindowInsets) -> Self {
            self.insets = insets;
            self
        }
        /// Borderless window: the app draws its own title bar / window controls.
        pub fn undecorated(mut self) -> Self {
            self.decorations = false;
            self
        }
        /// Enable borderless edge/corner resize with a grip band of `px` logical
        /// pixels. `0.0` (default) disables it.
        pub fn resizable(mut self, px: f32) -> Self {
            self.resize_border = px;
            self
        }
        /// Desktop modal dialog: parent the new window to `parent` and block input on it.
        pub fn modal(mut self, parent: WindowHandle) -> Self {
            self.parent = Some(parent);
            self.modal = true;
            self
        }
        /// Center the window on its parent when created (dialogs).
        pub fn centered(mut self) -> Self {
            self.center_on_parent = true;
            self
        }
        /// Transparent background so rounded content does not expose native square corners.
        pub fn transparent(mut self) -> Self {
            self.transparent = true;
            self
        }
    }

    /// 窗口句柄（本线程内唯一；窗口关闭后不再复用）。
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct WindowHandle(pub(crate) u64);

    /// 窗口槽：一个窗口的全部状态。多窗口共享 arena，但渲染资源各自独立。
    struct WindowSlot {
        handle: WindowHandle,
        window: Arc<winit::window::Window>,
        renderer: GpuRenderer,
        kernel: Kernel,
        /// 本窗口的重组监听（关窗时注销；监听器本身持 `Weak<Window>`）。
        listener: compose::runtime::RecomposeListener,
        /// 本窗口内最后一次指针位置（物理像素）：按下/抬起事件本身不带坐标。
        mouse: (f32, f32),
        /// 边缘缩放命中带厚度（逻辑像素）；0 关闭。
        resize_border: f32,
        /// 上次已知的真实最大化状态（在 `WE::Resized` 里比对，变化才触发回调）。
        maximized: bool,
        /// Desktop modal dialog parent to re-enable on close.
        modal_parent: Option<WindowHandle>,
        /// 缓存的物理内尺寸（像素）；建窗与 `WE::Resized` 时更新。
        /// 事件派发期间不再调 `Window::inner_size()`（X11 `GetGeometry`）：
        /// 窗口已被销毁时该查询会让 winit panic（X11 bad drawable）。
        size: (u32, u32),
        /// Dialog 的逻辑圆角半径；>0 时 X11 用 Shape 扩展裁掉四角方形像素。
        #[cfg(target_os = "linux")]
        rounded_radius: f32,
    }

    /// 待建窗口请求（在组合 / 事件回调里登记，事件循环下一轮执行）。
    struct OpenRequest {
        handle: WindowHandle,
        config: WindowConfig,
        app: Box<dyn App>,
    }

    thread_local! {
        /// 主窗口配置 + 应用（`resumed` 时建首个窗口）。
        static MAIN_WINDOW: std::cell::RefCell<Option<(WindowConfig, Box<dyn App>)>> =
            const { std::cell::RefCell::new(None) };
        static SLOTS: std::cell::RefCell<Vec<WindowSlot>> =
            const { std::cell::RefCell::new(Vec::new()) };
        static PENDING_OPEN: std::cell::RefCell<Vec<OpenRequest>> =
            const { std::cell::RefCell::new(Vec::new()) };
        static PENDING_CLOSE: std::cell::RefCell<Vec<WindowHandle>> =
            const { std::cell::RefCell::new(Vec::new()) };
        static NEXT_HANDLE: std::cell::Cell<u64> = const { std::cell::Cell::new(1) };
        /// 当前正在组合 / 派发事件的窗口（`current_window()` 的来源）。
        static CURRENT_WINDOW: std::cell::Cell<Option<WindowHandle>> =
            const { std::cell::Cell::new(None) };
        /// 事件循环代理：在组合/回调里开窗关窗后唤醒事件循环排空请求队列。
        static PROXY: std::cell::RefCell<Option<winit::event_loop::EventLoopProxy<()>>> =
            const { std::cell::RefCell::new(None) };
    }

    fn alloc_handle() -> WindowHandle {
        NEXT_HANDLE.with(|c| {
            let h = WindowHandle(c.get());
            c.set(h.0 + 1);
            h
        })
    }

    fn wake() {
        PROXY.with(|p| {
            if let Some(proxy) = p.borrow().as_ref() {
                let _ = proxy.send_event(());
            }
        });
    }

    /// 打开一个新窗口（可在组合闭包或事件回调中调用）。
    ///
    /// 实际建窗发生在下一次事件循环迭代（组合期同步建窗会重入运行时）；返回的句柄
    /// 立即有效，可交给 [`close_window`]。`app` 拥有本窗口的独立内容与主题。
    pub fn open_window(config: WindowConfig, app: impl App + 'static) -> WindowHandle {
        let handle = alloc_handle();
        PENDING_OPEN.with(|q| {
            q.borrow_mut().push(OpenRequest { handle, config, app: Box::new(app) });
        });
        wake();
        handle
    }

    /// 打开桌面模态对话框窗口：以当前窗口为父窗口并阻断其输入。
    #[cfg(all(
        not(target_arch = "wasm32"),
        not(target_os = "android"),
        not(target_env = "ohos"),
        not(target_os = "ios")
    ))]
    pub fn open_modal_window(
        config: WindowConfig,
        parent: WindowHandle,
        app: impl App + 'static,
    ) -> WindowHandle {
        open_window(config.modal(parent), app)
    }

    /// 请求关闭指定窗口；最后一个窗口关闭后应用退出。
    pub fn close_window(handle: WindowHandle) {
        PENDING_CLOSE.with(|q| q.borrow_mut().push(handle));
        wake();
    }

    /// 当前窗口（组合期间 / 该窗口的事件派发期间）。
    ///
    /// 点击回调里据此获知「是哪个窗口触发了我」，例如自己开的子窗口里的关闭按钮。
    pub fn current_window() -> Option<WindowHandle> {
        // token 优先：宿主 `pump()` 在 `WindowCtx::enter(本窗口)` 内调用
        // `advance_frame`，全局帧里对**另一个窗口**的 scope 做定向重组时，
        // CURRENT_WINDOW 仍是正在绘制的窗口（非 None）。此时 `run_scope` 按
        // 归属根写入的 token 才是权威——必须优先，否则浮层/菜单串到绘制窗口。
        crate::runtime::current_window_token()
            .map(WindowHandle)
            .or_else(|| CURRENT_WINDOW.with(|c| c.get()))
    }

    /// 当前打开的窗口数量。
    pub fn window_count() -> usize {
        SLOTS.with(|s| s.borrow().len())
    }

    /// 关窗时清理该窗口在宿主侧登记的全部关联状态。
    ///
    /// 窗口槽位 drop 只回收 Kernel/GPU，宿主另有若干按句柄登记的 TLS：
    /// raw_input 转发器、最大化钩子、拖拽 / 缩放请求。不清理会随开关窗累积闭包
    /// （内存泄漏），或让下一轮误对已关窗口发起 OS 拖拽 / 触发旧回调。
    fn cleanup_closed_window(handle: WindowHandle) {
        crate::raw_input::uninstall(handle);
        MAX_HOOKS.with(|v| v.borrow_mut().retain(|(h, _)| *h != handle));
        DRAG_REQUEST.with(|d| {
            if d.get() == Some(handle) {
                d.set(None);
            }
        });
        RESIZE_REQUEST.with(|r| {
            if r.get().map(|(h, _)| h) == Some(handle) {
                r.set(None);
            }
        });
    }

    /// 在线程局部 wgpu-core 跟踪表析构前显式释放全部窗口/GPU 资源。
    ///
    /// 若依赖 TLS 析构顺序，`GpuRenderer` 会在 wgpu-core 的 `LockTrace` 之后释放，
    /// 进程退出时触发 `cannot access a Thread Local Storage value during or after destruction`。
    pub fn shutdown() {
        // 先释放 TLS 中缓存的 valo::Image（持有 wgpu Buffer/Texture），
        // 再释放窗口/GpuRenderer，最后才让线程局部析构。
        crate::render::image_cache::shutdown();
        let slots = SLOTS.with(|s| std::mem::take(&mut *s.borrow_mut()));
        for mut slot in slots {
            Recomposer::off_recompose(slot.listener);
            crate::runtime::unregister_root_window(slot.kernel.root.clone());
            cleanup_closed_window(slot.handle);
            #[cfg(all(
                not(target_arch = "wasm32"),
                not(target_os = "android"),
                not(target_env = "ohos"),
                not(target_os = "ios")
            ))]
            set_parent_enabled(slot.modal_parent, true);
            slot.kernel.dispose();
        }
        PENDING_OPEN.with(|q| q.borrow_mut().clear());
        PENDING_CLOSE.with(|q| q.borrow_mut().clear());
        PENDING_WINCTL.with(|q| q.borrow_mut().clear());
        MAIN_WINDOW.with(|m| *m.borrow_mut() = None);
        PROXY.with(|p| *p.borrow_mut() = None);
        CURRENT_WINDOW.with(|c| c.set(None));
    }

    /// 待处理的窗口控制请求（全屏 / 最小化）：组合期 / 事件回调里登记，drain 时统一执行
    /// （事件派发期间该窗口槽位被 `take_slot` 取出，无法即时命中，故排队到下一轮）。
    #[derive(Clone, Copy)]
    enum WinCtl {
        Fullscreen(bool),
        Minimize(bool),
        Maximize(bool),
    }

    thread_local! {
        static PENDING_WINCTL: std::cell::RefCell<Vec<(WindowHandle, WinCtl)>> =
            const { std::cell::RefCell::new(Vec::new()) };
    }

    /// 设置窗口无边框全屏 / 取消全屏（下一轮事件循环生效）。
    pub fn set_fullscreen(handle: WindowHandle, on: bool) {
        PENDING_WINCTL.with(|q| q.borrow_mut().push((handle, WinCtl::Fullscreen(on))));
        wake();
    }

    /// 最小化 / 还原窗口（下一轮事件循环生效）。
    pub fn set_minimized(handle: WindowHandle, on: bool) {
        PENDING_WINCTL.with(|q| q.borrow_mut().push((handle, WinCtl::Minimize(on))));
        wake();
    }

    /// Maximize / restore a window (applied on the next event-loop turn).
    pub fn set_maximized(handle: WindowHandle, on: bool) {
        PENDING_WINCTL.with(|q| q.borrow_mut().push((handle, WinCtl::Maximize(on))));
        wake();
    }

    thread_local! {
        /// Window whose OS-level move should start on this event-loop turn.
        /// Set by a title-bar press handler, drained in `window_event` while the
        /// slot is still in hand (so `drag_window` runs in the same mouse turn).
        static DRAG_REQUEST: std::cell::Cell<Option<WindowHandle>> =
            const { std::cell::Cell::new(None) };
    }

    /// Begin an OS window drag from a title-bar press handler.
    pub fn start_window_drag(handle: WindowHandle) {
        DRAG_REQUEST.with(|d| d.set(Some(handle)));
        wake();
    }

    /// Which window border a resize drag should grab (mirrors winit
    /// `ResizeDirection`; kept neutral so winit types stay out of the API).
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum ResizeEdge {
        North,
        South,
        East,
        West,
        NorthEast,
        NorthWest,
        SouthEast,
        SouthWest,
    }

    thread_local! {
        /// Window + border whose OS resize should start this event-loop turn.
        static RESIZE_REQUEST: std::cell::Cell<Option<(WindowHandle, ResizeEdge)>> =
            const { std::cell::Cell::new(None) };
    }

    /// Begin an OS window resize from a border (borderless edge drag). Call from
    /// a pointer-press handler; executed within the same `window_event` turn.
    pub fn start_window_resize(handle: WindowHandle, edge: ResizeEdge) {
        RESIZE_REQUEST.with(|r| r.set(Some((handle, edge))));
        wake();
    }

    thread_local! {
        /// Per-window callbacks fired when the real maximized state flips
        /// (detected in `WE::Resized`, the only spot the slot + `is_maximized()`
        /// are both reachable — composition runs with the slot taken out).
        static MAX_HOOKS: std::cell::RefCell<
            Vec<(WindowHandle, Box<dyn FnMut(bool)>)>,
        > = const { std::cell::RefCell::new(Vec::new()) };
    }

    /// Mirror a window's real maximized state into the app. The callback runs on
    /// the main thread inside `window_event`; register it once, e.g. from the
    /// first composition where `current_window()` is the target window.
    pub fn on_maximized_changed(handle: WindowHandle, f: impl FnMut(bool) + 'static) {
        MAX_HOOKS.with(|v| v.borrow_mut().push((handle, Box::new(f))));
    }

    /// 事件派发 / 组合期间的「当前窗口」守卫，`Drop` 时恢复进入前的值。
    struct WindowCtx {
        prev: Option<WindowHandle>,
        prev_token: Option<u64>,
    }

    impl WindowCtx {
        fn enter(handle: WindowHandle) -> Self {
            let prev = CURRENT_WINDOW.with(|c| c.get());
            let prev_token = crate::runtime::set_current_window_token(Some(handle.0));
            CURRENT_WINDOW.with(|c| c.set(Some(handle)));
            Self { prev, prev_token }
        }
    }

    impl Drop for WindowCtx {
        fn drop(&mut self) {
            let _ = crate::runtime::set_current_window_token(self.prev_token);
            CURRENT_WINDOW.with(|c| c.set(self.prev));
        }
    }

    /// 按窗口 id 取出槽位（派发期间槽位不在注册表里：避免持有 `RefCell` 借用时
    /// 回调再进来开窗/关窗造成重复借用）。
    fn take_slot(id: winit::window::WindowId) -> Option<WindowSlot> {
        SLOTS.with(|s| {
            let mut v = s.borrow_mut();
            let i = v.iter().position(|x| x.window.id() == id)?;
            Some(v.remove(i))
        })
    }

    fn put_slot(slot: WindowSlot) {
        SLOTS.with(|s| s.borrow_mut().push(slot));
    }

    /// 强制某窗口下一帧完整重绘（绕过增量脏区短路）。
    ///
    /// 模态子窗口销毁后，X11 上父窗口被遮挡的区域需要重画；但父窗口的组合树
    /// 本身没变（`scene_is_clean` 为真），`draw_frame` 的快路径会跳过绘制，
    /// 于是残留旧像素——表现为「关掉 dialog 后要动一下鼠标才消失」。
    /// 这里显式失效根节点绘制标记并请求重绘，让父窗口立即刷掉残影。
    fn invalidate_window_draw(handle: WindowHandle) {
        SLOTS.with(|s| {
            if let Some(slot) = s.borrow().iter().find(|x| x.handle == handle) {
                compose::layout::invalidate_draw_node(slot.kernel.root.clone());
                slot.window.request_redraw();
            }
        });
    }

    fn request_redraw_all() {
        SLOTS.with(|s| {
            for slot in s.borrow().iter() {
                slot.window.request_redraw();
            }
        });
    }

    #[cfg(all(
        not(target_arch = "wasm32"),
        not(target_os = "android"),
        not(target_env = "ohos"),
        not(target_os = "ios")
    ))]
    fn set_parent_enabled(parent: Option<WindowHandle>, enabled: bool) {
        #[cfg(target_os = "windows")]
        {
            use winit::platform::windows::WindowExtWindows;
            if let Some(parent) = parent {
                SLOTS.with(|s| {
                    if let Some(slot) = s.borrow().iter().find(|x| x.handle == parent) {
                        slot.window.set_enable(enabled);
                    }
                });
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (parent, enabled);
        }
    }

    /// 创建窗口并完成首帧组合。尺寸取实际内尺寸（平台可能按 DPI/最小尺寸调整）。
    fn create_slot(
        event_loop: &winit::event_loop::ActiveEventLoop,
        req: OpenRequest,
    ) -> Option<WindowSlot> {
        let OpenRequest { handle, config, app } = req;
        let mut attrs = winit::window::Window::default_attributes().with_title(config.title.clone());
        // Unspecified（None）→ 平台默认尺寸；Some → 显式逻辑尺寸。
        if let (Some(w), Some(h)) = (config.width, config.height) {
            attrs = attrs.with_inner_size(winit::dpi::LogicalSize::new(w, h));
        }
        if !config.decorations {
            attrs = attrs.with_decorations(false);
        }
        // 注：`transparent` 不设 `with_transparent(true)`——无 compositor 的 X11
        // 上真透明会把清屏 alpha=0 渲成黑角。改为在下方让清屏色继承父窗口背景，
        // 四角与父同色即视觉透明，且不会有黑块 / 白方块。
        // 桌面模态对话框：不建立 X11 父子窗口关系。子窗口在 X11 无 compositor
        // 下用 XMoveWindow 拖动会留残影、OS drag_window 也常被 WM 忽略。改为独立
        // 顶层窗口 + AlwaysOnTop 层级，模态性由 set_parent_enabled / modal_parent 保证。
        #[cfg(all(
            not(target_arch = "wasm32"),
            not(target_os = "android"),
            not(target_env = "ohos"),
            not(target_os = "ios")
        ))]
        if config.modal {
            use winit::window::WindowLevel;
            attrs = attrs.with_window_level(WindowLevel::AlwaysOnTop);
        }
        #[cfg(all(
            not(target_arch = "wasm32"),
            not(target_os = "android"),
            not(target_env = "ohos"),
            not(target_os = "ios")
        ))]
        if config.center_on_parent {
            // create_window 会立刻映射窗口；若等建窗后再 set_outer_position，
            // X11 下肉眼会看到窗口先落在默认位置、再跳到中间。改为把居中坐标
            // 写进创建属性（winit 会转成 WmSizeHints 的 USPosition），首次映射
            // 即位于正中，彻底消除跳动。
            let parent_geo = config.parent.and_then(|ph| {
                SLOTS.with(|s| {
                    s.borrow().iter().find(|x| x.handle == ph).and_then(|slot| {
                        let pos = slot.window.outer_position().ok()?;
                        let size = slot.window.outer_size();
                        Some((
                            pos.x,
                            pos.y,
                            size.width as i32,
                            size.height as i32,
                            slot.window.scale_factor(),
                        ))
                    })
                })
            });
            if let Some((px, py, pw, ph, scale)) = parent_geo {
                // 独立顶层窗口：坐标用屏幕绝对（父窗口 outer 位置 + 尺寸）。
                // 无边框对话框 outer == inner，逻辑尺寸乘父窗口 DPI 即物理尺寸。
                let cw = (config.width.unwrap_or(800.0) * scale) as i32;
                let ch = (config.height.unwrap_or(600.0) * scale) as i32;
                let x = px + (pw - cw) / 2;
                let y = py + (ph - ch) / 2;
                attrs = attrs.with_position(winit::dpi::Position::Physical(
                    winit::dpi::PhysicalPosition::new(x, y),
                ));
            }
        }
        let window = Arc::new(event_loop.create_window(attrs).ok()?);
        #[cfg(all(
            not(target_arch = "wasm32"),
            not(target_os = "android"),
            not(target_env = "ohos"),
            not(target_os = "ios")
        ))]
        if config.modal {
            set_parent_enabled(config.parent, false);
        }
        // 开启输入法（IME）：中文等合成输入依赖 Ime 事件，默认窗口未启用。
        window.set_ime_allowed(true);

        let mut renderer = GpuRenderer::new();
        renderer.create_surface_from_window(window.clone());

        let size = window.inner_size();
        let (mut w, mut h) = (size.width as f32, size.height as f32);
        if w <= 0.0 || h <= 0.0 {
            // 某些平台在 create_window 当轮拿不到内尺寸：退回配置的逻辑尺寸（默认 800×600）。
            w = config.width.unwrap_or(800.0) as f32;
            h = config.height.unwrap_or(600.0) as f32;
        }
        let mut theme = app.theme();
        if config.transparent {
            // 圆角对话框四角不该露出与父窗口不同的底色。无 compositor 的 X11
            // 上真透明会被渲成黑角，故改为「清屏色继承父窗口背景」——四角与
            // 父窗口同色，视觉上等同于圆角透明，且不会出现黑块 / 白方块。
            let parent_bg = config.parent.and_then(|ph| {
                SLOTS.with(|s| {
                    s.borrow()
                        .iter()
                        .find(|x| x.handle == ph)
                        .map(|slot| slot.kernel.theme.background)
                })
            });
            if let Some(bg) = parent_bg {
                theme.background = bg;
            }
        }
        // 组合期也要能读到 current_window()（内容里可能直接引用自己的窗口句柄）。
        let ctx = WindowCtx::enter(handle);
        let mut app = app;
        let kernel = Kernel::new_sized_with_insets(theme, w, h, config.insets, move || app.content());
        // 注册组合根 → 窗口：全局帧的定向重组在 WindowCtx 之外运行时，
        // run_scope 据此恢复归属窗口，防止浮层/菜单串到别的窗口。
        crate::runtime::register_root_window(kernel.root.clone(), handle.0);
        drop(ctx);

        // 状态变化 → 只请求本窗口重绘（别的窗口保持休眠）。
        // 用 `Weak` 持窗口：关闭后监听器不会阻止窗口销毁（并在关窗时注销）。
        let weak = Arc::downgrade(&window);
        let root = kernel.root.clone();
        let listener = Recomposer::on_recompose(move || {
            if Recomposer::pending_for_root(root.clone()) {
                if let Some(w) = weak.upgrade() {
                    w.request_redraw();
                }
            }
        });

        #[cfg(target_os = "linux")]
        let rounded_radius = if config.transparent && !config.decorations { 28.0 } else { 0.0 };
        #[cfg(target_os = "linux")]
        if rounded_radius > 0.0 {
            apply_rounded_window_shape(&window, (size.width, size.height), rounded_radius);
        }
        window.request_redraw();
        Some(WindowSlot {
            handle,
            window,
            renderer,
            kernel,
            listener,
            mouse: (0.0, 0.0),
            resize_border: config.resize_border,
            maximized: false,
            modal_parent: if config.modal { config.parent } else { None },
            size: (size.width, size.height),
            #[cfg(target_os = "linux")]
            rounded_radius,
        })
    }

    struct Handler {
        /// 下一次「定点唤醒」的墙钟时刻（光标闪烁 / 自动轮播等非连续节奏）。
        next_wake: Option<Instant>,
        /// 上一轮 `advance_frame` 的时刻（多窗口共享同一全局帧时钟）。
        last_tick: Instant,
        /// 本轮事件循环是否已推进过全局帧（`new_events` 复位）。
        advanced: bool,
        /// 最近获得指针 / 焦点的窗口：全局 `cursor` 形状变化只应用到它。
        active: Option<WindowHandle>,
        /// `resumed` 已跑过：只有此后「无窗口」才意味着全部关完（启动瞬间不能误退出）。
        started: bool,
    }

    impl Handler {
        fn new() -> Self {
            Self {
                next_wake: None,
                last_tick: Instant::now(),
                advanced: false,
                active: None,
                started: false,
            }
        }

        /// 执行排队的开窗 / 关窗请求；无窗口时退出事件循环。
        fn drain_requests(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
            // 先关后开：「关掉最后一个窗口 + 同轮开新窗」不应被误判为退出。
            let closes = PENDING_CLOSE.with(|q| std::mem::take(&mut *q.borrow_mut()));
            for handle in closes {
                let slot = SLOTS.with(|s| {
                    let mut v = s.borrow_mut();
                    let i = v.iter().position(|x| x.handle == handle)?;
                    Some(v.remove(i))
                });
                if let Some(mut slot) = slot {
                    // 回收该根的作用域 / 节点 / 视口 / 布局约束；注销重组监听；
                    // 随后 drop 掉 `Arc<Window>` 即由平台销毁窗口。
                    Recomposer::off_recompose(slot.listener);
                    crate::runtime::unregister_root_window(slot.kernel.root.clone());
                    cleanup_closed_window(slot.handle);
                    if self.active == Some(slot.handle) {
                        self.active = None;
                    }
                    #[cfg(all(
                        not(target_arch = "wasm32"),
                        not(target_os = "android"),
                        not(target_env = "ohos"),
                        not(target_os = "ios")
                    ))]
                    {
                        set_parent_enabled(slot.modal_parent, true);
                        // 模态子窗口消失后父窗口被遮挡处要立即重画（否则要动鼠标才刷）。
                        if let Some(parent) = slot.modal_parent {
                            invalidate_window_draw(parent);
                        }
                    }
                    slot.kernel.dispose();
                }
            }
            let opens = PENDING_OPEN.with(|q| std::mem::take(&mut *q.borrow_mut()));
            for req in opens {
                if let Some(slot) = create_slot(event_loop, req) {
                    put_slot(slot);
                }
            }
            let ctrls = PENDING_WINCTL.with(|q| std::mem::take(&mut *q.borrow_mut()));
            for (handle, ctl) in ctrls {
                SLOTS.with(|s| {
                    if let Some(slot) = s.borrow().iter().find(|x| x.handle == handle) {
                        match ctl {
                            WinCtl::Fullscreen(on) => slot.window.set_fullscreen(
                                if on {
                                    Some(winit::window::Fullscreen::Borderless(None))
                                } else {
                                    None
                                },
                            ),
                            WinCtl::Minimize(on) => slot.window.set_minimized(on),
                            WinCtl::Maximize(on) => slot.window.set_maximized(on),
                        }
                        slot.window.request_redraw();
                    }
                });
            }
            if self.started && SLOTS.with(|s| s.borrow().is_empty()) {
                event_loop.exit();
            }
        }

        /// 绘制一个窗口。
        ///
        /// 全局帧时钟（[`compose::runtime::advance_frame`]）每轮事件循环只推进一次：
        /// 同轮多个窗口共享同一时间戳与同一次动画采样。
        fn pump(&mut self, slot: &mut WindowSlot) {
            if !self.advanced {
                let now = Instant::now();
                let delta = now.duration_since(self.last_tick).as_secs_f32().min(0.1);
                self.last_tick = now;
                compose::runtime::advance_frame(delta);
                self.advanced = true;
            }
            let (w, h) = (slot.size.0 as f32, slot.size.1 as f32);
            if w <= 0.0 || h <= 0.0 {
                return; // 最小化：没有可绘制表面
            }
            let ctx = WindowCtx::enter(slot.handle);
            let _ = slot.kernel.draw_frame(&mut slot.renderer, w, h);
            drop(ctx);

            // 续帧按根判定：只有本窗口「有动画」或「有待重组」才继续请求帧，
            // 静态窗口不跟着别的窗口一起 60fps 空转。
            let root = slot.kernel.root.clone();
            let busy = Recomposer::pending_for_root(root.clone())
                || compose::animation::running_animation_roots().contains(&root);
            if busy {
                slot.window.request_redraw();
            }

            // 光标形状：控件/手势层登记的期望光标，仅在变化时调 OS API；
            // 只由最近活动的窗口应用（全局单份状态，避免各窗口互相覆盖）。
            if self.active == Some(slot.handle) {
                if let Some(c) = compose::cursor::take_cursor_change() {
                    slot.window.set_cursor(map_cursor(c));
                }
            }
        }
    }

    impl winit::application::ApplicationHandler for Handler {
        fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
            init_text_context(crate::render::default_font_collection());
            // 首次 resumed：创建主窗口；已有窗口（桌面不会二次 resumed）只补一帧。
            if SLOTS.with(|s| s.borrow().is_empty()) {
                if let Some((config, app)) = MAIN_WINDOW.with(|m| m.borrow_mut().take()) {
                    let handle = alloc_handle();
                    if let Some(slot) = create_slot(event_loop, OpenRequest { handle, config, app })
                    {
                        put_slot(slot);
                    }
                }
            }
            self.started = true;
            request_redraw_all();
        }

        fn window_event(
            &mut self,
            event_loop: &winit::event_loop::ActiveEventLoop,
            window_id: winit::window::WindowId,
            event: winit::event::WindowEvent,
        ) {
            use winit::event::{ElementState, Ime, MouseButton, WindowEvent as WE};
            let Some(mut slot) = take_slot(window_id) else {
                return; // 已关闭窗口的残留事件
            };
            let ctx = WindowCtx::enter(slot.handle);
            let handle = slot.handle;
            // ── 原始输入分流（远程桌面转发）：默认路由前交给已登记的窗口处理器。
            // 处理器返回 true = 已消费（跳过本地 UI 路由）；返回 false = 照常走本地。
            {
                use crate::raw_input::{RawEvent, RawKeyEvent};
                let (mx, my) = slot.mouse;
                let (sw, sh) = (slot.size.0 as f32, slot.size.1 as f32);
                let raw = match &event {
                    WE::CursorMoved { position, .. } => {
                        Some(RawEvent::Move { x: position.x as f32, y: position.y as f32 })
                    }
                    WE::MouseInput { state, button, .. } => {
                        let b = match button {
                            MouseButton::Left => 0u8,
                            MouseButton::Middle => 1u8,
                            MouseButton::Right => 2u8,
                            _ => 3u8,
                        };
                        match state {
                            ElementState::Pressed => {
                                Some(RawEvent::Press { x: mx, y: my, button: b })
                            }
                            ElementState::Released => {
                                Some(RawEvent::Release { x: mx, y: my, button: b })
                            }
                        }
                    }
                    WE::MouseWheel { delta, .. } => {
                        let (dx, dy) = match delta {
                            winit::event::MouseScrollDelta::LineDelta(x, y) => (*x as f32, *y as f32),
                            winit::event::MouseScrollDelta::PixelDelta(p) => (p.x as f32, p.y as f32),
                        };
                        Some(RawEvent::Wheel { x: mx, y: my, dx, dy })
                    }
                    WE::KeyboardInput { event: k, .. } => {
                        let shift = KMOD_SHIFT.with(|s| s.get());
                        let ctrl = KMOD_CTRL.with(|c| c.get());
                        let alt = KMOD_ALT.with(|a| a.get());
                        let meta = KMOD_META.with(|m| m.get());
                        let key = match &k.logical_key {
                            winit::keyboard::Key::Character(c) => c.to_string(),
                            winit::keyboard::Key::Named(n) => format!("{n:?}"),
                            _ => String::new(),
                        };
                        Some(RawEvent::Key(RawKeyEvent {
                            press: k.state == ElementState::Pressed,
                            key,
                            shift,
                            ctrl,
                            alt,
                            meta,
                        }))
                    }
                    _ => None,
                };
                // 把本窗口根设为"当前根"，让处理器内的 `layout::pointer_claimed`
                // 走本窗口的命中链（含浮层）；离开临界区务必恢复（含提前 return 路径）。
                let prev_root = crate::layout::current_root();
                crate::layout::set_current_root(Some(slot.kernel.root.clone()));
                let consumed =
                    raw.map_or(false, |r| crate::raw_input::dispatch(&handle, &r, sw, sh));
                crate::layout::set_current_root(prev_root);
                if consumed {
                    slot.window.request_redraw();
                    drop(ctx);
                    put_slot(slot);
                    return;
                }
            }
            match event {
                WE::CloseRequested => {
                    Recomposer::off_recompose(slot.listener);
                    crate::runtime::unregister_root_window(slot.kernel.root.clone());
                    cleanup_closed_window(slot.handle);
                    if self.active == Some(slot.handle) {
                        self.active = None;
                    }
                    #[cfg(all(
                        not(target_arch = "wasm32"),
                        not(target_os = "android"),
                        not(target_env = "ohos"),
                        not(target_os = "ios")
                    ))]
                    {
                        set_parent_enabled(slot.modal_parent, true);
                        // 同 drain_requests：子窗口消失要立即刷新父窗口被遮挡处。
                        if let Some(parent) = slot.modal_parent {
                            invalidate_window_draw(parent);
                        }
                    }
                    slot.kernel.dispose();
                    drop(slot);
                    drop(ctx);
                    if SLOTS.with(|s| s.borrow().is_empty()) {
                        event_loop.exit();
                    }
                    return;
                }
                WE::Resized(size) => {
                    slot.size = (size.width, size.height);
                    slot.renderer.resize(size.width, size.height);
                    #[cfg(target_os = "linux")]
                    if slot.rounded_radius > 0.0 {
                        apply_rounded_window_shape(
                            &slot.window,
                            (size.width, size.height),
                            slot.rounded_radius,
                        );
                    }
                    // Maximize / restore always changes the inner size, so this is
                    // where the WM's real state becomes observable. Compare against
                    // the cached edge and notify only on an actual transition.
                    let m = slot.window.is_maximized();
                    if m != slot.maximized {
                        slot.maximized = m;
                        MAX_HOOKS.with(|v| {
                            for (h, f) in v.borrow_mut().iter_mut() {
                                if *h == handle {
                                    f(m);
                                }
                            }
                        });
                    }
                    slot.window.request_redraw();
                }
                WE::RedrawRequested => self.pump(&mut slot),
                WE::Focused(true) => {
                    self.active = Some(handle);
                    slot.window.request_redraw();
                }
                WE::Focused(false) => {
                    // 键盘焦点跟随操作系统：窗口失焦即释放本窗口的聚焦控件。
                    // 只清属于本窗口的焦点——A 失焦与 B 获焦同轮交叠时，无差别
                    // clear_focus() 会把 B 刚建立的焦点一起清掉。
                    compose::runtime::clear_focus_in_window(handle.0);
                    // 文本字段焦点在 material 侧另有一套 TLS，无窗口键，仍需全清：
                    // 否则失焦窗口的字段会继续吃到本窗口路由来的回车 / 提交。
                    crate::input_router::blur();
                    slot.kernel.pointer_leave();
                    slot.window.request_redraw();
                }
                WE::CursorLeft { .. } => {
                    // 指针移出窗口（可能移向另一个窗口）：清本窗口的悬停高亮。
                    slot.kernel.pointer_leave();
                    slot.window.request_redraw();
                }
                WE::CursorMoved { position, .. } => {
                    let (px, py) = (position.x as f32, position.y as f32);
                    slot.mouse = (px, py);
                    self.active = Some(handle);
                    slot.kernel.pointer_move(px, py);
                    slot.window.request_redraw();
                }
                WE::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                } => {
                    let (mx, my) = slot.mouse;
                    self.active = Some(handle);
                    // 滚动条在右/下边缘时会被无边框窗口的 resize 热区覆盖：
                    // 先让滚动条命中优先，剩下的边缘才交给 OS 缩放。
                    let resized = !slot.kernel.scrollbar_at(mx, my)
                        && try_edge_resize(&mut slot, mx, my);
                    if !resized {
                        slot.kernel.pointer_down(mx, my);
                    }
                    slot.window.request_redraw();
                }
                WE::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Right,
                    ..
                } => {
                    // 右键按下即弹上下文菜单；抬起不派发（会命中刚弹出的遮罩而关掉菜单）。
                    let (mx, my) = slot.mouse;
                    self.active = Some(handle);
                    slot.kernel.pointer_secondary_click(mx, my);
                    slot.window.request_redraw();
                }
                WE::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Middle,
                    ..
                } => {
                    let (mx, my) = slot.mouse;
                    self.active = Some(handle);
                    slot.kernel.pointer_middle_click(mx, my);
                    slot.window.request_redraw();
                }
                WE::MouseInput {
                    state: ElementState::Released,
                    button: MouseButton::Left,
                    ..
                } => {
                    // 点击在抬起时结算（Flutter `onTap` / Compose `clickable` 语义）。
                    let (mx, my) = slot.mouse;
                    self.active = Some(handle);
                    slot.kernel.pointer_up(mx, my);
                    slot.window.request_redraw();
                }
                WE::MouseWheel { delta, .. } => {
                    let (mx, my) = slot.mouse;
                    let dy = match delta {
                        winit::event::MouseScrollDelta::LineDelta(_, dy) => dy * 40.0,
                        winit::event::MouseScrollDelta::PixelDelta(p) => p.y as f32,
                    };
                    crate::input_router::scroll(dy);
                    slot.kernel.scroll_at(mx, my, -dy);
                    slot.window.request_redraw();
                }
                WE::ModifiersChanged(mods) => {
                    let ms = mods.state();
                    KMOD_SHIFT.with(|s| s.set(ms.shift_key()));
                    KMOD_CTRL.with(|c| c.set(ms.control_key()));
                    KMOD_ALT.with(|a| a.set(ms.alt_key()));
                    KMOD_META.with(|m| m.set(ms.super_key()));
                }
                WE::KeyboardInput { event, .. } => {
                    if event.state == ElementState::Pressed {
                        let ctrl = KMOD_CTRL.with(|c| c.get());
                        let shift = KMOD_SHIFT.with(|s| s.get());
                        let meta = KMOD_META.with(|m| m.get());
                        // 回报 Shift 状态给富文本选区逻辑
                        crate::input_router::shift(shift);
                        // macOS 上 Command 承担 Ctrl 在别处的角色：那边 Cmd+C 是复制，而
                        // logical_key 给的仍是 "c"，不认 Cmd 就会把字符打进文本框。
                        let cmd = ctrl || (cfg!(target_os = "macos") && meta);
                        // Ctrl 组合键优先于普通字符（复制/剪切/粘贴/全选/撤销/重做）
                        if cmd {
                            if let winit::keyboard::Key::Character(ch) = &event.logical_key {
                                match ch.to_lowercase().as_str() {
                                    "c" => {
                                        crate::input_router::copy();
                                        slot.window.request_redraw();
                                    }
                                    "x" => {
                                        crate::input_router::cut();
                                        slot.window.request_redraw();
                                    }
                                    "v" => {
                                        crate::input_router::paste();
                                        slot.window.request_redraw();
                                    }
                                    "a" => {
                                        crate::input_router::select_all();
                                        slot.window.request_redraw();
                                    }
                                    "z" => {
                                        if shift {
                                            crate::input_router::redo();
                                        } else {
                                            crate::input_router::undo();
                                        }
                                        slot.window.request_redraw();
                                    }
                                    "y" => {
                                        crate::input_router::redo();
                                        slot.window.request_redraw();
                                    }
                                    _ => {}
                                }
                            }
                        } else {
                            match &event.logical_key {
                                winit::keyboard::Key::Character(ch) => {
                                    for c in ch.to_string().chars() {
                                        slot.kernel.char(c);
                                    }
                                }
                                winit::keyboard::Key::Named(winit::keyboard::NamedKey::Backspace) => {
                                    slot.kernel.backspace()
                                }
                                winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter) => {
                                    crate::input_router::enter()
                                }
                                winit::keyboard::Key::Named(winit::keyboard::NamedKey::ArrowUp) => {
                                    slot.kernel.key(NavKey::Up);
                                }
                                winit::keyboard::Key::Named(winit::keyboard::NamedKey::ArrowDown) => {
                                    slot.kernel.key(NavKey::Down);
                                }
                                winit::keyboard::Key::Named(winit::keyboard::NamedKey::ArrowLeft) => {
                                    slot.kernel.key(NavKey::Left);
                                }
                                winit::keyboard::Key::Named(winit::keyboard::NamedKey::ArrowRight) => {
                                    slot.kernel.key(NavKey::Right);
                                }
                                winit::keyboard::Key::Named(winit::keyboard::NamedKey::PageUp) => {
                                    slot.kernel.key(NavKey::PageUp);
                                }
                                winit::keyboard::Key::Named(winit::keyboard::NamedKey::PageDown) => {
                                    slot.kernel.key(NavKey::PageDown);
                                }
                                winit::keyboard::Key::Named(winit::keyboard::NamedKey::Home) => {
                                    slot.kernel.key(NavKey::Home);
                                }
                                winit::keyboard::Key::Named(winit::keyboard::NamedKey::End) => {
                                    slot.kernel.key(NavKey::End);
                                }
                                winit::keyboard::Key::Named(winit::keyboard::NamedKey::Delete) => {
                                    slot.kernel.key(NavKey::Delete);
                                }
                                winit::keyboard::Key::Named(winit::keyboard::NamedKey::F3) => {
                                    crate::input_router::find_next();
                                    slot.window.request_redraw();
                                }
                                winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape) => {
                                    crate::input_router::escape();
                                    slot.window.request_redraw();
                                }
                                _ => {}
                            }
                        }
                    }
                    slot.window.request_redraw();
                }
                WE::Ime(ime) => {
                    match ime {
                        Ime::Commit(Text) => crate::input_router::commit(&Text),
                        Ime::Preedit(Text, _) => crate::input_router::preedit(&Text),
                        Ime::Disabled => crate::input_router::preedit(""),
                        _ => {}
                    }
                    slot.window.request_redraw();
                }
                _ => {}
            }
            if DRAG_REQUEST.with(|d| d.get()) == Some(handle) {
                DRAG_REQUEST.with(|d| d.set(None));
                let _ = slot.window.drag_window();
            }
            let pending_resize = RESIZE_REQUEST.with(|r| r.get());
            if let Some((rh, edge)) = pending_resize {
                if rh == handle {
                    RESIZE_REQUEST.with(|r| r.set(None));
                    let dir = match edge {
                        ResizeEdge::North => winit::window::ResizeDirection::North,
                        ResizeEdge::South => winit::window::ResizeDirection::South,
                        ResizeEdge::East => winit::window::ResizeDirection::East,
                        ResizeEdge::West => winit::window::ResizeDirection::West,
                        ResizeEdge::NorthEast => winit::window::ResizeDirection::NorthEast,
                        ResizeEdge::NorthWest => winit::window::ResizeDirection::NorthWest,
                        ResizeEdge::SouthEast => winit::window::ResizeDirection::SouthEast,
                        ResizeEdge::SouthWest => winit::window::ResizeDirection::SouthWest,
                    };
                    let _ = slot.window.drag_resize_window(dir);
                }
            }
            drop(ctx);
            put_slot(slot);
        }

        fn user_event(&mut self, event_loop: &winit::event_loop::ActiveEventLoop, _event: ()) {
            // 组合/回调里登记的开窗、关窗请求：由事件循环统一执行。
            self.drain_requests(event_loop);
            // 后台线程 post_to_main 唤醒：请求重绘以在各窗口 pump 中排空主线程任务队列。
            request_redraw_all();
        }

        fn new_events(
            &mut self,
            _event_loop: &winit::event_loop::ActiveEventLoop,
            cause: winit::event::StartCause,
        ) {
            // 每轮事件循环推进一次全局帧（多窗口共享；`RedrawRequested` 只做本窗口绘制）。
            self.advanced = false;
            // 定点唤醒到点：驱动一帧（光标翻转 / 轮播切页）。
            if matches!(cause, winit::event::StartCause::ResumeTimeReached { .. }) {
                request_redraw_all();
            }
        }

        fn about_to_wait(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
            use winit::event_loop::ControlFlow;
            self.drain_requests(event_loop);
            // 显式续帧请求（自定义帧驱动 `request_anim_frames`）：没有具体归属根时
            // 让所有窗口各走一帧（各自的 settled 快路径会立即跳过绘制）。
            if compose::animation::animations_requested() {
                request_redraw_all();
            }
            // 统一清除：`draw_frame` 用的是非破坏读取，这里才是「读取即清除」的唯一消费者。
            compose::animation::clear_anim_frames_request();
            // 组合期/帧驱动登记的「稍后再来一帧」（读取即清除）。
            if let Some(delay) = compose::animation::take_wake_delay() {
                let t = Instant::now() + Duration::from_secs_f32(delay.max(0.0));
                self.next_wake = Some(match self.next_wake {
                    Some(cur) if cur <= t => cur,
                    _ => t,
                });
            }
            match self.next_wake {
                Some(t) if Instant::now() >= t => {
                    self.next_wake = None;
                    request_redraw_all();
                    event_loop.set_control_flow(ControlFlow::Wait);
                }
                Some(t) => event_loop.set_control_flow(ControlFlow::WaitUntil(t)),
                // 无动画、无定点唤醒：真正休眠（不再为了「聚焦输入框」无条件重绘）。
                None => event_loop.set_control_flow(ControlFlow::Wait),
            }
        }
    }

    /// 若按下点落在窗口外缘 `resize_border` 内，直接发起 OS 缩放拖拽并返回 true
    /// （跳过本地 UI 命中）；不在边缘或平台不支持则返回 false。指针与内尺寸均为
    /// 物理像素，边框厚度按逻辑像素给出，需乘 scale_factor 换算。
    fn try_edge_resize(slot: &mut WindowSlot, mx: f32, my: f32) -> bool {
        let b = slot.resize_border;
        if b <= 0.0 {
            return false;
        }
        let (sw, sh) = (slot.size.0 as f32, slot.size.1 as f32);
        if sw <= 0.0 || sh <= 0.0 {
            return false;
        }
        let band = b * slot.window.scale_factor() as f32;
        let left = mx <= band;
        let right = mx >= sw - band;
        let top = my <= band;
        let bottom = my >= sh - band;
        use winit::window::ResizeDirection as RD;
        let dir = if top && left {
            RD::NorthWest
        } else if top && right {
            RD::NorthEast
        } else if bottom && left {
            RD::SouthWest
        } else if bottom && right {
            RD::SouthEast
        } else if left {
            RD::West
        } else if right {
            RD::East
        } else if top {
            RD::North
        } else if bottom {
            RD::South
        } else {
            return false;
        };
        slot.window.drag_resize_window(dir).is_ok()
    }

    /// 中性光标 → winit 光标形状。
    fn map_cursor(c: compose::cursor::Cursor) -> winit::window::CursorIcon {
        use compose::cursor::Cursor as C;
        use winit::window::CursorIcon as I;
        match c {
            C::Default => I::Default,
            C::Pointer => I::Pointer,
            C::Text => I::Text,
            C::Move => I::Move,
            C::Grabbing => I::Grabbing,
            C::ResizeEw => I::EwResize,
            C::ResizeNs => I::NsResize,
            C::ResizeNwse => I::NwseResize,
            C::ResizeNesw => I::NeswResize,
            C::NotAllowed => I::NotAllowed,
        }
    }

    /// 带窗口配置的宿主入口（桌面 / Web）——创建主窗口。
    pub fn run_app_with(config: WindowConfig, app: impl App + 'static) {
        MAIN_WINDOW.with(|m| *m.borrow_mut() = Some((config, Box::new(app))));
        let event_loop =
            winit::event_loop::EventLoop::<()>::new().expect("event loop");
        let proxy = event_loop.create_proxy();
        PROXY.with(|p| *p.borrow_mut() = Some(proxy.clone()));
        // 跨线程唤醒：后台线程 post_to_main 后经此代理泵醒事件循环。
        compose::runtime::set_wake_hook(move || {
            let _ = proxy.send_event(());
        });

        // 桌面入口：阻塞至所有窗口关闭。
        #[cfg(not(target_arch = "wasm32"))]
        {
            let mut handler = Handler::new();
            event_loop.run_app(&mut handler).expect("run_app");
            shutdown();
        }
        // Web 入口：`spawn_app` 非阻塞（main 立即返回，浏览器 rAF 保活）。
        #[cfg(target_arch = "wasm32")]
        {
            use winit::platform::web::EventLoopExtWebSys;
            event_loop.spawn_app(Handler::new());
        }
    }

    /// 默认窗口配置的宿主入口。
    pub fn run_app(app: impl App + 'static) {
        run_app_with(WindowConfig::default(), app);
    }
}

// 桌面 / Web 宿主入口（Android 走 android-activity，iOS / OHOS 走宿主驱动 C ABI）。
#[cfg(all(
    not(target_os = "android"),
    not(target_env = "ohos"),
    not(target_os = "ios")
))]
pub use winit_host::{
    close_window, current_window, modifier_state, on_maximized_changed, open_window, run_app,
    run_app_with, set_fullscreen, shutdown,
    set_maximized, set_minimized, start_window_drag, start_window_resize, window_count,
    ResizeEdge, WindowConfig, WindowHandle,
};
#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_env = "ohos"),
    not(target_os = "ios")
))]
pub use winit_host::open_modal_window;
