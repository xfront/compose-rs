//! story 外壳共享层：几何常量、导航目的地、页面上下文、点击登记与绘制小工具。
//!
//! 交互已下沉 rustmp：控件点击经 KMP 风格 `EventModifier::click` / `pointerInput`
//! 在组合期 `applyTo` 目标矩形自登记，需要宿主副作用的动作投递 `postAppAction`；
//! 事件骨架由 desktop 的 `WindowEventComponent` 统一派发。这里只保留：
//! * 点击登记辅助（`onClick*` / `onDragWindow`）与滚动条几何 thread_local；
//! * 绘制小工具（矩形 / 文本 / 色板圆点）经 `currentComposer()` 发射 `DrawCmd`。

use crate::prelude::*;
use rustmp::material3::estimateTextWidth;

// ══════════════════════════ 窗口 / 外壳几何常量 ══════════════════════════

pub const WINDOW_W: f32 = 1080.0;
pub const WINDOW_H: f32 = 760.0;
pub const TITLE_H: f32 = 48.0;
pub const MENU_H: f32 = 34.0;
/// Office 风格功能区：Tab 条 + 大/小按钮主体。
pub const RIBBON_H: f32 = RIBBON_TAB_H + RIBBON_BODY_H;
pub const STATUS_H: f32 = 26.0;

/// 顶部三条工具栏合计高度（= 停靠区起始 y）。
pub const CHROME_H: f32 = TITLE_H + MENU_H + RIBBON_H;
/// 停靠区矩形（工作区，两侧各留 10px 内边距）。
pub const DOCK_X: f32 = 10.0;
pub const DOCK_Y: f32 = CHROME_H + 8.0;
#[cfg(test)]
pub const DOCK_W: f32 = WINDOW_W - 20.0;
#[cfg(test)]
pub const DOCK_H: f32 = WINDOW_H - CHROME_H - STATUS_H - 16.0;

/// 按实际窗口尺寸计算外壳布局；窗口 resize 后所有 chrome 与停靠区同步伸缩。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShellLayout {
    pub width: f32,
    pub height: f32,
    pub dockX: f32,
    pub dockY: f32,
    pub dockW: f32,
    pub dockH: f32,
}

/// Ribbon 折叠时顶栏高度随之收缩，停靠区上移并增高。
pub fn chromeHeight(collapsed: bool) -> f32 {
    TITLE_H + MENU_H + if collapsed { RIBBON_TAB_H } else { RIBBON_H }
}

pub fn shellLayout(width: f32, height: f32, collapsed: bool) -> ShellLayout {
    let width = width.max(320.0);
    let chrome = chromeHeight(collapsed);
    let height = height.max(chrome + STATUS_H + 80.0);
    ShellLayout {
        width,
        height,
        dockX: DOCK_X,
        dockY: DOCK_Y - CHROME_H + chrome,
        dockW: (width - DOCK_X * 2.0).max(1.0),
        dockH: (height - chrome - STATUS_H - 16.0).max(1.0),
    }
}

// ══════════════════════════ 组合帧入口 ══════════════════════════

/// 当前帧内容底边测量值（组合期累加、同帧读取），挂在 runtime 扩展槽，非 story thread_local。
#[derive(Default)]
struct ContentMeasure(std::cell::Cell<f32>);

fn contentMeasure() -> std::rc::Rc<std::cell::RefCell<ContentMeasure>> {
    rustmp::runtime::runtime::extension::<ContentMeasure>()
}

/// 每趟组合开头调用（在 `Shell` 顶层）：清零本帧内容测量。
/// 滚动几何已下沉到 `ScrollState`，点击命中由 runtime `registerHit` 承载。
pub fn beginFrame() {
    contentMeasure().borrow().0.set(0.0);
}

/// 应用上下文句柄：组合期的点击闭包投递业务动作时需要 `App`（含引擎句柄 / 窗口状态）。
/// 挂在 runtime 扩展槽（非新增 thread_local），由 main 启动时注入。
fn appContextSlot() -> std::rc::Rc<std::cell::RefCell<Option<crate::App>>> {
    rustmp::runtime::runtime::extension::<Option<crate::App>>()
}

