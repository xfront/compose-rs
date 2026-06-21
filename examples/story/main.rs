//! rustmp story：整窗 VS2022 停靠工作区示例。
//!
//! 结构对齐 `compose-rs/examples/story`：一棵停靠树 = 整个窗口，左侧「解决方案资源管理器」
//! 侧栏分组导航，中间「文档」面板渲染选中页，外围工具箱 / 输出 / 错误列表 / 属性面板，
//! 顶部标题栏 / 菜单栏 / 外观 ribbon，底部状态栏。
//!
//! 交互总机制（已下沉 rustmp）：控件点击经 `common::onClick*` 用 runtime `registerHit`
//! 自登记，业务动作闭包投递 `postAppAction`；事件路由骨架与领域组件由 desktop 的
//! `WindowEventComponent` 统一派发（`ShellComponent`）。本文件不再持有命中表 / dispatch。
//! 停靠树 chrome（标签 / 分割条 / 右键菜单）由 `DockState` 内置路由处理，与内容区命中互不冲突。
//!
//! 快捷键：数字 `1`–`9`/`0` 切前 10 页 · `N` 新窗口 · `M` 模态 · `Esc` 关菜单 / 退模态 / 取消拖拽；
//! Nav 页内 `D` 推详情、`A` 推对话框。

// 对外 API 采用 Java 命名：方法 lowerCamelCase、组合函数 PascalCase（与三库 crate 顶部一致）。
#![allow(non_snake_case)]


use examples::common::*;
use examples::pages::PAGE_COUNT;
use examples::prelude::*;
use examples::story_app::{
    StoryAppConfig, StoryRoot, StoryWindowTheme, createApp,
};

use examples::story_i18n::tr;
use examples::story_mvi::{
    MODAL_CLOSE_BUTTON, StoryEffect, StoryState, intentFromKeyWithContext, modalCloseAt, reduce,
};
use rustmp::extra::PointerButton;
use winit::keyboard::Key;

/// 附加（非模态）窗口内容：静态说明，无交互登记。
#[composable]
fn ExtraWindowPage() {
    fillRect(0.0, 0.0, 460.0, 300.0, currentColorScheme().surfaceContainerLowest);
    drawText(&tr("Second system window"), 28.0, 44.0, 22.0, currentColorScheme().onSurface);
    drawText(&tr("Shares one ComposeContext + runtime with the main window."), 28.0, 90.0, 15.0, currentColorScheme().onSurfaceVariant);
    drawText(&tr("Non-modal: the parent window keeps receiving input."), 28.0, 122.0, 14.0, currentColorScheme().onSurfaceVariant);
}

/// 模态对话框窗口内容：关闭按钮命中经 `modalCloseAt` 固定矩形（跨窗口共享登记表会串，故不用 onClick）。
#[composable]
fn ModalDialogPage(closeHovered: MutableState<bool>, closePressed: MutableState<bool>) {
    let hovered = composer.read(closeHovered);
    let pressed = composer.read(closePressed);
    let scheme = currentColorScheme();
    fillRect(0.0, 0.0, 460.0, 280.0, scheme.surfaceContainerLowest);
    drawText(&tr("Modal dialog (system window)"), 28.0, 44.0, 22.0, scheme.onSurface);
    drawText(&tr("The parent window is blocked while this window is open."), 28.0, 88.0, 15.0, scheme.onSurfaceVariant);
    drawText(&tr("Press Esc or click Close."), 28.0, 122.0, 14.0, scheme.onSurfaceVariant);
    FilledButton(
        MODAL_CLOSE_BUTTON.x,
        MODAL_CLOSE_BUTTON.y,
        MODAL_CLOSE_BUTTON.width,
        MODAL_CLOSE_BUTTON.height,
        tr(MODAL_CLOSE_BUTTON.label),
        true,
        pointerInteraction(hovered, pressed),
        Modifier::default(),
    );
}

/// 与 examples lib 的 AppRoot 共用同一句柄；桌面入口只负责原生多窗口。
pub use examples::App;

// ══════════════════════════ 副作用（打开 / 关闭窗口）══════════════════════════

fn openExtra(app: &mut DesktopApp, ctx: &App, source: WindowId) {
    let dockState = ctx.dockSession().map(|s| s.state);
    let parent = app.getState(ctx.mainWindow).unwrap_or(source);
    let themeApp = ctx.clone();
    app.openWindow(
        WindowConfig::dialog("rustmp story — extra window", parent).size(460, 300),
        move || {
            let themeApp = themeApp.clone();
            let dockState = dockState.clone();
            Compose! {
                StoryWindowTheme(themeApp, dockState, || {
                    ExtraWindowPage();
                });
            }
        },
    );
}