/// main 启动时注入应用上下文（供组合期登记的动作闭包捕获）。
pub fn setAppContext(app: crate::App) {
    *appContextSlot().borrow_mut() = Some(app);
}

/// 取应用上下文快照（`App` 为 Clone，句柄共享底层状态）。
/// 未注入（如纯渲染单测）时返回 `None`，业务动作静默跳过而不 panic。
pub fn appContext() -> Option<crate::App> {
    appContextSlot().borrow().as_ref().cloned()
}

#[cfg(any(
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_env = "ohos"
))]
#[derive(Clone, Copy)]
pub struct DesktopApp;

#[cfg(any(
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_env = "ohos"
))]
impl DesktopApp {
    pub fn setState<T: Clone + 'static>(&self, _state: MutableState<T>, _value: T) {}
    pub fn invalidateAllWindows(&self) {}
    pub fn minimizeWindow(&self, _window: WindowId) {}
    pub fn toggleMaximizeWindow(&self, _window: WindowId) -> bool {
        false
    }
    pub fn closeWindow(&self, _window: WindowId) {}
}

/// desktop 宿主动作钩子：只承载无法用纯状态表达的多窗口 / 原生窗口操作。
#[derive(Clone, Copy)]
pub struct DesktopHostActions {
    pub openExtra: fn(&mut DesktopApp, &crate::App, WindowId),
    pub openModal: fn(&mut DesktopApp, &crate::App, WindowId),
    pub closeMain: fn(&mut DesktopApp, &crate::App),
    pub setLocale: fn(&crate::App, WindowId),
    pub runMenu: fn(u8, usize, &mut DesktopApp, &crate::App, WindowId),
}

/// desktop 入口把真实窗口动作钩子注入 App 状态；移动/Web 没有原生窗口，故不提供。
pub fn setDesktopHostActions(actions: DesktopHostActions) {
    if let Some(app) = appContext() {
        app.hostActions.set(Some(actions));
    }
}

/// story 的点击语义动作：调用方用 `Modifier::new().click(...)` 传给控件，
/// 由控件内部落地事件，不再经过 `(矩形, Click)` 描述表 / 命中后二段分派。
pub struct StoryActions;

impl StoryActions {
    pub fn bump(state: MutableState<u32>) {
        state.set(state.get().wrapping_add(1));
    }

    pub fn setBool(state: MutableState<bool>, value: bool) {
        state.set(value);
    }

    pub fn setUsize(state: MutableState<usize>, value: usize) {
        state.set(value);
    }

    pub fn selectPage(index: usize) {
        if let Some(ctx) = appContext() {
            ctx.env.page.set(index);
            ctx.openMenu.set(-1);
        }
    }

    pub fn menuAction(menu: u8, item: usize) {
        if item == usize::MAX {
            if let Some(ctx) = appContext() {
                let current = ctx.openMenu.get();
                let want = menu as i8;
                ctx.openMenu.set(if current == want { -1 } else { want });
            }
            return;
        }
        Self::host(move |app, ctx, window| {
            if let Some(actions) = ctx.hostActions.get() {
                (actions.runMenu)(menu, item, app, ctx, window);
            }
            // 选中任意菜单项后关闭下拉菜单。
            app.setState(ctx.openMenu, -1);
            app.invalidateAllWindows();
        });
    }

    pub fn mode(dark: bool) {
        Self::host(move |app, ctx, _| {
            app.setState(ctx.env.dark, dark);
            app.setState(ctx.openMenu, -1);
            app.invalidateAllWindows();
        });
    }

    pub fn setPalette(state: MutableState<usize>, value: usize) {
        Self::host(move |app, ctx, _| {
            app.setState(state, value);
            app.setState(ctx.openMenu, -1);
            app.invalidateAllWindows();
        });
    }

    pub fn toggleGlass() {
        Self::host(|app, ctx, _| {
            rustmp::material3::toggleLiquidGlass();
            app.setState(ctx.openMenu, -1);
            app.invalidateAllWindows();
        });
    }

    pub fn setLocale(locale: rustmp::prelude::Locale) {
        Self::host(move |app, ctx, window| {
            rustmp::runtime::prelude::setLocale(locale);
            if let Some(actions) = ctx.hostActions.get() {
                (actions.setLocale)(ctx, window);
            }
            app.setState(ctx.openMenu, -1);
            app.invalidateAllWindows();
        });
    }

    pub fn minimizeWindow() {
        Self::host(|app, _, window| {
            app.minimizeWindow(window);
        });
    }

    pub fn toggleMaximizeWindow() {
        Self::host(|app, ctx, window| {
            let next = app.toggleMaximizeWindow(window);
            app.setState(ctx.maximized, next);
        });
    }

    pub fn closeWindow() {
        Self::host(|app, ctx, _| {
            if let Some(actions) = ctx.hostActions.get() {
                (actions.closeMain)(app, ctx);
            }
        });
    }

    pub fn openExtra() {
        Self::host(|app, ctx, window| {
            if let Some(actions) = ctx.hostActions.get() {
                (actions.openExtra)(app, ctx, window);
            }
        });
    }

    pub fn openModal() {
        Self::host(|app, ctx, window| {
            if let Some(actions) = ctx.hostActions.get() {
                (actions.openModal)(app, ctx, window);
            }
        });
    }

    #[cfg(not(any(
        target_arch = "wasm32",
        target_os = "android",
        target_os = "ios",
        target_env = "ohos"
    )))]
    fn host(body: impl Fn(&mut DesktopApp, &crate::App, WindowId) + 'static) {
        if let Some(ctx) = appContext() {
            postAppAction(move |app, window| body(app, &ctx, window));
        }
    }

    #[cfg(any(
        target_arch = "wasm32",
        target_os = "android",
        target_os = "ios",
        target_env = "ohos"
    ))]
    fn host(_body: impl Fn(&mut DesktopApp, &crate::App, WindowId) + 'static) {}
}

/// 标题栏空白区：单击启动原生窗口拖拽；双击（300ms 内同位置二次按下）切换最大化/还原。
pub fn onDragWindow(x: f32, y: f32, width: f32, height: f32) {
    // 双击检测状态： remember 挂在 Shell 的 restart group，跨重组存活。
    let lastClick = remember(|| mutableStateOf(None::<(std::time::Instant, (f32, f32))>));
    let modifier = EventModifier::pointerInput(0, move |event| {
        #[cfg(not(any(
            target_arch = "wasm32",
            target_os = "android",
            target_os = "ios",
            target_env = "ohos"
        )))]
        use rustmp::runtime::prelude::PointerPhase;
        #[cfg(not(any(
            target_arch = "wasm32",
            target_os = "android",
            target_os = "ios",
            target_env = "ohos"
        )))]
        if event.phase == PointerPhase::Down {
            const DOUBLE_CLICK_MS: u128 = 300;
            const DOUBLE_CLICK_SLOP: f32 = 8.0;
            let now = std::time::Instant::now();
            let isDouble = lastClick
                .get()
                .map(|(t, (lx, ly))| {
                    t.elapsed().as_millis() < DOUBLE_CLICK_MS
                        && (event.x - lx).hypot(event.y - ly) <= DOUBLE_CLICK_SLOP
                })
                .unwrap_or(false);
            lastClick.set(if isDouble { None } else { Some((now, (event.x, event.y))) });
            if isDouble {
                if let Some(ctx) = appContext() {
                    postAppAction(move |app, window| {
                        let next = app.toggleMaximizeWindow(window);
                        app.setState(ctx.maximized, next);
                    });
                }
            } else {
                postAppAction(|app, window| {
                    app.startWindowDrag(window);
                });
            }
        }
        #[cfg(any(
            target_arch = "wasm32",
            target_os = "android",
            target_os = "ios",
            target_env = "ohos"
        ))]
        let _ = event;
        false
    });
    let composer = currentComposer();
    modifier.applyTo(&composer, x, y, width, height);
}

// ══════════════════════════ 导航目的地（nav3 平台页）══════════════════════════

/// 导航目的地（nav3 的 `NavKey`）：首页 / 详情（带 id）/ 内联对话框。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Route {
    Home,
    Detail(u32),
    AlertDialog,
}

// ══════════════════════════ 页面上下文 ══════════════════════════