fn openModal(app: &mut DesktopApp, ctx: &App, source: WindowId) {
    let dockState = ctx.dockSession().map(|s| s.state);
    if app.hasModal() {
        return;
    }
    let Some(parent) = app.getState(ctx.mainWindow) else {
        return;
    };
    let hovered = ctx.modalCloseHovered;
    let pressed = ctx.modalClosePressed;
    let themeApp = ctx.clone();
    let id = app.openWindow(
        WindowConfig::modal("rustmp story — modal dialog", parent).size(460, 280),
        move || {
            let themeApp = themeApp.clone();
            let dockState = dockState.clone();
            Compose! {
                StoryWindowTheme(themeApp, dockState, move || {
                    ModalDialogPage(hovered, pressed);
                });
            }
        },
    );
    app.registerEventComponent(id, Box::new(ShellComponent::new(ctx.clone())));
    app.setState(ctx.modalWindow, Some(id));
    app.setState(ctx.modalCloseHovered, false);
    app.setState(ctx.modalClosePressed, false);
    let _ = source;
}

fn closeModal(app: &mut DesktopApp, ctx: &App) {
    if let Some(id) = app.getState(ctx.modalWindow) {
        app.closeWindow(id);
        app.setState(ctx.modalWindow, None);
    }
    app.setState(ctx.modalCloseHovered, false);
    app.setState(ctx.modalClosePressed, false);
}

fn closeMain(app: &mut DesktopApp, ctx: &App) {
    if let Some(id) = app.getState(ctx.mainWindow) {
        app.closeWindow(id);
    }
}

/// 向导航栈追加目的地：经 `app.context` 写状态（触发定向重组），不直接调 `set` 绕过宿主。
fn navPush(app: &mut DesktopApp, stack: NavBackStack<Route>, route: Route) {
    let mut entries = app.getState(stack.state());
    entries.push(route);
    app.setState(stack.state(), entries);
}

// ══════════════════════════ 点击 / 菜单 dispatch ══════════════════════════

fn hostSetLocale(ctx: &App, _source: WindowId) {
    if let Some(session) = ctx.dockSession() {
        session.applyLocale();
    }
}


/// 执行菜单项动作（`menu`: 0 File / 1 View / 2 Theme / 3 Help）。
fn runMenuAction(menu: u8, item: usize, app: &mut DesktopApp, ctx: &App, source: WindowId) {
    match menu {
        0 => match item {
            0 => openExtra(app, ctx, source),
            1 => openModal(app, ctx, source),
            2 => closeMain(app, ctx),
            _ => {}
        },
        // View：前 PAGE_COUNT 项切页，末项「重置窗口布局」。
        1 => {
            if item < PAGE_COUNT {
                app.setState(ctx.env.page, item);
            } else if let Some(session) = ctx.dockSession() {
                let dock = session.state.clone();
                let nids = dock.nodeIds();
                dock.reset(ideDefaultTree(&nids, session.ids));
            }
        }
        2 => {
            if item < THEME_PRESETS.len() {
                app.setState(ctx.env.palette, item);
            } else if item == THEME_PRESETS.len() {
                app.setState(ctx.env.dark, false);
            } else if item == THEME_PRESETS.len() + 1 {
                app.setState(ctx.env.dark, true);
            } else if item == THEME_PRESETS.len() + 2 {
                let _ = toggleLiquidGlass();
            }
        }
        _ => {} // Help: 预留。
    }
}

/// 上/下方向键：在侧栏展示顺序里切换选中页，并把选中项滚动进视口。
fn sidebarStep(app: &mut DesktopApp, ctx: &App, delta: i32) {
    let order = sidebarOrder();
    if order.is_empty() {
        return;
    }
    let cur = app.getState(ctx.env.page);
    let pos = order.iter().position(|&i| i == cur).unwrap_or(0);
    let next = (pos as i32 + delta).clamp(0, order.len() as i32 - 1) as usize;
    app.setState(ctx.env.page, order[next]);
    app.setState(ctx.openMenu, -1);
    // 侧栏跟随滚动由 SidebarContent 组合期的 LaunchedEffect(current) 完成。
}

// ══════════════════════════ 窗口事件组件 ══════════════════════════

/// 主窗口 / 模态窗口的领域事件组件。事件路由骨架由 desktop 提供
/// （`WindowEventComponent`），这里只处理 story 特有逻辑：停靠 / 视频 / 导航
/// 引擎转发、模态关闭按钮、全局快捷键、尺寸回写。
/// 点击 / 拖拽 / 滚轮已由控件经 runtime `registerHit` / `registerPointer` /
/// `registerWheel` 自登记（含 Scrollbar 控件），组件不再做命中分发。
struct ShellComponent {
    ctx: App,
}

impl ShellComponent {
    fn new(ctx: App) -> Self {
        Self { ctx }
    }