/// 传给各页渲染函数的共享上下文：只保留**应用级**状态（组合外事件期也要读写的）。
///
/// 各页控件的展示 / 交互态已下沉到对应 `#[composable]` 页函数内用 `remember` 记忆
/// （独立 restart group 保证槽位不串位）；此处仅留跨组合共享的句柄。
#[derive(Clone)]
pub struct PageEnv {
    pub page: MutableState<usize>,
    /// 主窗口实际像素尺寸；由 `Resized` 事件写回，驱动自适应布局。
    pub windowSize: MutableState<(f32, f32)>,
    pub dark: MutableState<bool>,
    /// 命名预设色板下标（`THEME_PRESETS`）。
    pub palette: MutableState<usize>,
    /// 纯反馈控件的点击计数（状态栏显示）。
    pub actionCount: MutableState<u32>,
    pub video: VideoUi,
    pub nav: NavUi,
    pub navStack: NavBackStack<Route>,
}

// ══════════════════════════ VS2022 默认停靠树 ══════════════════════════

/// 外壳六个停靠面板的 id（注册后传入 [`ideDefaultTree`]）。
#[derive(Clone, Copy)]
pub struct ShellDockIds {
    pub sidebar: PanelId,
    pub toolbox: PanelId,
    pub documents: PanelId,
    pub output: PanelId,
    pub errors: PanelId,
    pub properties: PanelId,
}

/// 组合期由 `rememberStoryDockState` 记住并注入应用状态的停靠句柄与面板 id 表。
///
/// `DockState` 已含已注册面板与布局位置/比例等全部状态；事件期（窗口事件组件 /
/// 菜单动作）通过 `App.dockSession` 这个 ordinary state 读取同一份句柄，组合外
/// 不再重复装配停靠会话。
#[derive(Clone)]
pub struct DockSession {
    pub state: DockState,
    pub ids: ShellDockIds,
}

impl DockSession {
    /// 面板标签跟随语言切换；内容闭包与布局状态不变。
    pub fn applyLocale(&self) {
        use crate::story_i18n::tr;
        let dock = &self.state;
        let i = self.ids;
        dock.setPanelTitle(i.sidebar, &tr("解决方案资源管理器"));
        dock.setPanelTitle(i.toolbox, &tr("工具箱"));
        dock.setPanelTitle(i.documents, &tr("文档"));
        dock.setPanelTitle(i.output, &tr("输出"));
        dock.setPanelTitle(i.errors, &tr("错误列表"));
        dock.setPanelTitle(i.properties, &tr("属性"));
    }
}

/// VS2022 默认工作区：左（侧栏 / 工具箱）｜中（文档 上 / 输出·错误列表 下）｜右（属性）。
pub fn ideDefaultTree(nids: &NodeIdGenerator, i: ShellDockIds) -> DockNode {
    DockNode::split(
        nids,
        SplitOrientation::Horizontal,
        0.22,
        DockNode::tabs(nids, &[i.sidebar, i.toolbox]),
        DockNode::split(
            nids,
            SplitOrientation::Horizontal,
            0.78,
            DockNode::split(
                nids,
                SplitOrientation::Vertical,
                0.72,
                DockNode::tabs(nids, &[i.documents]),
                DockNode::tabs(nids, &[i.output, i.errors]),
            ),
            DockNode::tabs(nids, &[i.properties]),
        ),
    )
}

// ══════════════════════════ 绘制小工具 ══════════════════════════

/// 发射一个实心矩形。
pub fn fillRect(x: f32, y: f32, width: f32, height: f32, color: Color) {
    currentComposer().draw(DrawCmd::Rect { x, y, width, height, color });
}

/// 发射一个圆角矩形。
pub fn fillRRect(x: f32, y: f32, width: f32, height: f32, radius: f32, color: Color) {
    currentComposer().draw(DrawCmd::RRect { x, y, width, height, radius, color });
}

/// 发射一段文本。
pub fn drawText(text: &str, x: f32, y: f32, size: f32, color: Color) {
    currentComposer().draw(DrawCmd::Text { x, y, text: text.to_string(), size, color });
}

/// 用闭合 `Path` 近似实心圆（runtime 无 Circle 命令）。
pub fn fillCircle(cx: f32, cy: f32, r: f32, color: Color) {
    const N: usize = 24;
    let mut points = Vec::with_capacity(N + 1);
    for i in 0..=N {
        let a = (i as f32) * std::f32::consts::TAU / N as f32;
        points.push((cx + r * a.cos(), cy + r * a.sin()));
    }
    currentComposer().draw(DrawCmd::Path {
        points,
        closed: true,
        fill: Some(color),
        stroke: None,
        strokeWidth: 0.0,
    });
}

/// 居中绘制文本（按 `estimateTextWidth` 估算宽度）。
pub fn drawTextCentered(text: &str, cx: f32, y: f32, size: f32, color: Color) {
    let width = estimateTextWidth(text, size);
    drawText(text, cx - width / 2.0, y, size, color);
}

/// 发射一个 1px 描边空心矩形（闭合 Path stroke）。
pub fn strokeRect(x: f32, y: f32, width: f32, height: f32, color: Color) {
    currentComposer().draw(DrawCmd::Path {
        points: vec![(x, y), (x + width, y), (x + width, y + height), (x, y + height)],
        closed: true,
        fill: None,
        stroke: Some(color),
        strokeWidth: 1.0,
    });
}

/// 还原图标：叠放的两个空心正方形（窗口最大化时替代 □）。
pub fn drawRestoreIcon(x: f32, y: f32, color: Color) {
    strokeRect(x + 4.0, y, 8.0, 8.0, color);
    strokeRect(x, y + 4.0, 8.0, 8.0, color);
}

/// 静态交互源：注入 hover / press 以演示控件的交互态。
///
/// 用 `remember` 按调用点缓存：90fps 重组页每帧新建会向 `rt.states`
/// 无限累积（每帧 ~10 个 state 条目），remember 后每调用点仅一条。
pub fn pointerInteraction(hovered: bool, pressed: bool) -> MutableInteractionSource {
    let source = remember(|| mutableInteractionSourceOf());
    if hovered {
        source.enterHover();
    }
    if pressed {
        source.press(rustmp::material3::foundation::Offset::zero());
    }
    source
}

/// 页面分区小标题：大写标签（主色）+ 下划分隔线。
pub fn sectionLabel(text: &str, x: f32, y: f32) {
    let scheme = currentColorScheme();
    let upper = text.to_uppercase();
    drawText(&upper, x, y, 11.0, scheme.primary);
    let width = estimateTextWidth(&upper, 11.0);
    fillRect(x, y + 15.0, width, 1.0, scheme.outlineVariant);
}

/// 登记正文内容的最下沿；所有页面分组框都经此累加，ScrollState 据此计算 contentSize。
pub fn noteContentBottom(bottom: f32) {
    let slot = contentMeasure();
    let measure = slot.borrow();
    let prev = measure.0.get();
    if bottom > prev {
        measure.0.set(bottom);
    }
}

/// 读取本帧登记的最下沿。
pub fn contentBottom() -> f32 {
    contentMeasure().borrow().0.get()
}

/// 卡片分组容器：圆角 `surfaceContainerLow` 底 + 描边 + 左上分区标题。
pub fn groupBox(x: f32, y: f32, width: f32, height: f32, label: &str) {
    let scheme = currentColorScheme();
    fillRRect(x, y, width, height, 12.0, scheme.surfaceContainerLow);
    // 细描边（四边）。
    fillRect(x, y, width, 1.0, scheme.outlineVariant);
    fillRect(x, y + height - 1.0, width, 1.0, scheme.outlineVariant);
    fillRect(x, y, 1.0, height, scheme.outlineVariant);
    fillRect(x + width - 1.0, y, 1.0, height, scheme.outlineVariant);
    sectionLabel(label, x + 16.0, y + 14.0);
    noteContentBottom(y + height);
}

// ══════════════════════════ 侧栏滚动布局 ══════════════════════════