    fn flags(&self, app: &DesktopApp, id: WindowId) -> (bool, bool, bool, bool) {
        let is_main = app.getState(self.ctx.mainWindow) == Some(id);
        let is_modal = app.getState(self.ctx.modalWindow) == Some(id);
        let page = app.getState(self.ctx.env.page);
        (is_main, is_modal, is_main && page == self.ctx.videoPage, is_main && page == self.ctx.navPage)
    }
}

impl WindowEventComponent for ShellComponent {
    fn onResize(&mut self, app: &mut DesktopApp, id: WindowId, width: f32, height: f32) {
        let (is_main, _, _, _) = self.flags(app, id);
        if is_main {
            let size = (width, height);
            if app.getState(self.ctx.env.windowSize) != size {
                app.setState(self.ctx.env.windowSize, size);
            }
        }
    }

    fn onKeyboard(
        &mut self,
        app: &mut DesktopApp,
        id: WindowId,
        key: &Key<&str>,
        interactionConsumed: bool,
    ) -> bool {
        let (is_main, _, _, nav_visible) = self.flags(app, id);
        // 控件键盘处理器已由宿主优先派发（OTP / 输入框等）；未被消费才走全局快捷键。
        if !interactionConsumed {
            handleKey(key.clone(), app, &self.ctx, id, is_main, nav_visible);
            return true;
        }
        false
    }

    fn onCursorMoved(&mut self, app: &mut DesktopApp, id: WindowId, x: f64, y: f64) {
        let (is_main, is_modal, video_visible, nav_visible) = self.flags(app, id);
        let (xf, yf) = (x as f32, y as f32);
        if is_main {
            if let Some(session) = self.ctx.dockSession() {
                session.state.pointerMove(xf, yf);
            }
            // 滚动条拖拽由 Scrollbar 控件自登记 pointerInput 处理；这里只转发引擎指针。
            if video_visible {
                self.ctx.env.video.pointerMove(xf, yf);
            } else if nav_visible {
                self.ctx.env.nav.pointerMove(xf, yf);
            }
        } else if is_modal {
            let hit = modalCloseAt(x, y);
            if app.getState(self.ctx.modalCloseHovered) != hit {
                app.setState(self.ctx.modalCloseHovered, hit);
            }
        }
    }

    fn onPointerDown(
        &mut self,
        app: &mut DesktopApp,
        id: WindowId,
        button: ComponentButton,
        x: f32,
        y: f32,
    ) {
        let (is_main, is_modal, video_visible, nav_visible) = self.flags(app, id);
        if is_main {
            let pb = componentButtonToPointer(button);
            // 滚动条拖拽 / 跳段由 Scrollbar 控件自登记 pointerInput 处理。
            if let (Some(pb), Some(session)) = (pb, self.ctx.dockSession()) {
                session.state.pointerDown(pb, x, y);
            }
            if button.isPrimary() {
                if video_visible {
                    self.ctx.env.video.pointerDown(PointerButton::Left, x, y);
                } else if nav_visible {
                    self.ctx.env.nav.pointerDown(PointerButton::Left, x, y);
                }
            }
        } else if is_modal {
            app.setState(self.ctx.modalClosePressed, modalCloseAt(x as f64, y as f64));
        }
    }

    fn onPointerUp(
        &mut self,
        app: &mut DesktopApp,
        id: WindowId,
        button: ComponentButton,
        _x: f32,
        _y: f32,
    ) {
        let (is_main, is_modal, video_visible, nav_visible) = self.flags(app, id);
        if is_main {
            if let (Some(pb), Some(session)) =
                (componentButtonToPointer(button), self.ctx.dockSession())
            {
                session.state.pointerUp(pb, _x, _y);
            }
            if button.isPrimary() {
                if video_visible {
                    self.ctx.env.video.pointerUp(PointerButton::Left, _x, _y);
                } else if nav_visible {
                    self.ctx.env.nav.pointerUp(PointerButton::Left, _x, _y);
                }
            }
        } else if is_modal {
            let pressed = app.getState(self.ctx.modalClosePressed);
            let hovered = app.getState(self.ctx.modalCloseHovered);
            app.setState(self.ctx.modalClosePressed, false);
            if pressed && hovered {
                closeModal(app, &self.ctx);
            }
        }
    }

    fn onFocusLost(&mut self, _app: &mut DesktopApp, id: WindowId) {
        let (is_main, _, _, _) = self.flags(_app, id);
        if is_main {
            if let Some(session) = self.ctx.dockSession() {
                session.state.cancelDrag();
            }
            self.ctx.env.video.cancelPointer();
            self.ctx.env.nav.cancelPointer();
        }
    }

    fn onCloseRequested(&mut self, _app: &mut DesktopApp, id: WindowId) {
        let (is_main, _, _, _) = self.flags(_app, id);
        if is_main {
            self.ctx.env.video.controller().dispose();
        }
    }
}