/// 侧栏行布局常量（渲染 / 滚轮 / 方向键 / 滚动条命中共用的唯一真源）。
pub const SIDE_HEADER_H: f32 = 28.0;
pub const SIDE_GROUP_H: f32 = 22.0;
pub const SIDE_ROW_H: f32 = 26.0;
pub const SIDE_GROUP_GAP: f32 = 6.0;
pub const SIDE_BAR_W: f32 = 10.0;
/// 中间文档区右侧滚动条宽度（desktop 常显，溢出时出现）。
pub const DOC_BAR_W: f32 = 10.0;

/// 侧栏单行类型：分组标题（携名）或页面条目（携页下标）。
#[derive(Clone, Copy)]
pub enum SideRowKind {
    Group(&'static str),
    Page(usize),
}

/// 侧栏单行（`top` 为内容坐标系内上边，未减滚动）。
#[derive(Clone, Copy)]
pub struct SideRow {
    pub kind: SideRowKind,
    pub top: f32,
    pub height: f32,
}

/// 侧栏列表布局（纯函数：由 `navSections()` 推导，绘制与事件期共用同一几何）。
pub fn sidebarRows() -> Vec<SideRow> {
    let mut rows = Vec::new();
    let mut cursor = 0.0_f32;
    for (group, items) in crate::pages::navSections() {
        rows.push(SideRow { kind: SideRowKind::Group(group), top: cursor, height: SIDE_GROUP_H });
        cursor += SIDE_GROUP_H;
        for (idx, _) in items {
            rows.push(SideRow { kind: SideRowKind::Page(idx), top: cursor, height: SIDE_ROW_H });
            cursor += SIDE_ROW_H;
        }
        cursor += SIDE_GROUP_GAP;
    }
    rows
}

/// 侧栏内容总高（= 内容下边界）。无行时返回 0。
pub fn sidebarContentHeight() -> f32 {
    sidebarRows().last().map(|r| r.top + r.height).unwrap_or(0.0)
}

/// 侧栏展示顺序的页下标序列（= 上 / 下键切换序）。
pub fn sidebarOrder() -> Vec<usize> {
    sidebarRows()
        .iter()
        .filter_map(|r| match r.kind {
            SideRowKind::Page(idx) => Some(idx),
            SideRowKind::Group(_) => None,
        })
        .collect()
}

/// 某页在内容坐标系的顶部（未命中返回 `None`）。
pub fn sidebarPageTop(idx: usize) -> Option<f32> {
    sidebarRows().iter().find_map(|r| match r.kind {
        SideRowKind::Page(i) if i == idx => Some(r.top),
        _ => None,
    })
}

// 滚动几何 / 拖拽 / 滚轮命中已由 ScrollState + material3 Scrollbar 控件承载，
// 不再需要 story 侧的几何快照结构与 thread_local。

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_layout_follows_window_size() {
        let small = shellLayout(WINDOW_W, WINDOW_H, false);
        let large = shellLayout(WINDOW_W + 400.0, WINDOW_H + 200.0, false);
        assert_eq!(small.dockW, DOCK_W);
        assert_eq!(small.dockH, DOCK_H);
        assert_eq!(large.width, WINDOW_W + 400.0);
        assert_eq!(large.height, WINDOW_H + 200.0);
        assert_eq!(large.dockW, DOCK_W + 400.0);
        assert_eq!(large.dockH, DOCK_H + 200.0);
        assert_eq!(large.dockY, DOCK_Y);
    }

    #[test]
    fn shell_layout_reclaims_space_when_ribbon_collapsed() {
        let expanded = shellLayout(WINDOW_W, WINDOW_H, false);
        let collapsed = shellLayout(WINDOW_W, WINDOW_H, true);
        let saved = RIBBON_H - RIBBON_TAB_H;
        assert!((collapsed.dockY - expanded.dockY + saved).abs() < 0.01);
        assert!((collapsed.dockH - expanded.dockH - saved).abs() < 0.01);
    }

    #[test]
    fn content_measure_resets_each_frame() {
        let _ = rustmp::runtime::runtime::ComposeContext::new();
        beginFrame();
        assert_eq!(contentBottom(), 0.0);
        noteContentBottom(120.0);
        noteContentBottom(90.0);
        assert_eq!(contentBottom(), 120.0);
        beginFrame();
        assert_eq!(contentBottom(), 0.0);
    }
}