fn componentButtonToPointer(button: ComponentButton) -> Option<PointerButton> {
    match button {
        ComponentButton::Primary => Some(PointerButton::Left),
        ComponentButton::Secondary => Some(PointerButton::Right),
        ComponentButton::Other => None,
    }
}

/// 键盘入口：Intent → `reduce` → 状态补丁 + 副作用，严格走 MVI 单向数据流。
/// 控件级按键（如 OTP 输入）由宿主优先派发给控件处理器消费，未被消费才到这里。
fn handleKey(
    key: Key<&str>,
    app: &mut DesktopApp,
    ctx: &App,
    source: WindowId,
    is_main: bool,
    nav_visible: bool,
) {
    let intent = intentFromKeyWithContext(
        &key,
        rustmp::desktop::winit::event::ElementState::Pressed,
        nav_visible,
    );
    let state = StoryState::new(
        app.getState(ctx.env.page) as u32,
        app.getState(ctx.openMenu),
        app.getState(ctx.modalWindow).is_some(),
        is_main,
        nav_visible,
    );
    let (next, effect) = reduce(state, intent);

    if (next.page as usize) < PAGE_COUNT {
        app.setState(ctx.env.page, next.page as usize);
    }
    app.setState(ctx.openMenu, next.openMenu);

    match effect {
        StoryEffect::None | StoryEffect::DismissMenu => {}
        StoryEffect::OpenExtraWindow => openExtra(app, ctx, source),
        StoryEffect::OpenModalDialog => openModal(app, ctx, source),
        StoryEffect::CloseModalDialog => closeModal(app, ctx),
        StoryEffect::NavigateBack => {
            let _ = dispatch_back();
        }
        StoryEffect::DockEscape if is_main => {
            if let Some(session) = ctx.dockSession() {
                session.state.keyEscape();
            }
        }
        StoryEffect::DockEscape => {}
        StoryEffect::MoveSelection(delta) if is_main => sidebarStep(app, ctx, delta),
        StoryEffect::MoveSelection(_) => {}
        StoryEffect::PushDetail(_) if nav_visible => {
            let n = app.getState(ctx.navCounter) + 1;
            app.setState(ctx.navCounter, n);
            navPush(app, ctx.env.navStack, Route::Detail(n));
        }
        StoryEffect::PushDetail(_) => {}
        StoryEffect::PushAlertDialog if nav_visible => {
            navPush(app, ctx.env.navStack, Route::AlertDialog);
        }
        StoryEffect::PushAlertDialog => {}
    }
}

// ══════════════════════════ main ══════════════════════════

fn main() {
    // DesktopApp::new 会重置 thread-local 状态 arena，故 createApp 须在其后调用。
    let mut app = DesktopApp::new();
    // 状态 / 引擎句柄由平台无关层统一创建，desktop 只给主题与窗口尺寸差异。
    let ctx = createApp(StoryAppConfig { dark: true, windowSize: (WINDOW_W, WINDOW_H) });
    // 组合期登记的动作闭包需要捕获 App 句柄，注入 runtime 扩展槽。
    setAppContext(ctx.clone());
    setDesktopHostActions(DesktopHostActions {
        openExtra,
        openModal,
        closeMain,
        setLocale: hostSetLocale,
        runMenu: runMenuAction,
    });

    // 事件路由骨架已下沉 desktop：窗口不再传 `window_handler`，
    // 只注册领域事件组件；点击命中由控件经 runtime registerHit 自登记。
    let main_window = app.openWindow(
        WindowConfig::new("rustmp story").size(WINDOW_W as u32, WINDOW_H as u32).undecorated(),
        {
            let rootApp = ctx.clone();
            move || {
                let rootApp = rootApp.clone();
                Compose! {
                    StoryRoot(rootApp);
                }
            }
        },
    );
    app.registerEventComponent(main_window, Box::new(ShellComponent::new(ctx.clone())));
    app.setState(ctx.mainWindow, Some(main_window));

    // 无头环境自测开关：直接预开附加 / 模态窗口。
    if std::env::var("RUSTMP_STORY_EXTRA").is_ok() {
        openExtra(&mut app, &ctx, main_window);
    }
    if std::env::var("RUSTMP_STORY_MODAL").is_ok() {
        openModal(&mut app, &ctx, main_window);
    }

    let event_loop = EventLoop::new().expect("failed to create event loop");
    // 系统托盘：左键打开 / 恢复主窗口，右键菜单支持显示、隐藏与退出。
    // 无托盘环境（如容器 / 无桌面会话）只打印告警，主窗口仍可启动。
    match TrayHandle::new(event_loop.create_proxy(), TrayConfig::default()) {
        Ok(tray) => app.setTray(tray, main_window),
        Err(err) => eprintln!("system tray unavailable: {err}"),
    }
    app.run(event_loop);
}
