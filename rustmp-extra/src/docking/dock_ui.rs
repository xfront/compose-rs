//! 停靠系统的渲染与交互层 —— 对齐参考 `docking.rs` 的渲染段（`DockArea` /
//! `render_node` / `render_splitter` / `render_tab_bar` / 浮动窗 / 边条 / peek /
//! 拖拽 overlay / 右键菜单 / 标签下拉）。
//!
//! 与参考的架构差异（rustmp 无 UI 树 / NodeRef / Modifier）：
//! * 渲染走 `composer.draw(DrawCmd::{Rect, RRect, Text})` 的**绝对坐标**绘制，
//!   布局由 [`crate::docking::dock_node::dock_split_bounds`] 递归算出（几何单一真源）；
//! * 参考挂在 NodeRef 上的几何表 / UI flags / 拖拽会话 / 事件入口，全部收拢在
//!   [`DockState`] 会话对象里（宿主创建并持有，`Clone` 共享内部状态）。组合入口
//!   [`DockArea`] 与事件方法（`pointerDown` 等）都以它为载体——除组合函数外
//!   本模块不暴露全局函数，也不使用 thread_local；
//! * 每趟组合由 [`DockAreaImpl::compose`] 重建几何表并
//!   [`PointerRouter::setRegions`] 注册命中区；宿主把 WindowEvent 转发进
//!   `DockState` 的事件方法后按 region id 分发语义。事件回调读到的几何是
//!   **上一趟**的布局（与参考「判定期几何表是上一趟已 place 的内容区」一致）；
//! * 玻璃拟态（glass）为参考的展示性扩展，本实现不做。

use rustmp_ui::Modifier;
use std::cell::{Cell, RefCell};

use rustmp_foundation::{PointerButton, PointerEvent, PointerRegion, PointerRouter};
use rustmp_runtime::prelude::*;
use rustmp_runtime::runtime::{Color, Composer, MutableState};

use crate::docking::dock_model::{
    AnchorId, DockDirection, DockRect, DockingSettings, DockingTheme, EmptyAnchorVisibility,
    PanelId, TabPreference, WindowBounds, WindowId, WINDOW_MAIN,
};
use crate::docking::dock_node::{
    dock_preview_rect, dock_split_bounds, find_group, point_in, ratio_bounds, tabs_group,
    DockEdge, DockNode, SplitOrientation, DOCK_FLOATING_MIN_H, DOCK_FLOATING_MIN_W,
    DOCK_HEADER_H, DOCK_OUTER_EDGE_GRAB,
};
use crate::docking::dock_registry::DockRegistry;
use crate::docking::dock_state::{
    dock_guide_hit, dock_inner_guides, dock_outer_guides, DockDragUi, DockGuide, DockState,
    FloatingPanel, HiddenPanel,
};

// ══════════════════════════ 指针区域 id 编码 ══════════════════════════
//
// region id = (kind << 32) | payload；payload 为各几何表的下标或面板 id。

const RG_TAB: u64 = 1;
const RG_TAB_CLOSE: u64 = 2;
const RG_SPLITTER: u64 = 3;
const RG_BAR: u64 = 4;
const RG_STRIP_TAB: u64 = 5;
const RG_FLOAT_TITLE: u64 = 6;
const RG_FLOAT_CLOSE: u64 = 7;
const RG_FLOAT_REDOCK: u64 = 8;
const RG_RESIZE: u64 = 9;
const RG_PIN: u64 = 10;
const RG_DROPDOWN_BTN: u64 = 11;
const RG_DISMISS: u64 = 20;
const RG_MENU_ITEM: u64 = 21;
const RG_DROPDOWN_ITEM: u64 = 22;

/// 组装指针区域 id。
fn rg(kind: u64, payload: u32) -> u64 {
    (kind << 32) | payload as u64
}

/// 解码指针区域 id 的种类。
fn rg_kind(id: u64) -> u64 {
    id >> 32
}

/// 解码指针区域 id 的载荷。
fn rg_payload(id: u64) -> u32 {
    id as u32
}

// ══════════════════════════ 配色 ══════════════════════════

/// 渲染色板。强调色对（accent / accent_container）与暗黑模式由 [`docking_theme`] 提供，
/// 其余为 VS 风格的浅/暗固定色板（rustmp-extra 不依赖 material3）。
#[derive(Clone, Copy, Debug)]
pub(crate) struct DockColors {
    pub surface: Color,
    pub surface_variant: Color,
    pub surface_container: Color,
    pub surface_container_low: Color,
    pub surface_container_high: Color,
    pub outline_variant: Color,
    pub on_surface: Color,
    pub on_surface_variant: Color,
    pub accent: Color,
    pub accent_container: Color,
    pub on_accent: Color,
    pub on_accent_container: Color,
}

impl DockColors {
    /// 当前生效色板（读取停靠主题的强调色与明暗模式）。
    pub(crate) fn load(th: &DockingTheme) -> Self {
        let th = *th;
        if th.dark {
            // 与 Material3 darkColorScheme 抬亮后的 surface 阶梯一致：
            // 停靠层容器比组件层稍暗以突出文档，但不再是近黑，文字对比更稳。
            DockColors {
                surface: [0.129, 0.125, 0.149, 1.0],
                surface_variant: [0.333, 0.318, 0.361, 1.0],
                surface_container: [0.180, 0.173, 0.204, 1.0],
                surface_container_low: [0.153, 0.145, 0.173, 1.0],
                surface_container_high: [0.224, 0.212, 0.247, 1.0],
                outline_variant: [0.369, 0.353, 0.400, 1.0],
                on_surface: [0.961, 0.941, 0.973, 1.0],
                on_surface_variant: [0.863, 0.839, 0.890, 1.0],
                accent: th.accent.unwrap_or([0.816, 0.737, 1.0, 1.0]),
                accent_container: th.accent_container.unwrap_or([0.310, 0.216, 0.545, 1.0]),
                on_accent: [0.220, 0.118, 0.451, 1.0],
                on_accent_container: [0.918, 0.867, 1.0, 1.0],
            }
        } else {
            DockColors {
                surface: [1.0, 1.0, 1.0, 1.0],
                surface_variant: [0.95, 0.96, 0.97, 1.0],
                surface_container: [0.94, 0.95, 0.96, 1.0],
                surface_container_low: [0.93, 0.94, 0.95, 1.0],
                surface_container_high: [0.90, 0.91, 0.93, 1.0],
                outline_variant: [0.80, 0.82, 0.85, 1.0],
                on_surface: [0.12, 0.13, 0.14, 1.0],
                on_surface_variant: [0.42, 0.45, 0.49, 1.0],
                accent: th.accent.unwrap_or([0.00, 0.48, 0.80, 1.0]),
                accent_container: th.accent_container.unwrap_or([0.81, 0.89, 0.97, 1.0]),
                on_accent: [1.0, 1.0, 1.0, 1.0],
                on_accent_container: [0.06, 0.20, 0.34, 1.0],
            }
        }
    }
}

/// 颜色加透明度。
fn withAlpha(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
}

// ══════════════════════════ 绘制原语 ══════════════════════════
//
// 绘制走 Rect/RRect/Text/Path：矩形描边用细矩形近似，斜线/图标/箭头用 Path 真路径
// （桌面 valo 渲染已完整支持 DrawCmd::Path 的 fill/stroke）。
// 原语以 `DrawExt` 扩展 trait 的形式挂在 `Composer` 上（外部类型 + 本地 trait，
// 满足孤儿规则），不暴露自由函数。

/// 停靠渲染的绘制原语（[`Composer`] 扩展）。
trait DrawExt {
    fn fillRect(&self, x: f32, y: f32, w: f32, h: f32, color: Color);
    fn fillRRect(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Color);
    /// 矩形描边（4 条细边近似）。
    fn strokeRect(&self, x: f32, y: f32, w: f32, h: f32, color: Color, t: f32);
    fn strokeLine(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: Color, t: f32);
    /// 折线（DrawCmd::Path 真路径，用于清晰的 × / 箭头 / 图标）。
    fn strokePath(&self, points: &[(f32, f32)], color: Color, t: f32, closed: bool);
    /// 填充多边形（DrawCmd::Path）。
    fn fillPath(&self, points: &[(f32, f32)], color: Color);
    /// 小圆点（方形近似）。
    fn dot(&self, cx: f32, cy: f32, r: f32, color: Color);
    fn drawText(&self, x: f32, y: f32, text: &str, size: f32, color: Color);
}

impl DrawExt for Composer {
    fn fillRect(&self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.draw(DrawCmd::Rect { x, y, width: w, height: h, color });
    }

    fn fillRRect(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Color) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.draw(DrawCmd::RRect {
            x,
            y,
            width: w,
            height: h,
            radius: radius.min(w / 2.0).min(h / 2.0),
            color,
        });
    }

    fn strokeRect(&self, x: f32, y: f32, w: f32, h: f32, color: Color, t: f32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.fillRect(x, y, w, t, color);
        self.fillRect(x, y + h - t, w, t, color);
        self.fillRect(x, y, t, h, color);
        self.fillRect(x + w - t, y, t, h, color);
    }

    fn strokeLine(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: Color, t: f32) {
        let t = t.max(1.0);
        if (y1 - y2).abs() < 0.001 {
            self.fillRect(x1.min(x2), y1 - t / 2.0, (x1 - x2).abs().max(t), t, color);
        } else if (x1 - x2).abs() < 0.001 {
            self.fillRect(x1 - t / 2.0, y1.min(y2), t, (y1 - y2).abs().max(t), color);
        } else {
            // 斜线走真路径：修正过去「半透明包围盒」导致的 × / 箭头模糊方块。
            self.strokePath(&[(x1, y1), (x2, y2)], color, t, false);
        }
    }

    fn strokePath(&self, points: &[(f32, f32)], color: Color, t: f32, closed: bool) {
        if points.len() < 2 {
            return;
        }
        self.draw(DrawCmd::Path {
            points: points.to_vec(),
            closed,
            fill: None,
            stroke: Some(color),
            strokeWidth: t.max(0.5),
        });
    }

    fn fillPath(&self, points: &[(f32, f32)], color: Color) {
        if points.len() < 3 {
            return;
        }
        self.draw(DrawCmd::Path {
            points: points.to_vec(),
            closed: true,
            fill: Some(color),
            stroke: None,
            strokeWidth: 1.0,
        });
    }

    fn dot(&self, cx: f32, cy: f32, r: f32, color: Color) {
        self.fillRect(cx - r, cy - r, r * 2.0, r * 2.0, color);
    }

    fn drawText(&self, x: f32, y: f32, text: &str, size: f32, color: Color) {
        if text.is_empty() {
            return;
        }
        self.draw(DrawCmd::Text { x, y, text: text.to_string(), size, color });
    }
}

/// 文本宽度估算（ASCII ≈ 0.62×字号，CJK/全角 ≈ 1×字号）。
fn textW(text: &str, size: f32) -> f32 {
    text.chars()
        .map(|ch| {
            let u = ch as u32;
            let wide = u >= 0x1100 && (u <= 0x115F || (0x2E80..=0xA4CF).contains(&u)
                || (0xAC00..=0xD7A3).contains(&u) || (0xF900..=0xFAFF).contains(&u)
                || (0xFE30..=0xFE4F).contains(&u) || (0xFF00..=0xFF60).contains(&u)
                || (0xFFE0..=0xFFE6).contains(&u) || (0x4E00..=0x9FFF).contains(&u));
            if wide {
                size
            } else if ch == ' ' {
                size * 0.30
            } else {
                size * 0.62
            }
        })
        .sum()
}

/// 按最大宽度截断文本并追加省略号。
fn truncateText(text: &str, size: f32, max_w: f32) -> String {
    if textW(text, size) <= max_w {
        return text.to_string();
    }
    let mut out = String::new();
    let mut acc = 0.0;
    for ch in text.chars() {
        let one = if ch as u32 > 0x2E80 { size } else { size * 0.62 };
        if acc + one > max_w - size * 0.62 {
            break;
        }
        acc += one;
        out.push(ch);
    }
    out.push('…');
    out
}

// ══════════════════════════ 几何表 ══════════════════════════

/// 一条标签条（整条 = 整组拖拽入口；拖拽判定用 ids + active）。
#[derive(Clone, Debug)]
struct BarGeom {
    rect: DockRect,
    ids: Vec<PanelId>,
    active: PanelId,
}

/// 一个标签组内容区（VS 内层罗盘的判定目标）。
#[derive(Clone, Debug)]
struct GroupGeom {
    rect: DockRect,
    ids: Vec<PanelId>,
    active: PanelId,
    window: WindowId,
}

/// 一条分割条（拖拽改比例；path 寻址主窗树的分割节点，parent 供比例反算）。
///
/// 命中矩形由 `PointerRegion` 承担，这里只存事件运算需要的输入。
#[derive(Clone, Debug)]
struct SplitterGeom {
    /// 父矩形（该分割节点自身的分配矩形）。
    parent: DockRect,
    path: Vec<u8>,
    horizontal: bool,
}

/// 一个浮动窗口的事件定位（拖动 / 回靠 / 关闭按 window 定位）。
#[derive(Clone, Debug)]
struct FloatGeom {
    lead: PanelId,
    window: WindowId,
}

/// 一个缩放手柄的初始矩形（mask 由 region payload 反解：L=1/R=2/T=4/B=8）。
#[derive(Clone, Debug)]
struct ResizeGeom {
    lead: PanelId,
    x0: f32,
    y0: f32,
    w0: f32,
    h0: f32,
}

/// 本趟组合重建的完整命中几何（组合外回调读的是上一趟）。
#[derive(Clone, Debug, Default)]
struct DockGeom {
    root: DockRect,
    bars: Vec<BarGeom>,
    /// 标签头面板 id（下标即 region payload；右侧总关闭钮占位也入表）。
    tabs: Vec<PanelId>,
    groups: Vec<GroupGeom>,
    splitters: Vec<SplitterGeom>,
    /// 边条项面板 id（下标即 region payload）。
    strips: Vec<PanelId>,
    floats: Vec<FloatGeom>,
    resizes: Vec<ResizeGeom>,
    pins: Vec<(DockRect, PanelId)>,
    dropdown_btns: Vec<(DockRect, PanelId)>,
}

// ══════════════════════════ 会话状态类型 ══════════════════════════

/// 悬停高亮与浮动窗 ghosting（读写经 `MutableState` → 触发 DockArea 重组）。
///
/// 合并了原先独立的 `hover_tab` 槽：所有「悬停反馈」共用一个响应式状态，
/// 组合期由 [`DockArea`] 订阅，事件期 `setHot` 标脏刷新。
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct DockUiHot {
    /// 悬停中的标签头（0 = 无）；VS 的「悬停才显示关闭按钮」由此驱动。
    pub tab: PanelId,
    /// 悬停中的分割条（SplitterGeom 下标编码的 region id）。
    pub split: u64,
    /// 悬停中的边条项面板。
    pub strip: PanelId,
    /// 悬停中的浮窗缩放手柄。
    pub float_edge: u64,
    /// 浮动窗拖动 / 缩放中的整窗半透明反馈。
    pub ghost: bool,
    /// 当前按住的 region id（0 表示无）；为标签/按钮/分割条提供 press 视觉反馈。
    pub pressed: u64,
}

/// 非响应式 flags（双击时间戳）。
#[derive(Default)]
struct DockUiFlags {
    last_header_press: (PanelId, i128),
    last_split_click: (u64, i128),
}

impl DockUiFlags {
    /// 当前时钟（纳秒，双击阈值判定）。
    fn now() -> i128 {
        #[cfg(target_arch = "wasm32")]
        { 0 }
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as i128)
                .unwrap_or(0)
        }
    }
}

/// 双击阈值（与参考一致：400ms）。
const DOUBLE_CLICK_NANOS: i128 = 400_000_000;

/// 分割条拖拽会话。
#[derive(Clone, Debug)]
struct SplitDrag {
    path: Vec<u8>,
    horizontal: bool,
    parent: DockRect,
}

/// 浮动窗标题栏拖动会话。
#[derive(Clone, Debug)]
struct FloatDrag {
    window: WindowId,
    lead: PanelId,
    grab_dx: f32,
    grab_dy: f32,
    w: f32,
    h: f32,
}

/// 浮动窗缩放会话。
#[derive(Clone, Debug)]
struct FloatResize {
    lead: PanelId,
    mask: u8,
    x0: f32,
    y0: f32,
    w0: f32,
    h0: f32,
    start_x: f32,
    start_y: f32,
}

/// 当前拖拽会话（路由层保证一次只有一个；三种几何会话互斥）。
#[derive(Clone, Debug)]
enum DragSession {
    Split(SplitDrag),
    Float(FloatDrag),
    Resize(FloatResize),
}

/// 事件期交互会话：双击时间戳 + 唯一拖拽会话（非响应式，只在事件期读写）。
#[derive(Default)]
struct DockInput {
    flags: DockUiFlags,
    drag: Option<DragSession>,
}

/// 拖拽落点判定结果（4 级：外缘带 / 标签条 / 内层罗盘 / 外层十字 / 无）。
struct DockDrop {
    guide: Option<DockGuide>,
    rect: Option<DockRect>,
    caret_x: Option<f32>,
}

// ══════════════════════════ DockState 的 UI 会话 ══════════════════════════

/// [`DockState`] 内部的渲染与交互会话（`Rc` + `RefCell`；组合期写几何，事件期读）。
///
/// 命中几何、指针路由、悬停反馈、拖拽会话与主题 local 全部归状态对象自有，
/// 不存在独立的 UI 会话句柄，也不使用 thread_local / 全局缓存。
///
/// 状态按边界收敛为 6 份：主题 local / 主题快照 / 帧几何 / 指针路由（组合期写、
/// 事件期读上一趟）、悬停反馈（唯一响应式 `MutableState`）、事件期交互会话
/// （双击时间戳 + 互斥拖拽会话）。
pub(crate) struct DockStateUi {
    /// 祖先 Provider 使用的主题句柄（创建 `DockState` 时向运行时注册一次）。
    local: CompositionLocal<DockingTheme>,
    /// 组合期由祖先 Provider 提供的主题快照（事件期几何/命中读上一趟）。
    theme: Cell<DockingTheme>,
    /// 命中几何表（每趟组合重建；事件回调读上一趟）。
    geom: RefCell<DockGeom>,
    /// 指针路由器（按下 / 悬停 / 拖拽状态机）。
    router: RefCell<PointerRouter>,
    /// 悬停 / press / ghost / 标签头高亮（响应式，组合期订阅）。
    hot: MutableState<DockUiHot>,
    /// 事件期交互会话（双击时间戳 + 唯一拖拽会话）。
    input: RefCell<DockInput>,
}

/// 创建状态对象自有的 UI 会话（由 `DockState::new` 调用）。
pub(crate) fn newUiSession() -> DockStateUi {
    DockStateUi {
        local: compositionLocalOf(DockingTheme::standard()),
        theme: Cell::new(DockingTheme::standard()),
        geom: RefCell::new(DockGeom::default()),
        router: RefCell::new(PointerRouter::new()),
        hot: mutableStateOf(DockUiHot::default()),
        input: RefCell::new(DockInput::default()),
    }
}

impl DockState {
    /// 主题句柄：祖先组合函数用 `CompositionLocalProvider` 经它提供主题。
    /// 每个状态会话注册一份，随状态创建，不依赖任何全局缓存。
    pub fn localDockingTheme(&self) -> CompositionLocal<DockingTheme> {
        self.ui.local
    }

    /// 本趟组合生效的主题（祖先提供的快照；事件期读上一趟）。
    /// 宿主可查询，但只能由 [`DockArea`] 组合期经 `currentLocal` 写入。
    pub fn theme(&self) -> DockingTheme {
        self.ui.theme.get()
    }

    /// 组合期由 `DockArea` 从祖先 local 读取后写入会话快照。
    fn applyTheme(&self, t: DockingTheme) {
        self.ui.theme.set(t);
    }

    // ── 事件入口（宿主把 WindowEvent 转发进来）──

    /// 按下（左键记录按住状态；右键命中即产出 `ContextClick`）。
    pub fn pointerDown(&self, button: PointerButton, x: f32, y: f32) {
        let pressed = if button == PointerButton::Left {
            self.ui.router.borrow().hitTest(x, y).unwrap_or(0)
        } else {
            0
        };
        self.setHot(|h| h.pressed = pressed);
        let events = self.ui.router.borrow_mut().pointerDown(button, x, y);
        self.dispatchPointerEvents(&events);
    }

    /// 移动（悬停 / 按住 / 拖拽统一入口）。
    pub fn pointerMove(&self, x: f32, y: f32) {
        let events = self.ui.router.borrow_mut().pointerMove(x, y);
        self.dispatchPointerEvents(&events);
    }

    /// 抬起（单击 / 拖拽结束）。
    pub fn pointerUp(&self, button: PointerButton, x: f32, y: f32) {
        self.setHot(|h| h.pressed = 0);
        let events = self.ui.router.borrow_mut().pointerUp(button, x, y);
        self.dispatchPointerEvents(&events);
    }

    /// Esc 取消进行中的拖拽并清掉全部瞬时 UI。
    pub fn keyEscape(&self) {
        let events = self.ui.router.borrow_mut().keyEscape();
        self.dispatchPointerEvents(&events);
        self.clearTransient();
    }

    /// 强制复位（窗口失焦 / 状态重置）：取消拖拽并清掉全部瞬时 UI。
    pub fn cancelDrag(&self) {
        let events = self.ui.router.borrow_mut().cancelAll();
        self.dispatchPointerEvents(&events);
        self.clearTransient();
    }

    // ── 内部：状态访问 ──

    /// 读命中几何表。
    fn geom<R>(&self, f: impl FnOnce(&DockGeom) -> R) -> R {
        f(&self.ui.geom.borrow())
    }

    /// 读悬停 / press / ghost 状态（组合期 `get()` 订阅，变化即重组）。
    pub(crate) fn hot(&self) -> DockUiHot {
        self.ui.hot.get()
    }

    /// 事件期读悬停快照（`peek`，不登记组合读者）。
    pub(crate) fn peekHot(&self) -> DockUiHot {
        self.ui.hot.peek()
    }

    /// 写悬停反馈（事件期经 `peek` 比较后 `set`，只标脏组合期读者）。
    pub(crate) fn setHot(&self, f: impl FnOnce(&mut DockUiHot)) {
        let mut v = self.ui.hot.peek();
        f(&mut v);
        if v != self.ui.hot.peek() {
            self.ui.hot.set(v);
        }
    }

    /// 提交本趟几何与区域表（组合末尾调用；事件回调读本趟结果）。
    fn commitFrame(&self, geom: DockGeom, regions: Vec<PointerRegion>) {
        *self.ui.geom.borrow_mut() = geom;
        self.ui.router.borrow_mut().setRegions(regions);
    }

    /// 按 region id 分发路由层指针事件（与 MVI `dispatch` 区分）。
    fn dispatchPointerEvents(&self, events: &[PointerEvent]) {
        for ev in events {
            match *ev {
                PointerEvent::HoverEnter { region } => self.onHover(region),
                PointerEvent::HoverExit { region } => self.onHoverExit(region),
                PointerEvent::Click { region, .. } => self.onClick(region),
                PointerEvent::ContextClick { region, x, y } => self.onContextClick(region, x, y),
                PointerEvent::DragStart { region, x, y } => self.onDragStart(region, x, y),
                PointerEvent::DragMove { region, x, y } => self.onDragMove(region, x, y),
                PointerEvent::DragEnd { region, x, y } => self.onDragEnd(region, x, y),
                PointerEvent::DragCancel { .. } => self.onDragCancel(),
            }
        }
    }

    /// 清掉所有瞬时 UI（拖拽会话 / 双击时间戳 / 浮层 / peek / 悬停）。
    /// 重置与布局恢复也复用此入口，避免残留「幽灵拖拽」。
    pub(crate) fn clearTransient(&self) {
        *self.ui.input.borrow_mut() = DockInput::default();
        self.setHot(|h| *h = DockUiHot::default());
        self.closeOverlay();
        self.collapseToEdge();
        self.setDrag(DockDragUi::idle());
    }
}

// ══════════════════════════ 事件语义 ══════════════════════════

/// 菜单动作码（region payload = 动作码，事件层直接执行）。
const MENU_CLOSE: u32 = 0;
const MENU_MAXIMIZE: u32 = 1;
const MENU_AUTO_HIDE: u32 = 2;
const MENU_FLOAT: u32 = 3;
const MENU_CLOSE_OTHERS: u32 = 4;
const MENU_CLOSE_ALL: u32 = 5;
const MENU_SEPARATOR: u32 = 255;

impl DockState {
    /// 悬停进入：分割条 / 边条 / 缩放手柄高亮，标签头显示关闭钮，边条滑出 peek。
    fn onHover(&self, region: u64) {
        let kind = rg_kind(region);
        let payload = rg_payload(region);
        match kind {
            RG_SPLITTER => self.setHot(|h| h.split = region),
            RG_STRIP_TAB => {
                let id = self.geom(|g| g.strips.get(payload as usize).copied());
                if let Some(id) = id {
                    self.setHot(|h| h.strip = id);
                    self.expandFromEdge(id);
                }
            }
            RG_RESIZE => self.setHot(|h| h.float_edge = region),
            RG_TAB => {
                let id = self.geom(|g| g.tabs.get(payload as usize).copied());
                if let Some(id) = id {
                    self.setHoverTab(id);
                }
            }
            _ => {}
        }
    }

    /// 悬停离开：仅清高亮（peek 的收起由 dismiss 语义负责）。
    fn onHoverExit(&self, region: u64) {
        match rg_kind(region) {
            RG_SPLITTER => self.setHot(|h| h.split = 0),
            RG_STRIP_TAB => self.setHot(|h| h.strip = 0),
            RG_RESIZE => self.setHot(|h| h.float_edge = 0),
            _ => {}
        }
    }

    /// 单击：切标签 / 关闭 / 钉回 / 浮窗按钮 / 菜单与下拉项 / dismiss；
    /// 标签头与分割条的双击按 400ms 时间窗识别。
    fn onClick(&self, region: u64) {
        let kind = rg_kind(region);
        let payload = rg_payload(region);
        match kind {
            RG_TAB => {
                let Some(id) = self.geom(|g| g.tabs.get(payload as usize).copied()) else {
                    return;
                };
                let (last_id, last_at) = self.ui.input.borrow().flags.last_header_press;
                let now = DockUiFlags::now();
                if last_id == id && now - last_at < DOUBLE_CLICK_NANOS {
                    // 双击标签头：最大化 / 还原。
                    self.ui.input.borrow_mut().flags.last_header_press = (0, 0);
                    self.toggleMaximize(id);
                } else {
                    self.ui.input.borrow_mut().flags.last_header_press = (id, now);
                    self.switchTab(id);
                    self.setActiveDockable(id);
                }
            }
            RG_TAB_CLOSE => {
                if let Some(id) = self.geom(|g| g.tabs.get(payload as usize).copied()) {
                    self.close(id);
                }
            }
            RG_SPLITTER => {
                let (last_region, last_at) = self.ui.input.borrow().flags.last_split_click;
                let now = DockUiFlags::now();
                if last_region == region && now - last_at < DOUBLE_CLICK_NANOS {
                    // 双击分割条：两侧均分。
                    self.ui.input.borrow_mut().flags.last_split_click = (0, 0);
                    let path = self.geom(|g| {
                        g.splitters.get(payload as usize).map(|sp| sp.path.clone())
                    });
                    if let Some(path) = path {
                        self.setSplitRatio(&path, 0.5);
                    }
                } else {
                    self.ui.input.borrow_mut().flags.last_split_click = (region, now);
                }
            }
            RG_STRIP_TAB => {
                if let Some(id) = self.geom(|g| g.strips.get(payload as usize).copied()) {
                    self.restoreFromEdge(id);
                }
            }
            RG_FLOAT_CLOSE => {
                if let Some(window) =
                    self.geom(|g| g.floats.get(payload as usize).map(|f| f.window))
                {
                    self.closeWindow(window);
                }
            }
            RG_FLOAT_REDOCK => {
                if let Some(lead) = self.geom(|g| g.floats.get(payload as usize).map(|f| f.lead)) {
                    self.unfloatPanel(lead);
                }
            }
            RG_PIN => {
                if let Some(id) = self.geom(|g| g.pins.get(payload as usize).map(|p| p.1)) {
                    self.toggleAutoHide(id);
                }
            }
            RG_DROPDOWN_BTN => {
                let btn = self.geom(|g| g.dropdown_btns.get(payload as usize).copied());
                if let Some((rect, id)) = btn {
                    match self.tabDropdown() {
                        Some((lead, _, _)) if lead == id => self.closeTabDropdown(),
                        _ => self.openTabDropdown(id, rect.0, rect.1 + rect.3),
                    }
                }
            }
            RG_MENU_ITEM => self.applyMenuAction(payload),
            RG_DROPDOWN_ITEM => {
                let Some((lead, _, _)) = self.tabDropdown() else { return };
                let group = self.groupOf(lead);
                if let Some(&id) = group.get(payload as usize) {
                    self.switchTab(id);
                }
                self.closeTabDropdown();
            }
            RG_DISMISS => match payload {
                0 => self.collapseToEdge(),
                1 => self.closeMenu(),
                2 => self.closeTabDropdown(),
                _ => {}
            },
            _ => {}
        }
    }

    /// 右键：标签 / 标签条 / 浮窗标题 → 打开该面板的上下文菜单。
    fn onContextClick(&self, region: u64, x: f32, y: f32) {
        self.closeTabDropdown();
        let kind = rg_kind(region);
        let payload = rg_payload(region);
        let pid = match kind {
            RG_TAB => self.geom(|g| g.tabs.get(payload as usize).copied()),
            // 标签条空白取该组活动面板；锚点占位（u32::MAX）不在表里。
            RG_BAR => self.geom(|g| g.bars.get(payload as usize).map(|b| b.active)),
            RG_FLOAT_TITLE => self.geom(|g| g.floats.get(payload as usize).map(|f| f.lead)),
            _ => None,
        };
        let Some(pid) = pid else {
            self.closeMenu();
            return;
        };
        if self.menuActions(pid).is_empty() {
            self.closeMenu();
        } else {
            self.openMenu(Some(pid), x, y);
        }
    }

    /// 执行右键菜单动作（动作码见 [`MENU_CLOSE`] 一族）。
    fn applyMenuAction(&self, action: u32) {
        let Some(pid) = self.menu().panel else { return };
        self.closeMenu();
        match action {
            MENU_CLOSE => self.close(pid),
            MENU_MAXIMIZE => self.toggleMaximize(pid),
            MENU_AUTO_HIDE => self.toggleAutoHide(pid),
            MENU_FLOAT => self.toggleFloat(pid),
            MENU_CLOSE_OTHERS => self.closeOthers(pid),
            MENU_CLOSE_ALL => self.closeAll(pid),
            _ => {}
        }
    }

    /// 组装面板右键菜单动作（按面板能力过滤；`MENU_SEPARATOR` 为分隔占位）。
    fn menuActions(&self, pid: PanelId) -> Vec<(u32, String)> {
        let Some(info) = self.registry().info(pid) else {
            return Vec::new();
        };
        let state = self.clone();
        let mut items: Vec<(u32, String)> = Vec::new();
        if info.options.closable {
            items.push((MENU_CLOSE, "关闭".to_string()));
        }
        if info.options.maximizable {
            let label = if state.isMaximized(pid) { "还原大小" } else { "最大化" };
            items.push((MENU_MAXIMIZE, label.to_string()));
        }
        if autoHideAllowed(&state.registry(), pid) && state.isDocked(pid) {
            items.push((MENU_AUTO_HIDE, "自动隐藏".to_string()));
        }
        if info.options.floatable && !state.isFloating(pid) {
            items.push((MENU_FLOAT, "浮动".to_string()));
        }
        if info.options.closable {
            if state.groupOf(pid).len() > 1 {
                items.push((MENU_CLOSE_OTHERS, "关闭其他标签".to_string()));
            }
            items.push((MENU_SEPARATOR, String::new()));
            items.push((MENU_CLOSE_ALL, "关闭全部".to_string()));
        }
        items
    }

    // ── 拖拽会话 ──

    /// 拖拽起点：登记拖拽源 / 会话。
    fn onDragStart(&self, region: u64, x: f32, y: f32) {
        let kind = rg_kind(region);
        let payload = rg_payload(region);
        match kind {
            RG_TAB => {
                let Some(id) = self.geom(|g| g.tabs.get(payload as usize).copied()) else {
                    return;
                };
                self.beginTabDrag(id, x, y);
            }
            RG_BAR => {
                if payload == u32::MAX {
                    return; // 锚点占位不可拖。
                }
                let Some(active) = self.geom(|g| g.bars.get(payload as usize).map(|b| b.active))
                else {
                    return;
                };
                self.beginTabDrag(active, x, y);
            }
            RG_SPLITTER => {
                let Some(sp) = self.geom(|g| g.splitters.get(payload as usize).cloned()) else {
                    return;
                };
                self.ui.input.borrow_mut().drag = Some(DragSession::Split(SplitDrag {
                    path: sp.path,
                    horizontal: sp.horizontal,
                    parent: sp.parent,
                }));
            }
            RG_FLOAT_TITLE => {
                let Some(f) = self.geom(|g| g.floats.get(payload as usize).cloned()) else {
                    return;
                };
                // FloatGeom 只存 window/lead，矩形从模型取（浮窗是几何真源）。
                let m = self.model();
                let Some(fp) = m.floating.iter().find(|p| p.id == f.window) else {
                    return;
                };
                self.ui.input.borrow_mut().drag = Some(DragSession::Float(FloatDrag {
                    window: f.window,
                    lead: f.lead,
                    grab_dx: x - fp.x,
                    grab_dy: y - fp.y,
                    w: fp.w,
                    h: fp.h,
                }));
                self.setHot(|h| h.ghost = true);
            }
            RG_RESIZE => {
                // payload = idx * 16 + mask（L=1 / R=2 / T=4 / B=8）。
                let idx = (payload / 16) as usize;
                let mask = (payload % 16) as u8;
                let Some(rs) = self.geom(|g| g.resizes.get(idx).cloned()) else {
                    return;
                };
                self.ui.input.borrow_mut().drag = Some(DragSession::Resize(FloatResize {
                    lead: rs.lead,
                    mask,
                    x0: rs.x0,
                    y0: rs.y0,
                    w0: rs.w0,
                    h0: rs.h0,
                    start_x: x,
                    start_y: y,
                }));
            }
            _ => {}
        }
    }

    /// 开始拖一个标签（单标签或整组代表）：登记拖拽 UI 并切为活动标签。
    fn beginTabDrag(&self, id: PanelId, x: f32, y: f32) {
        let container = self.geom(|g| g.root);
        self.setDrag(DockDragUi {
            source: Some(id),
            start_x: x,
            start_y: y,
            x,
            y,
            moved: true,
            container_rect: container,
            ..DockDragUi::idle()
        });
        self.switchTab(id);
    }

    /// 拖拽移动：分割条改比例 / 浮窗移动与缩放 / 拖放反馈更新。
    fn onDragMove(&self, region: u64, x: f32, y: f32) {
        match rg_kind(region) {
            RG_SPLITTER => self.applySplitterDrag(x, y),
            RG_FLOAT_TITLE => self.moveFloatingWindow(x, y),
            RG_RESIZE => self.applyFloatingResize(x, y),
            _ => {
                let mut d = self.drag();
                if d.source.is_none() {
                    return;
                }
                d.x = x;
                d.y = y;
                self.applyDropFeedback(&mut d);
                self.setDrag(d);
            }
        }
    }

    /// 拖拽结束：会话收尾；标签 / 整组拖放落位（RG_BAR = 整组语义）。
    fn onDragEnd(&self, region: u64, x: f32, y: f32) {
        let kind = rg_kind(region);
        let _ = (x, y);
        let session = self.ui.input.borrow_mut().drag.take();
        match kind {
            RG_SPLITTER | RG_RESIZE => {
                self.setHot(|h| h.ghost = false);
            }
            RG_FLOAT_TITLE => {
                self.setHot(|h| h.ghost = false);
                if let Some(DragSession::Float(fd)) = session {
                    self.commitFloatingMove(&fd);
                }
            }
            _ => {
                let d = self.drag();
                let Some(source) = d.source else { return };
                self.setDrag(DockDragUi::idle());
                if kind == RG_BAR {
                    self.commitDropGroup(source, &d);
                } else {
                    self.commitDrop(source, &d);
                }
            }
        }
    }

    /// Esc / 失焦取消：清会话与拖拽 UI。
    fn onDragCancel(&self) {
        *self.ui.input.borrow_mut() = DockInput::default();
        self.setHot(|h| h.ghost = false);
        self.setDrag(DockDragUi::idle());
    }

    /// 落点判定（4 级）：外缘带（排除标签条）→ 标签条 → 内层罗盘 → 外层十字 → 无。
    fn dropTarget(&self, source: PanelId, x: f32, y: f32) -> DockDrop {
        let th = self.theme();
        let root = self.geom(|g| g.root);
        let group = self.groupOf(source);
        let grab = DOCK_OUTER_EDGE_GRAB as f32;
        let bars = self.geom(|g| g.bars.clone());
        let groups = self.geom(|g| g.groups.clone());

        // 1. 容器外缘停靠带（VS 的外圈菱形吸附）；指针正落在标签条上时让位。
        if point_in(root, x, y) {
            let in_bar = bars.iter().any(|b| point_in(b.rect, x, y));
            let edge = if !in_bar && x < root.0 + grab {
                Some(DockDirection::West)
            } else if !in_bar && x > root.0 + root.2 - grab {
                Some(DockDirection::East)
            } else if !in_bar && y < root.1 + grab {
                Some(DockDirection::North)
            } else if !in_bar && y > root.1 + root.3 - grab {
                Some(DockDirection::South)
            } else {
                None
            };
            if let Some(dir) = edge {
                return DockDrop {
                    guide: Some(DockGuide::Outer { dir }),
                    rect: Some(root),
                    caret_x: None,
                };
            }
        }

        // 2. 标签条：异组 = Tab 插入；同组且组内多标签的左右端 20% = 拆分。
        for b in &bars {
            if !point_in(b.rect, x, y) {
                continue;
            }
            let (bx, _, bw, _) = b.rect;
            let same = group.contains(&b.active);
            if same && group.len() > 1 {
                let grect = groups
                    .iter()
                    .find(|gr| gr.ids.contains(&b.active))
                    .map(|gr| gr.rect)
                    .unwrap_or(b.rect);
                if x < bx + bw * 0.2 {
                    return DockDrop {
                        guide: Some(DockGuide::Inner {
                            target: b.active,
                            dir: DockDirection::West,
                        }),
                        rect: Some(grect),
                        caret_x: None,
                    };
                }
                if x > bx + bw * 0.8 {
                    return DockDrop {
                        guide: Some(DockGuide::Inner {
                            target: b.active,
                            dir: DockDirection::East,
                        }),
                        rect: Some(grect),
                        caret_x: None,
                    };
                }
            }
            let index = self.tabInsertIndex(&b.ids, b.rect, x, source);
            let caret_x = self.tabCaretX(&b.ids, b.rect, index, source);
            return DockDrop {
                guide: Some(DockGuide::Tab { lead: b.active, index }),
                rect: Some(b.rect),
                caret_x: Some(caret_x),
            };
        }

        // 3. 内层罗盘：命中某组内容区且该组不含拖拽源。
        for gr in &groups {
            if gr.ids.is_empty() || gr.ids.contains(&source) || !point_in(gr.rect, x, y) {
                continue;
            }
            if let Some(dir) = dock_guide_hit(&dock_inner_guides(gr.rect, &th), x, y, &th) {
                return DockDrop {
                    guide: Some(DockGuide::Inner { target: gr.active, dir }),
                    rect: Some(gr.rect),
                    caret_x: None,
                };
            }
        }

        // 4. 外层十字：主窗口四边中点的菱形（整窗分割）。
        if let Some(dir) = dock_guide_hit(&dock_outer_guides(root, &th), x, y, &th) {
            return DockDrop {
                guide: Some(DockGuide::Outer { dir }),
                rect: Some(root),
                caret_x: None,
            };
        }

        DockDrop { guide: None, rect: None, caret_x: None }
    }

    /// 拖拽反馈：写指南 / 预览矩形 / 插入光标。
    fn applyDropFeedback(&self, d: &mut DockDragUi) {
        let Some(source) = d.source else { return };
        let drop = self.dropTarget(source, d.x, d.y);
        d.guide = drop.guide;
        d.target = None;
        d.direction = None;
        d.root_direction = None;
        d.target_rect = drop.rect;
        d.caret = None;
        match drop.guide {
            Some(DockGuide::Inner { target, dir }) => {
                d.target = Some(target);
                d.direction = Some(dir);
            }
            Some(DockGuide::Outer { dir }) => d.root_direction = Some(dir),
            Some(DockGuide::Tab { lead, .. }) => {
                d.target = Some(lead);
                d.direction = Some(DockDirection::Center);
                if let (Some(bar), Some(cx)) = (drop.rect, drop.caret_x) {
                    d.caret = Some((cx, bar));
                }
            }
            None => {}
        }
    }

    /// 标签条插入下标（剔除 `source` 后按指针 x 落在各标签中心前后计数）。
    fn tabInsertIndex(&self, ids: &[PanelId], bar_rect: DockRect, gx: f32, source: PanelId) -> usize {
        let th = self.theme();
        let mut tx = bar_rect.0;
        let mut out = 0usize;
        for &id in ids {
            let tw = (textW(&panelTitleOf(&self.registry(), id), 12.0) + 20.0).min(th.tab_max_width);
            if id != source && gx > tx + tw / 2.0 {
                out += 1;
            }
            tx += tw;
        }
        out
    }

    /// 标签条插入光标 x（`index` 为剔除 `source` 后的下标）。
    fn tabCaretX(&self, ids: &[PanelId], bar_rect: DockRect, index: usize, source: PanelId) -> f32 {
        let th = self.theme();
        let mut tx = bar_rect.0;
        let mut seen = 0usize;
        for &id in ids {
            if id == source {
                continue;
            }
            if seen == index {
                return tx;
            }
            seen += 1;
            tx += (textW(&panelTitleOf(&self.registry(), id), 12.0) + 20.0).min(th.tab_max_width);
        }
        tx
    }

    /// 单面板落位（拖单标签头）。
    fn commitDrop(&self, source: PanelId, d: &DockDragUi) {
        match d.guide {
            Some(DockGuide::Inner { target, dir }) => self.dock(source, Some(target), dir, 0.5),
            Some(DockGuide::Outer { dir }) => self.dock(source, None, dir, 0.25),
            Some(DockGuide::Tab { lead, index }) => {
                if self.groupOf(lead).contains(&source) {
                    self.reorderTab(source, index);
                } else {
                    self.dockAsTab(source, lead, index);
                }
            }
            None => {
                // 容器外松手 = 浮起。
                if d.container_rect.2 > 0.0
                    && !point_in(d.container_rect, d.x, d.y)
                    && self.canFloat(source)
                {
                    self.floatPanel(source);
                }
            }
        }
    }

    /// 整组落位（拖标签条空白）：lead 先落，其余成员并入其组尾。
    fn commitDropGroup(&self, source: PanelId, d: &DockDragUi) {
        let group = self.groupOf(source);
        if group.len() <= 1 {
            self.commitDrop(source, d);
            return;
        }
        let lead = group[0];
        match d.guide {
            Some(DockGuide::Tab { lead: target, index }) => {
                if group.contains(&target) {
                    // 同组拖动 = 重排代表标签。
                    self.reorderTab(source, index);
                    return;
                }
                for (i, &id) in group.iter().enumerate() {
                    self.dockAsTab(id, target, index + i);
                }
            }
            Some(DockGuide::Inner { target, dir }) => {
                self.dock(lead, Some(target), dir, 0.5);
                for &id in group.iter().skip(1) {
                    self.dockAsTab(id, lead, usize::MAX);
                }
            }
            Some(DockGuide::Outer { dir }) => {
                self.dock(lead, None, dir, 0.25);
                for &id in group.iter().skip(1) {
                    self.dockAsTab(id, lead, usize::MAX);
                }
            }
            None => {
                if d.container_rect.2 > 0.0
                    && !point_in(d.container_rect, d.x, d.y)
                    && self.canFloat(lead)
                {
                    self.floatPanel(lead);
                }
            }
        }
    }

    /// 分割条拖拽：反算比例并钳制两侧最小尺寸。
    fn applySplitterDrag(&self, x: f32, y: f32) {
        let Some(DragSession::Split(sd)) = self.ui.input.borrow().drag.clone() else { return };
        let sp = self.theme().splitter_width;
        let total = if sd.horizontal { sd.parent.2 } else { sd.parent.3 };
        if total <= 0.0 {
            return;
        }
        let raw = if sd.horizontal {
            (x - sd.parent.0 + sp / 2.0) / total
        } else {
            (y - sd.parent.1 + sp / 2.0) / total
        };
        let m = self.model();
        let (lo, hi) =
            ratio_bounds(&self.registry(), m.root.as_ref(), &sd.path, sd.horizontal, total, self.settings());
        self.setSplitRatio(&sd.path, raw.clamp(lo, hi));
    }

    /// 浮动窗标题栏拖动：窗口随指针平移（钳制在停靠容器内）。
    fn moveFloatingWindow(&self, x: f32, y: f32) {
        let Some(DragSession::Float(fd)) = self.ui.input.borrow().drag.clone() else { return };
        let root = self.geom(|g| g.root);
        let mut nx = x - fd.grab_dx;
        let mut ny = y - fd.grab_dy;
        if root.2 > 0.0 && root.3 > 0.0 {
            nx = nx.clamp(root.0, (root.0 + root.2 - fd.w).max(root.0));
            ny = ny.clamp(root.1, (root.1 + root.3 - fd.h).max(root.1));
        }
        self.setWindowBounds(
            fd.window,
            WindowBounds { x: nx, y: ny, width: fd.w, height: fd.h },
        );
    }

    /// 浮动窗拖动结束：中心落指南则回靠，否则保持浮动。
    fn commitFloatingMove(&self, fd: &FloatDrag) {
        let m = self.model();
        let Some(f) = m.floating.iter().find(|f| f.id == fd.window) else { return };
        let cx = f.x + f.w / 2.0;
        let cy = f.y + f.h / 2.0;
        let root = self.geom(|g| g.root);
        if !point_in(root, cx, cy) {
            return; // 容器外：保持浮动。
        }
        let th = self.theme();
        let groups = self.geom(|g| g.groups.clone());
        // 内层罗盘（主窗各组，排除浮动窗自身组）。
        let mut hit: Option<DockGuide> = None;
        for gr in &groups {
            if gr.window != WINDOW_MAIN || gr.ids.is_empty() || gr.ids.contains(&fd.lead) {
                continue;
            }
            if point_in(gr.rect, cx, cy) {
                if let Some(dir) = dock_guide_hit(&dock_inner_guides(gr.rect, &th), cx, cy, &th) {
                    hit = Some(DockGuide::Inner { target: gr.active, dir });
                    break;
                }
            }
        }
        let hit = hit.or_else(|| {
            dock_guide_hit(&dock_outer_guides(root, &th), cx, cy, &th).map(|dir| DockGuide::Outer { dir })
        });
        match hit {
            Some(DockGuide::Inner { target, dir }) => {
                self.redockFloating(fd.window, Some(target), dir, 0.5);
            }
            Some(DockGuide::Outer { dir }) => {
                self.redockFloating(fd.window, None, dir, 0.25);
            }
            Some(DockGuide::Tab { lead, .. }) => {
                self.redockFloating(fd.window, Some(lead), DockDirection::Center, 0.5);
            }
            None => {}
        }
    }

    /// 浮动窗八向缩放（mask 位 L=1 / R=2 / T=4 / B=8，独立推进）。
    fn applyFloatingResize(&self, x: f32, y: f32) {
        let Some(DragSession::Resize(rs)) = self.ui.input.borrow().drag.clone() else { return };
        let dx = x - rs.start_x;
        let dy = y - rs.start_y;
        let (mut nx, mut ny, mut nw, mut nh) = (rs.x0, rs.y0, rs.w0, rs.h0);
        if rs.mask & 1 != 0 {
            nx = (rs.x0 + dx).min(rs.x0 + rs.w0 - DOCK_FLOATING_MIN_W);
            nw = rs.x0 + rs.w0 - nx;
        }
        if rs.mask & 2 != 0 {
            nw = (rs.w0 + dx).max(DOCK_FLOATING_MIN_W);
        }
        if rs.mask & 4 != 0 {
            ny = (rs.y0 + dy).min(rs.y0 + rs.h0 - DOCK_FLOATING_MIN_H);
            nh = rs.y0 + rs.h0 - ny;
        }
        if rs.mask & 8 != 0 {
            nh = (rs.h0 + dy).max(DOCK_FLOATING_MIN_H);
        }
        let root = self.geom(|g| g.root);
        if root.2 > 0.0 && root.3 > 0.0 {
            nx = nx.max(root.0);
            ny = ny.max(root.1);
            nw = nw.min(root.0 + root.2 - nx);
            nh = nh.min(root.1 + root.3 - ny);
        }
        self.setFloatingRect(rs.lead, nx, ny, nw, nh);
    }
}

// ══════════════════════════ 渲染（组合期）══════════════════════════

// 契约辅助：面板标题（未注册面板给占位）。
fn panelTitleOf(reg: &DockRegistry, id: PanelId) -> String {
    reg.info(id).map(|p| p.title).unwrap_or_else(|| format!("面板 {id}"))
}

/// VS 风格面板小图标类别：由面板 type / 标题推断，供标签条绘制。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PanelIcon {
    /// 文档页（折角纸页）。
    Document,
    /// 解决方案资源管理器（层级树）。
    Solution,
    /// 输出（终端提示符）。
    Output,
    /// 错误列表（叉号）。
    Errors,
    /// 属性（属性网格）。
    Properties,
    /// 工具箱（四宫格）。
    Toolbox,
    /// 通用面板（实心方块）。
    Generic,
}

/// 由面板注册信息与标题推断图标类别（未显式标注 type 时按标题关键词兜底）。
fn panelIconOf(reg: &DockRegistry, id: PanelId) -> PanelIcon {
    if let Some(info) = reg.info(id) {
        if info.options.r#type.as_deref() == Some("document") {
            return PanelIcon::Document;
        }
        let t = info.title.to_lowercase();
        if t.contains("solution") || t.contains("解决方案") || t.contains("资源管理器") {
            return PanelIcon::Solution;
        }
        if t.contains("output") || t.contains("输出") {
            return PanelIcon::Output;
        }
        if t.contains("error") || t.contains("错误") {
            return PanelIcon::Errors;
        }
        if t.contains("propert") || t.contains("属性") {
            return PanelIcon::Properties;
        }
        if t.contains("toolbox") || t.contains("工具箱") {
            return PanelIcon::Toolbox;
        }
    }
    PanelIcon::Generic
}

/// 是否允许自动隐藏（rustmp 版：全部已注册面板允许，参考默认一致）。
fn autoHideAllowed(reg: &DockRegistry, id: PanelId) -> bool {
    reg.info(id).is_some()
}

/// 标签条是否在内容下方（TabPreference 解析；VS2022 底部工具窗）。
fn tabBarOnBottom(reg: &DockRegistry, settings: DockingSettings, id: PanelId) -> bool {
    let pref = reg
        .info(id)
        .map(|p| p.options.tab_preference)
        .unwrap_or(TabPreference::Default);
    matches!(settings.resolve(pref), TabPreference::Bottom | TabPreference::BottomAlways)
}

/// 标签条右侧按钮数量（决定标签井可用宽度）。
fn rightButtonCount(reg: &DockRegistry, items: &[PanelId], active: PanelId) -> usize {
    let mut n = 2; // 下拉 + 关闭位
    if reg.info(active).is_none_or(|p| !p.options.closable) {
        n = 1; // 只放下拉
    }
    if autoHideAllowed(reg, active) {
        n += 1;
    }
    let _ = items;
    n
}

impl DockState {
    /// 递归渲染布局树：Split → 两侧 + 分割条；Tabs/Leaf → 标签组；Anchor → 占位。
    #[allow(clippy::too_many_arguments)]
    fn renderNode(
        &self,
        node: &DockNode,
        path: &[u8],
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        window: WindowId,
        geom: &mut DockGeom,
        regions: &mut Vec<PointerRegion>,
        c: &mut Composer,
    ) {
        let th = self.theme();
        match node {
            DockNode::Tabs { .. } | DockNode::Leaf { .. } => {
                self.renderPanelGroup(node, x, y, w, h, window, geom, regions, c);
            }
            DockNode::Anchor { anchor_id, .. } => {
                self.renderAnchor(*anchor_id, x, y, w, h, geom, regions, c);
            }
            DockNode::Split { orientation, proportion, first, second, .. } => {
                let (r1, r2) = dock_split_bounds(&th, *orientation, *proportion, (x, y, w, h));
                let sp = th.splitter_width;
                // 分割条矩形：两子矩形之间的缝。
                let splitter_rect = match orientation {
                    SplitOrientation::Horizontal => (r1.0 + r1.2, y, sp, h),
                    SplitOrientation::Vertical => (x, r1.1 + r1.3, w, sp),
                };
                let mut p1 = path.to_vec();
                p1.push(0);
                let mut p2 = path.to_vec();
                p2.push(1);
                let horizontal = matches!(orientation, SplitOrientation::Horizontal);
                // splitter 操作的是当前 split 节点自身；传 &p1 会落到 first 子节点，
                // 红框的外层 H 会错误地改写内部 V 的上下比例。
                self.renderSplitter(splitter_rect, (x, y, w, h), path, horizontal, geom, regions, c);
                self.renderNode(first, &p1, r1.0, r1.1, r1.2, r1.3, window, geom, regions, c);
                self.renderNode(second, &p2, r2.0, r2.1, r2.2, r2.3, window, geom, regions, c);
            }
        }
    }

    /// 分割条：静止为近背景缝，悬停染主色 + 抓握点；拖拽改比例，双击均分。
    #[allow(clippy::too_many_arguments)]
    fn renderSplitter(
        &self,
        rect: DockRect,
        parent: DockRect,
        path: &[u8],
        horizontal: bool,
        geom: &mut DockGeom,
        regions: &mut Vec<PointerRegion>,
        c: &mut Composer,
    ) {
        let colors = DockColors::load(&self.theme());
        let (x, y, w, h) = rect;
        let idx = geom.splitters.len() as u32;
        geom.splitters.push(SplitterGeom {
            parent,
            path: path.to_vec(),
            horizontal,
        });
        regions.push(PointerRegion::new(rg(RG_SPLITTER, idx), (x, y, w, h)).withZ(1));
        let hot = self.hot().split == rg(RG_SPLITTER, idx);
        let pressed = self.hot().pressed == rg(RG_SPLITTER, idx);
        let accent = colors.accent;
        let th = self.theme();
        // VS：静止时可见的浅灰缝，悬停 / 按下染主色并露出抓握点。
        let active = hot || pressed;
        let base = if active {
            withAlpha(accent, th.hover_alpha)
        } else {
            colors.surface_container_high
        };
        c.fillRect(x, y, w, h, base);
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let line = if active { accent } else { colors.outline_variant };
        if horizontal {
            c.strokeLine(cx, y, cx, y + h, line, 1.0);
            for i in -1..=1i32 {
                let col = if active { accent } else { withAlpha(colors.on_surface_variant, 0.45) };
                c.dot(cx, cy + i as f32 * 7.0, if active { 1.4 } else { 1.0 }, col);
            }
        } else {
            c.strokeLine(x, cy, x + w, cy, line, 1.0);
            for i in -1..=1i32 {
                let col = if active { accent } else { withAlpha(colors.on_surface_variant, 0.45) };
                c.dot(cx + i as f32 * 7.0, cy, if active { 1.4 } else { 1.0 }, col);
            }
        }
    }

    /// 标签组：标签条（顶/底）+ 内容区（组合期调用面板内容闭包）。
    #[allow(clippy::too_many_arguments)]
    fn renderPanelGroup(
        &self,
        node: &DockNode,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        window: WindowId,
        geom: &mut DockGeom,
        regions: &mut Vec<PointerRegion>,
        c: &mut Composer,
    ) {
        let (items, active) = match node {
            DockNode::Tabs { tabs, selected_index, .. } => {
                let items: Vec<PanelId> = tabs.iter().flat_map(|t| t.collect_ids()).collect();
                let active = tabs.get(*selected_index).and_then(|t| t.first_id()).unwrap_or(0);
                (items, active)
            }
            DockNode::Leaf { dockable_id, .. } => (vec![*dockable_id], *dockable_id),
            _ => return,
        };
        let colors = DockColors::load(&self.theme());
        let settings = self.settings();
        geom.groups.push(GroupGeom { rect: (x, y, w, h), ids: items.clone(), active, window });
        // 组底：surface 面板 + 1px 边（VS 的窗格边界）。
        c.fillRect(x, y, w, h, colors.surface);
        c.strokeRect(x, y, w, h, colors.outline_variant, 1.0);
        let header_h = self.theme().header_height;
        let bottom = tabBarOnBottom(&self.registry(), settings, active);
        let (bar_rect, content_rect) = if bottom {
            ((x, y + h - header_h, w, header_h), (x, y, w, h - header_h))
        } else {
            ((x, y, w, header_h), (x, y + header_h, w, h - header_h))
        };
        if bottom {
            // 内容先画，标签条叠在下方。
            self.renderTabBar(bar_rect, &items, active, geom, regions, c);
            c.fillRect(content_rect.0, content_rect.1, content_rect.2, content_rect.3, colors.surface);
            self.callPanel(active, content_rect);
        } else {
            self.renderTabBar(bar_rect, &items, active, geom, regions, c);
            c.fillRect(content_rect.0, content_rect.1, content_rect.2, content_rect.3, colors.surface);
            self.callPanel(active, content_rect);
        }
    }

    /// 标签条：井底色 + 标签头序列 + 右侧三键（钉住 / 下拉 / 关闭）。
    #[allow(clippy::too_many_arguments)]
    fn renderTabBar(
        &self,
        rect: DockRect,
        items: &[PanelId],
        active: PanelId,
        geom: &mut DockGeom,
        regions: &mut Vec<PointerRegion>,
        c: &mut Composer,
    ) {
        let colors = DockColors::load(&self.theme());
        let th = self.theme();
        let (x, y, w, h) = rect;
        let is_doc = items.iter().any(|&id| {
            self.registry().info(id).is_some_and(|p| p.options.r#type.as_deref() == Some("document"))
        });
        let idx = geom.bars.len() as u32;
        geom.bars.push(BarGeom { rect, ids: items.to_vec(), active });
        // 整条空白 = 整组拖拽入口（tab 本体 z 更高优先命中）。
        regions.push(PointerRegion::new(rg(RG_BAR, idx), (x, y, w, h)));
        c.fillRect(x, y, w, h, if is_doc { colors.surface_container } else { colors.surface_container_low });

        // 标签井：从左往右排，超出可用宽度截断。
        let btn_zone = 24.0 * rightButtonCount(&self.registry(), items, active) as f32;
        let mut tx = x;
        let max_x = x + w - btn_zone;
        let header_h = th.header_height;
        for &id in items {
            let title = panelTitleOf(&self.registry(), id);
            let size = 12.0;
            // 图标 14px + 左侧 6px + 右侧留白，标题从 x+28 起。
            let tw = (textW(&title, size) + 30.0).min(th.tab_max_width);
            if tx + tw > max_x && tx > x {
                break;
            }
            self.renderTab((tx, y, tw, header_h), id, id == active, is_doc, geom, regions, c);
            tx += tw;
        }

        // 右侧三键：钉住（自动隐藏）/ 下拉 / 关闭。
        let mut bx = x + w - btn_zone;
        let by = y + (header_h - 24.0) / 2.0;
        if autoHideAllowed(&self.registry(), active) {
            self.renderPinButton((bx, by, 24.0, 24.0), active, geom, regions, c);
            bx += 24.0;
        }
        self.renderDropdownButton((bx, by, 24.0, 24.0), active, geom, regions, c);
        bx += 24.0;
        let info = self.registry().info(active);
        if info.is_some_and(|p| p.options.closable) {
            self.renderCloseButton((bx, by, 24.0, 24.0), active, geom, regions, c);
        }
    }

    /// 图钉按钮：停靠态横放（点下即自动隐藏）。
    fn renderPinButton(
        &self,
        rect: DockRect,
        id: PanelId,
        geom: &mut DockGeom,
        regions: &mut Vec<PointerRegion>,
        c: &mut Composer,
    ) {
        let colors = DockColors::load(&self.theme());
        let (x, y, w, h) = rect;
        let idx = geom.pins.len() as u32;
        geom.pins.push((rect, id));
        regions.push(PointerRegion::new(rg(RG_PIN, idx), (x, y, w, h)).withZ(2));
        let col = colors.on_surface_variant;
        // 横放图钉：针尖朝左的圆头针。
        c.dot(x + w * 0.68, y + h / 2.0, 2.6, col);
        c.fillRect(x + w * 0.36, y + h / 2.0 - 1.2, w * 0.30, 2.4, col);
        c.strokeLine(x + w * 0.36, y + h / 2.0 - 3.5, x + w * 0.36, y + h / 2.0 + 3.5, col, 1.4);
    }

    /// 「▾ 全部面板」下拉按钮。
    fn renderDropdownButton(
        &self,
        rect: DockRect,
        id: PanelId,
        geom: &mut DockGeom,
        regions: &mut Vec<PointerRegion>,
        c: &mut Composer,
    ) {
        let colors = DockColors::load(&self.theme());
        let (x, y, w, h) = rect;
        let idx = geom.dropdown_btns.len() as u32;
        geom.dropdown_btns.push((rect, id));
        regions.push(
            PointerRegion::new(rg(RG_DROPDOWN_BTN, idx), (x, y, w, h)).withZ(2),
        );
        c.drawText(
            x + (w - textW("▾", 12.0)) / 2.0,
            y + (h - 12.0) / 2.0,
            "▾",
            12.0,
            colors.on_surface_variant,
        );
    }

    /// 关闭按钮（×）：挂在活动标签条右侧的总关闭钮。
    fn renderCloseButton(
        &self,
        rect: DockRect,
        id: PanelId,
        geom: &mut DockGeom,
        regions: &mut Vec<PointerRegion>,
        c: &mut Composer,
    ) {
        let colors = DockColors::load(&self.theme());
        let (x, y, w, h) = rect;
        let idx = geom.tabs.len() as u32;
        geom.tabs.push(id);
        let region = rg(RG_TAB_CLOSE, idx);
        regions.push(PointerRegion::new(region, (x, y, w, h)).withZ(2));
        if self.hot().pressed == region {
            c.fillRRect(x + 2.0, y + 2.0, w - 4.0, h - 4.0, 3.0,
                withAlpha(colors.accent, self.theme().hover_alpha));
        }
        let col = colors.on_surface_variant;
        let s = 8.0;
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        c.strokePath(&[(cx - s / 2.0, cy - s / 2.0), (cx + s / 2.0, cy + s / 2.0)], col, 1.3, false);
        c.strokePath(&[(cx - s / 2.0, cy + s / 2.0), (cx + s / 2.0, cy - s / 2.0)], col, 1.3, false);
    }

    /// 在 (x,y) 起的 size×size 区域绘制面板小图标（VS 工具窗风格）。
    fn renderPanelIcon(&self, x: f32, y: f32, size: f32, id: PanelId, active: bool, c: &Composer) {
        let colors = DockColors::load(&self.theme());
        let col = if active { colors.accent } else { colors.on_surface_variant };
        let s = size;
        let l = x;
        let t = y;
        let r = x + s;
        let b = y + s;
        match panelIconOf(&self.registry(), id) {
            PanelIcon::Document => {
                // 折角纸页：五边形轮廓 + 折角填充。
                c.strokePath(
                    &[(l + 2.0, t + 1.0), (r - 4.0, t + 1.0), (r - 1.0, t + 4.0),
                      (r - 1.0, b - 1.0), (l + 2.0, b - 1.0)],
                    col, 1.2, true,
                );
                c.fillPath(&[(r - 4.0, t + 1.0), (r - 4.0, t + 4.0), (r - 1.0, t + 4.0)], withAlpha(col, 0.85));
                c.strokeLine(l + 4.0, t + 7.0, r - 3.0, t + 7.0, col, 1.0);
                c.strokeLine(l + 4.0, t + 10.0, r - 3.0, t + 10.0, col, 1.0);
            }
            PanelIcon::Solution => {
                // 层级树：根方块 + 两条折线 + 两个子节点。
                c.fillRect(l + 1.0, t + 5.0, 3.0, 3.0, col);
                c.strokePath(&[(l + 4.0, t + 6.5), (l + 7.0, t + 6.5), (l + 7.0, t + 2.5), (l + 10.0, t + 2.5)], col, 1.1, false);
                c.strokePath(&[(l + 4.0, t + 6.5), (l + 7.0, t + 6.5), (l + 7.0, t + 10.5), (l + 10.0, t + 10.5)], col, 1.1, false);
                c.fillRect(l + 10.0, t + 1.0, 3.0, 3.0, col);
                c.fillRect(l + 10.0, t + 9.0, 3.0, 3.0, col);
            }
            PanelIcon::Output => {
                // 终端：方形边框 + >_ 提示符。
                c.strokeRect(l + 1.0, t + 2.0, s - 2.0, s - 4.0, col, 1.1);
                c.strokePath(&[(l + 3.5, t + 5.5), (l + 6.0, t + 8.0), (l + 3.5, t + 10.5)], col, 1.2, false);
                c.strokeLine(l + 7.0, t + 10.5, l + 11.0, t + 10.5, col, 1.2);
            }
            PanelIcon::Errors => {
                // 误差：红色调叉号圆圈。
                let err = if active { colors.accent } else { withAlpha(colors.on_surface_variant, 0.9) };
                c.strokePath(&[
                    (l + s * 0.5, t + 1.5), (r - 1.5, b - 2.0),
                    (l + 1.5, b - 2.0),
                ], err, 1.3, true);
                c.strokeLine(l + s * 0.5, t + 5.0, l + s * 0.5, t + 9.5, err, 1.4);
                c.dot(l + s * 0.5, t + 11.5, 0.9, err);
            }
            PanelIcon::Properties => {
                // 属性网格：两列三行小格。
                for row in 0..3 {
                    let ry = t + 2.0 + row as f32 * 4.0;
                    c.fillRect(l + 1.0, ry, 5.0, 3.0, withAlpha(col, 0.75));
                    c.strokeRect(l + 7.0, ry, s - 8.0, 3.0, col, 1.0);
                }
            }
            PanelIcon::Toolbox => {
                // 四宫格。
                let half = (s - 3.0) / 2.0;
                c.strokeRect(l + 1.0, t + 1.0, half, half, col, 1.1);
                c.strokeRect(l + 2.0 + half, t + 1.0, half, half, col, 1.1);
                c.strokeRect(l + 1.0, t + 2.0 + half, half, half, col, 1.1);
                c.strokeRect(l + 2.0 + half, t + 2.0 + half, half, half, col, 1.1);
            }
            PanelIcon::Generic => {
                c.fillRect(l + 3.0, t + 3.0, s - 6.0, s - 6.0, col);
            }
        }
    }

    /// 单个标签头：背景 / accent 线 / 标题 / 悬停与关闭钮。
    #[allow(clippy::too_many_arguments)]
    fn renderTab(
        &self,
        rect: DockRect,
        id: PanelId,
        active: bool,
        is_doc: bool,
        geom: &mut DockGeom,
        regions: &mut Vec<PointerRegion>,
        c: &mut Composer,
    ) {
        let colors = DockColors::load(&self.theme());
        let (x, y, w, h) = rect;
        let info = self.registry().info(id);
        let closable = info.is_some_and(|p| p.options.closable);
        let hovered = self.hoverTab() == id;
        let idx = geom.tabs.len() as u32;
        // 关闭钮仅在活动 / 悬停标签上出现（VS）。
        let close_rect = if closable && (active || hovered) {
            Some((x + w - 18.0, y + (h - 16.0) / 2.0, 16.0, 16.0))
        } else {
            None
        };
        geom.tabs.push(id);
        regions.push(PointerRegion::new(rg(RG_TAB, idx), (x, y, w, h)).withZ(1));

        // 背景：按下 > 活动 > 悬停 > 非活动透明（VS 的分层反馈）。
        // 不提前 return——非活动标签也要画图标与灰化标题（VS 工具窗风格）。
        let pressed = self.hot().pressed == rg(RG_TAB, idx);
        if pressed {
            c.fillRect(x, y, w, h, withAlpha(colors.accent, self.theme().hover_alpha));
        } else if active {
            c.fillRect(x, y, w, h, colors.surface);
        } else if hovered {
            c.fillRect(x, y, w, h, colors.surface_container_high);
        }
        if active {
            // VS2022：文档井强调线在标签顶缘，工具窗口标签在底缘。
            if is_doc {
                c.fillRect(x, y, w, 2.0, colors.accent);
            } else {
                c.fillRect(x, y + h - 2.0, w, 2.0, colors.accent);
            }
        }
        // 标签之间的 1px 分隔缝。
        c.fillRect(x + w - 1.0, y + 6.0, 1.0, h - 12.0, withAlpha(colors.outline_variant, 0.6));

        // 面板小图标（x+7 起，14×14，垂直居中）。
        let icon_y = y + (h - 14.0) / 2.0;
        self.renderPanelIcon(x + 7.0, icon_y, 14.0, id, active, c);

        // 标题（给图标与关闭钮留位）；非活动标签进一步灰化。
        let title = panelTitleOf(&self.registry(), id);
        let avail = if close_rect.is_some() { w - 42.0 } else { w - 30.0 };
        let shown = truncateText(&title, 12.0, avail.max(16.0));
        let color = if active {
            colors.on_surface
        } else {
            withAlpha(colors.on_surface_variant, 0.78)
        };
        c.drawText(x + 28.0, y + (h - 12.0) / 2.0, &shown, 12.0, color);

        // 标签内关闭钮（活动 / 悬停时）。
        if let Some((cxr, cyr, cw, chh)) = close_rect {
            regions.push(PointerRegion::new(rg(RG_TAB_CLOSE, idx), (cxr, cyr, cw, chh)).withZ(2));
            let col = colors.on_surface_variant;
            let s = 7.0;
            let (ccx, ccy) = (cxr + cw / 2.0, cyr + chh / 2.0);
            c.strokePath(&[(ccx - s / 2.0, ccy - s / 2.0), (ccx + s / 2.0, ccy + s / 2.0)], col, 1.2, false);
            c.strokePath(&[(ccx - s / 2.0, ccy + s / 2.0), (ccx + s / 2.0, ccy - s / 2.0)], col, 1.2, false);
        }
    }

    /// 命名锚点占位：空槽位提示，仍是合法投放目标。
    #[allow(clippy::too_many_arguments)]
    fn renderAnchor(
        &self,
        anchor_id: AnchorId,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        geom: &mut DockGeom,
        regions: &mut Vec<PointerRegion>,
        c: &mut Composer,
    ) {
        let colors = DockColors::load(&self.theme());
        let st = self.settings();
        let dragging = self.drag().source.is_some();
        let show_label = match st.empty_anchor_visibility {
            EmptyAnchorVisibility::Always => !st.collapses_empty_anchors(),
            EmptyAnchorVisibility::WhileDragging => dragging && !st.collapses_empty_anchors(),
        };
        geom.groups.push(GroupGeom { rect: (x, y, w, h), ids: Vec::new(), active: 0, window: WINDOW_MAIN });
        regions.push(PointerRegion::new(rg(RG_BAR, u32::MAX), (x, y, w, h)));
        c.fillRect(x, y, w, h, colors.surface_variant);
        c.strokeRect(x, y, w, h, colors.outline_variant, 1.0);
        if st.collapses_empty_anchors() {
            // 收起态：贴边 accent 条。
            let t = st.collapsed_anchor_thickness.max(1.0);
            let accent = if dragging { colors.accent } else { colors.outline_variant };
            c.fillRect(x, y, t, h, accent);
        }
        if show_label && w > 60.0 && h > 20.0 {
            let hint = format!("锚点 #{anchor_id}");
            c.drawText(
                x + (w - textW(&hint, 11.0)) / 2.0,
                y + (h - 11.0) / 2.0,
                &hint,
                11.0,
                colors.on_surface_variant,
            );
        }
    }
}

impl DockState {
    /// 浮动窗口：投影 + 标题栏（拖动 / 回靠 / 关闭）+ 活动组标签条 + 内容 + 八向缩放手柄。
    ///
    /// 参考语义：浮动窗**不递归渲染树形分割**——只画含活动面板的那一组
    /// （`find_group` 定位，其余成员以标签形式呈现）。拖动中的浮窗半透明并染
    /// accent（ghost），提示「抬起可投放 / Esc 取消」。
    fn renderFloating(
        &self,
        f: &FloatingPanel,
        geom: &mut DockGeom,
        regions: &mut Vec<PointerRegion>,
        c: &mut Composer,
    ) {
        let colors = DockColors::load(&self.theme());
        let (x, y, w, h) = (f.x, f.y, f.w, f.h);
        let idx = geom.floats.len() as u32;
        let active = f.active();
        let dragging_this = self.drag().source.map(|s| f.contains(s)).unwrap_or(false);
        let ghost = dragging_this && self.hot().ghost;

        // 投影（拖动中淡化）+ 窗体 + 边框。
        c.fillRect(
            x - 3.0,
            y - 3.0,
            w + 6.0,
            h + 6.0,
            [0.0, 0.0, 0.0, if ghost { 0.04 } else { 0.12 }],
        );
        c.fillRect(x, y, w, h, if ghost { withAlpha(colors.surface, 0.72) } else { colors.surface });
        c.strokeRect(
            x,
            y,
            w,
            h,
            if dragging_this { colors.accent } else { colors.outline_variant },
            1.0,
        );

        // 标题栏（整条 = 浮窗拖动入口）。
        c.fillRect(x, y, w, DOCK_HEADER_H, colors.surface_container_low);
        regions.push(
            PointerRegion::new(rg(RG_FLOAT_TITLE, idx), (x, y, w, DOCK_HEADER_H))
                .withZ(10),
        );
        let title = panelTitleOf(&self.registry(), active);
        let shown = truncateText(&title, 12.0, (w - 72.0).max(40.0));
        c.drawText(x + 10.0, y + (DOCK_HEADER_H - 12.0) / 2.0, &shown, 12.0, colors.on_surface);

        // 右上两键：回靠 / 关闭。
        let by = y + (DOCK_HEADER_H - 24.0) / 2.0;
        let redock_rect = (x + w - 48.0, by, 24.0, 24.0);
        let close_rect = (x + w - 24.0, by, 24.0, 24.0);
        regions.push(
            PointerRegion::new(
                rg(RG_FLOAT_REDOCK, idx),
                (redock_rect.0, redock_rect.1, redock_rect.2, redock_rect.3),
            )
            .withZ(10),
        );
        let ic = colors.on_surface_variant;
        c.strokeLine(
            redock_rect.0 + 7.0,
            redock_rect.1 + 17.0,
            redock_rect.0 + 17.0,
            redock_rect.1 + 7.0,
            ic,
            1.4,
        );
        c.strokeLine(
            redock_rect.0 + 9.5,
            redock_rect.1 + 7.0,
            redock_rect.0 + 17.0,
            redock_rect.1 + 7.0,
            ic,
            1.4,
        );
        c.strokeLine(
            redock_rect.0 + 17.0,
            redock_rect.1 + 7.0,
            redock_rect.0 + 17.0,
            redock_rect.1 + 14.5,
            ic,
            1.4,
        );
        regions.push(
            PointerRegion::new(
                rg(RG_FLOAT_CLOSE, idx),
                (close_rect.0, close_rect.1, close_rect.2, close_rect.3),
            )
            .withZ(10),
        );
        let s = 8.0;
        let (qcx, qcy) = (close_rect.0 + close_rect.2 / 2.0, close_rect.1 + close_rect.3 / 2.0);
        c.strokeLine(qcx - s / 2.0, qcy - s / 2.0, qcx + s / 2.0, qcy + s / 2.0, ic, 1.2);
        c.strokeLine(qcx - s / 2.0, qcy + s / 2.0, qcx + s / 2.0, qcy - s / 2.0, ic, 1.2);

        // 活动组标签条 + 内容（浮动窗固定顶部条，不读取标签条偏好）。
        let items: Vec<PanelId> = match find_group(&f.root, active) {
            Some(DockNode::Tabs { tabs, .. }) => tabs.iter().flat_map(|t| t.collect_ids()).collect(),
            Some(DockNode::Leaf { dockable_id, .. }) => vec![dockable_id],
            _ => f.items(),
        };
        let bar_rect = (x, y + DOCK_HEADER_H, w, DOCK_HEADER_H);
        self.renderTabBar(bar_rect, &items, active, geom, regions, c);
        let content_y = y + DOCK_HEADER_H * 2.0;
        let content_h = (h - DOCK_HEADER_H * 2.0).max(0.0);
        c.fillRect(x, content_y, w, content_h, colors.surface);
        self.callPanel(active, (x, content_y, w, content_h));

        // 八向缩放手柄（mask：L=1 / R=2 / T=4 / B=8；payload = idx*16 + mask）。
        let e = 5.0;
        let handles: [(u32, f32, f32, f32, f32); 8] = [
            (1, x, y, e, h),
            (2, x + w - e, y, e, h),
            (4, x, y, w, e),
            (8, x, y + h - e, w, e),
            (5, x, y, e, e),
            (6, x + w - e, y, e, e),
            (9, x, y + h - e, e, e),
            (10, x + w - e, y + h - e, e, e),
        ];
        for (mask, hx, hy, hw, hh) in handles {
            geom.resizes.push(ResizeGeom {
                lead: active,
                x0: x,
                y0: y,
                w0: w,
                h0: h,
            });
            let region = rg(RG_RESIZE, idx * 16 + mask);
            regions.push(PointerRegion::new(region, (hx, hy, hw, hh)).withZ(10));
            // VS：悬停 / 按下的缩放边显示主色手柄提示（过去只注册 region 无视觉）。
            let hot_edge = self.hot().float_edge == region || self.hot().pressed == region;
            if hot_edge {
                let cx = hx + hw / 2.0;
                let cy = hy + hh / 2.0;
                let grip = withAlpha(colors.accent, self.theme().hover_alpha + 0.25);
                if hw > hh {
                    c.fillRect(cx - 6.0, cy - 1.0, 12.0, 2.0, grip);
                } else {
                    c.fillRect(cx - 1.0, cy - 6.0, 2.0, 12.0, grip);
                }
            }
        }

        geom.floats.push(FloatGeom { lead: active, window: f.id });
    }

    /// 自动隐藏边条：每个隐藏组一条贴边条，组内面板排成竖/横文字段。
    /// 悬停滑出（peek）与点击钉回在事件层处理。
    fn renderEdgeStrips(
        &self,
        hidden: &[HiddenPanel],
        geom: &mut DockGeom,
        regions: &mut Vec<PointerRegion>,
        c: &mut Composer,
    ) {
        if hidden.is_empty() {
            return;
        }
        let colors = DockColors::load(&self.theme());
        let th = self.theme();
        let hot = self.hot();
        let (x, y, w, h) = geom.root;
        let t = th.strip_thickness;
        for hp in hidden {
            let (sx, sy, sw, sh) = match hp.edge {
                DockEdge::Left => (x, y, t, h),
                DockEdge::Right => (x + w - t, y, t, h),
                DockEdge::Top => (x, y, w, t),
                DockEdge::Bottom => (x, y + h - t, w, t),
            };
            c.fillRect(sx, sy, sw, sh, colors.surface_container);
            match hp.edge {
                DockEdge::Left => c.fillRect(sx + sw - 1.0, sy, 1.0, sh, withAlpha(colors.accent, 0.55)),
                DockEdge::Right => c.fillRect(sx, sy, 1.0, sh, withAlpha(colors.accent, 0.55)),
                DockEdge::Top => c.fillRect(sx, sy + sh - 1.0, sw, 1.0, withAlpha(colors.accent, 0.55)),
                DockEdge::Bottom => c.fillRect(sx, sy, sw, 1.0, withAlpha(colors.accent, 0.55)),
            }
            let vertical = matches!(hp.edge, DockEdge::Left | DockEdge::Right);
            let base = if vertical { sh } else { sw };
            let seg = (base / hp.items.len() as f32).max(20.0);
            for (i, &id) in hp.items.iter().enumerate() {
                let idx = geom.strips.len() as u32;
                let (rx, ry, rw, rh) = if vertical {
                    (sx, sy + i as f32 * seg, sw, seg)
                } else {
                    (sx + i as f32 * seg, sy, seg, sh)
                };
                geom.strips.push(id);
                regions.push(
                    PointerRegion::new(rg(RG_STRIP_TAB, idx), (rx, ry, rw, rh)).withZ(8),
                );
                let hovered = hot.strip == id;
                if hovered {
                    c.fillRect(rx, ry, rw, rh, colors.accent_container);
                }
                let title = panelTitleOf(&self.registry(), id);
                let color = colors.on_surface;
                if vertical {
                    // 竖排：逐字符下排（DrawCmd 无旋转文本）。
                    let chars: Vec<char> = title
                        .chars()
                        .take(((((rh - 10.0) / 12.0) as usize).max(1)).min(24))
                        .collect();
                    let total = chars.len() as f32 * 12.0;
                    let mut cy = ry + (rh - total) / 2.0;
                    for ch in chars {
                        let one = ch.to_string();
                        c.drawText(rx + (rw - textW(&one, 12.0)) / 2.0, cy, &one, 12.0, color);
                        cy += 12.0;
                    }
                } else {
                    let shown = truncateText(&title, 12.0, (rw - 12.0).max(12.0));
                    c.drawText(rx + 6.0, ry + (rh - 12.0) / 2.0, &shown, 12.0, color);
                }
            }
        }
    }

    /// 滑出预览（peek）：边条项悬停 / 点击时整组滑出。无动画直接落位
    /// （DrawCmd 模型无帧驱动）；dismiss 遮罩在 peek 之外挖洞，保证
    /// peek 内容的命中区不被遮罩盖住。
    #[allow(clippy::too_many_arguments)]
    fn renderPeek(
        &self,
        pid: PanelId,
        ax: f32,
        ay: f32,
        aw: f32,
        ah: f32,
        geom: &mut DockGeom,
        regions: &mut Vec<PointerRegion>,
        c: &mut Composer,
    ) {
        let m = self.model();
        let Some(hp) = m.hidden.iter().find(|h| h.items.contains(&pid)) else {
            return;
        };
        let colors = DockColors::load(&self.theme());
        let th = self.theme();
        let vertical = matches!(hp.edge, DockEdge::Left | DockEdge::Right);
        let (pw, ph) = if vertical {
            ((aw * 0.30).clamp(240.0, 420.0), ah)
        } else {
            (aw, (ah * 0.32).clamp(180.0, 360.0))
        };
        let (px, py) = match hp.edge {
            DockEdge::Left => (ax + th.strip_thickness, ay),
            DockEdge::Right => (ax + aw - pw - th.strip_thickness, ay),
            DockEdge::Top => (ax, ay + th.strip_thickness),
            DockEdge::Bottom => (ax, ay + ah - ph - th.strip_thickness),
        };
        if pw <= 0.0 || ph <= 0.0 {
            return;
        }

        // dismiss 遮罩：peek 之外的 4 条带（payload 0 = 收起 peek）。
        let bands = [
            (ax, ay, (px - ax).max(0.0), ah),
            (px + pw, ay, (ax + aw - px - pw).max(0.0), ah),
            (px, ay, pw, (py - ay).max(0.0)),
            (px, py + ph, pw, (ay + ah - py - ph).max(0.0)),
        ];
        for (bx, by, bw, bh) in bands {
            if bw > 0.0 && bh > 0.0 {
                c.fillRect(bx, by, bw, bh, [0.0, 0.0, 0.0, 0.12]);
                regions.push(
                    PointerRegion::new(rg(RG_DISMISS, 0), (bx, by, bw, bh)).withZ(15),
                );
            }
        }

        // peek 面板本体：整组渲染（复用标签组 → 标签条可交互）。
        let node = tabs_group(&self.nodeIds(), &hp.items, hp.active);
        self.renderPanelGroup(&node, px, py, pw, ph, WINDOW_MAIN, geom, regions, c);
        c.strokeRect(px, py, pw, ph, colors.accent, 1.0);
    }

    /// VS 指南装饰（内罗盘 / 外十字）：底座 + 方向图标，命中格染 accent。
    fn drawGuideCompass(
        &self,
        c: &mut Composer,
        colors: &DockColors,
        guides: &[(DockDirection, DockRect)],
        hit: Option<DockDirection>,
    ) {
        for (dir, r) in guides {
            let (x, y, w, h) = *r;
            let is_hit = hit == Some(*dir);
            c.fillRRect(
                x,
                y,
                w,
                h,
                3.0,
                if is_hit { colors.accent } else { withAlpha(colors.surface, 0.88) },
            );
            c.strokeRect(x, y, w, h, if is_hit { colors.accent } else { colors.outline_variant }, 1.0);
            let icon = if is_hit { colors.on_accent } else { colors.on_surface_variant };
            self.drawGuideArrow(c, *dir, x, y, w, h, icon);
        }
    }

    /// 方向图标：点 + 短线（DrawCmd 无路径绘制，方块近似）。
    fn drawGuideArrow(
        &self,
        c: &mut Composer,
        dir: DockDirection,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: Color,
    ) {
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        match dir {
            DockDirection::Center => c.dot(cx, cy, 3.2, color),
            DockDirection::North => {
                c.dot(cx, cy - 2.5, 1.2, color);
                c.strokeLine(cx, cy - 0.5, cx, cy + 3.0, color, 1.6);
            }
            DockDirection::South => {
                c.strokeLine(cx, cy - 3.0, cx, cy + 0.5, color, 1.6);
                c.dot(cx, cy + 2.5, 1.2, color);
            }
            DockDirection::West => {
                c.dot(cx - 2.5, cy, 1.2, color);
                c.strokeLine(cx - 0.5, cy, cx + 3.0, cy, color, 1.6);
            }
            DockDirection::East => {
                c.strokeLine(cx - 3.0, cy, cx + 0.5, cy, color, 1.6);
                c.dot(cx + 2.5, cy, 1.2, color);
            }
        }
    }

    /// 拖放反馈：落点预览 + VS 双十字指南 + 标签插入光标。
    /// 浮窗拖动的 ghost 反馈在 [`Self::renderFloating`] 内渲染（半透明 + accent 边框）。
    #[allow(clippy::too_many_arguments)]
    fn renderDragOverlay(
        &self,
        d: &DockDragUi,
        ax: f32,
        ay: f32,
        aw: f32,
        ah: f32,
        c: &mut Composer,
    ) {
        let _ = (ax, ay, aw, ah);
        let th = self.theme();
        if !d.moved || d.source.is_none() {
            return;
        }
        let colors = DockColors::load(&self.theme());

        // 命中指南的落点预览（半区 / 整组；Center = 整组高亮）。
        if let (Some(rect), Some(dir)) = (d.target_rect, d.direction) {
            let (px, py, pw, ph) = dock_preview_rect(rect, dir);
            c.fillRect(px, py, pw, ph, withAlpha(colors.accent, 0.14));
            c.strokeRect(px, py, pw, ph, colors.accent, 1.5);
        }

        // 内层罗盘 / 外侧十字（命中格染 accent）。
        match d.guide {
            Some(DockGuide::Inner { .. }) => {
                if let Some(rect) = d.target_rect {
                    self.drawGuideCompass(c, &colors, &dock_inner_guides(rect, &th), d.direction);
                }
            }
            Some(DockGuide::Outer { .. }) => {
                self.drawGuideCompass(c, &colors, &dock_outer_guides(d.container_rect, &th), d.direction);
            }
            _ => {}
        }

        // 标签插入光标（accent 竖线 + 顶帽）。
        if let Some((cx, bar_rect)) = d.caret {
            let (_, by, _, bh) = bar_rect;
            c.fillRect(cx - 1.5, by, 3.0, bh, colors.accent);
            c.fillRect(cx - 3.5, by, 7.0, 3.0, colors.accent);
        }
    }

    /// 右键上下文菜单：dismiss 遮罩（payload 1）+ 动作列表（payload = 动作码）。
    /// 点击动作由事件层执行。
    fn renderContextMenu(
        &self,
        pid: PanelId,
        mx: f32,
        my: f32,
        regions: &mut Vec<PointerRegion>,
        c: &mut Composer,
    ) {
        let items = self.menuActions(pid);
        if items.is_empty() {
            return;
        }
        let colors = DockColors::load(&self.theme());
        let row_h = 26.0;
        let mut mw = 120.0f32;
        for (_, label) in &items {
            mw = mw.max(textW(label, 12.0) + 28.0);
        }
        let mh = items.len() as f32 * row_h + 8.0;

        // 遮罩盖住整个停靠区：点击任意处关闭菜单。
        let (rx, ry, rw, rh) = self.geom(|g| g.root);
        c.fillRect(rx, ry, rw, rh, [0.0, 0.0, 0.0, 0.01]);
        regions.push(
            PointerRegion::new(rg(RG_DISMISS, 1), (rx, ry, rw, rh)).withZ(25),
        );

        c.fillRRect(mx, my, mw, mh, 4.0, colors.surface);
        c.strokeRect(mx, my, mw, mh, colors.outline_variant, 1.0);
        let mut iy = my + 4.0;
        for (action, label) in &items {
            if *action == MENU_SEPARATOR {
                c.fillRect(mx + 6.0, iy + row_h / 2.0 - 0.5, mw - 12.0, 1.0, colors.outline_variant);
            } else {
                regions.push(
                    PointerRegion::new(
                        rg(RG_MENU_ITEM, *action),
                        (mx + 2.0, iy, mw - 4.0, row_h),
                    )
                    .withZ(26),
                );
                c.drawText(mx + 14.0, iy + (row_h - 12.0) / 2.0, label, 12.0, colors.on_surface);
            }
            iy += row_h;
        }
    }

    /// 标签条「▾ 全部面板」下拉：dismiss 遮罩（payload 2）+ 组内面板列表
    /// （payload = 组内下标，点击激活该标签）。
    fn renderTabDropdown(
        &self,
        drop: (PanelId, f32, f32),
        regions: &mut Vec<PointerRegion>,
        c: &mut Composer,
    ) {
        let (lead, dx, dy) = drop;
        let group = self.groupOf(lead);
        if group.is_empty() {
            return;
        }
        let colors = DockColors::load(&self.theme());
        let row_h = 24.0;
        let mut mw = 140.0f32;
        for &id in &group {
            mw = mw.max(textW(&panelTitleOf(&self.registry(), id), 12.0) + 44.0);
        }
        let mh = group.len() as f32 * row_h + 8.0;
        let active = self.geom(|g| {
            g.bars.iter().find(|b| b.ids.contains(&lead)).map(|b| b.active)
        });

        let (rx, ry, rw, rh) = self.geom(|g| g.root);
        c.fillRect(rx, ry, rw, rh, [0.0, 0.0, 0.0, 0.01]);
        regions.push(
            PointerRegion::new(rg(RG_DISMISS, 2), (rx, ry, rw, rh)).withZ(25),
        );

        c.fillRRect(dx, dy, mw, mh, 4.0, colors.surface);
        c.strokeRect(dx, dy, mw, mh, colors.outline_variant, 1.0);
        let mut iy = dy + 4.0;
        for (i, &id) in group.iter().enumerate() {
            let is_active = active == Some(id);
            if is_active {
                c.fillRect(dx + 2.0, iy, mw - 4.0, row_h, colors.accent_container);
            }
            regions.push(
                PointerRegion::new(
                    rg(RG_DROPDOWN_ITEM, i as u32),
                    (dx + 2.0, iy, mw - 4.0, row_h),
                )
                .withZ(26),
            );
            if is_active {
                c.dot(dx + 12.0, iy + row_h / 2.0, 2.2, colors.accent);
            }
            c.drawText(
                dx + 22.0,
                iy + (row_h - 12.0) / 2.0,
                &panelTitleOf(&self.registry(), id),
                12.0,
                if is_active { colors.on_accent_container } else { colors.on_surface },
            );
            iy += row_h;
        }
    }
}

// ══════════════════════════ 组合入口 ══════════════════════════

/// 停靠主题的祖先入口：包住内容树，后代 [`DockArea`] 经 `currentLocal` 读取。
///
/// 主题不属于停靠状态，也不回写状态；祖先换值即触发后代重组。
#[allow(non_snake_case)]
#[composable]
pub fn DockTheme(state: DockState, theme: DockingTheme, content: impl FnOnce()) {
    rustmp_call!(CompositionLocalProvider, state.localDockingTheme(), theme, content);
}

/// `(x, y, width, height)` 为停靠容器在窗口中的矩形（rustmp 的 UI 模型是
/// 绝对坐标参数式，对齐 material3 的 `Surface(Modifier::new().offset(x, y).size(width, height), …)`）。
/// 每趟组合重建 [`DockState`] 的几何表与命中区，事件回调读到的是本趟结果。
#[allow(non_snake_case)]
#[composable]
pub fn DockArea(modifier: Modifier, state: DockState) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    DockAreaImpl::compose(state, x, y, width, height, &mut composer);
}

struct DockAreaImpl;

impl DockAreaImpl {
    fn compose(
        state: DockState,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        c: &mut Composer,
    ) {
        let _ = c.addNode("dock_area");
        let m = state.model();
        let d = state.drag();
        let menu = state.menu();
        let tab_dropdown = state.tabDropdown();
        // 主题由祖先经 CompositionLocalProvider 提供；组合期读一次，写入会话
        // 快照供事件期几何/命中回调使用（控件内部自洽，不依赖组合上下文）。
        let th = currentLocal(state.localDockingTheme());
        state.applyTheme(th);
        let colors = DockColors::load(&th);

        // 每趟组合重建几何表与区域表。
        let mut geom = DockGeom { root: (x, y, width, height), ..Default::default() };
        let mut regions: Vec<PointerRegion> = Vec::new();

        // 中央内容区自动缩小（VS 语义）：有边条的边让出一条厚度。
        let (mut pl, mut pt, mut pr, mut pb) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for h in &m.hidden {
            match h.edge {
                DockEdge::Left => pl = th.strip_thickness,
                DockEdge::Right => pr = th.strip_thickness,
                DockEdge::Top => pt = th.strip_thickness,
                DockEdge::Bottom => pb = th.strip_thickness,
            }
        }
        let cx = x + pl;
        let cy = y + pt;
        let cw = (width - pl - pr).max(0.0);
        let ch = (height - pt - pb).max(0.0);

        // 主树 / 最大化 / 空态。
        if let Some(mid) = m.maximized {
            state.renderPanelGroup(
                &tabs_group(&state.nodeIds(), &[mid], mid),
                cx,
                cy,
                cw,
                ch,
                WINDOW_MAIN,
                &mut geom,
                &mut regions,
                c,
            );
        } else if let Some(root) = &m.root {
            state.renderNode(root, &[], cx, cy, cw, ch, WINDOW_MAIN, &mut geom, &mut regions, c);
        } else {
            c.fillRect(cx, cy, cw, ch, colors.surface);
            let hint = "所有面板已关闭";
            c.drawText(
                cx + (cw - textW(hint, 13.0)) / 2.0,
                cy + ch / 2.0 - 6.5,
                hint,
                13.0,
                colors.on_surface_variant,
            );
        }

        // 浮动窗口（后画 → 覆盖主布局之上）。
        for f in &m.floating {
            state.renderFloating(f, &mut geom, &mut regions, c);
        }

        // 自动隐藏边条。
        state.renderEdgeStrips(&m.hidden, &mut geom, &mut regions, c);

        // 滑出预览（peek）：遮罩 + 整组滑出面板。
        if let Some(pid) = m.expanded {
            state.renderPeek(pid, x, y, width, height, &mut geom, &mut regions, c);
        }

        // 拖放反馈：落点预览 + VS 双十字 + 幽灵窗口。
        state.renderDragOverlay(&d, x, y, width, height, c);

        // 右键上下文菜单。
        if let Some(pid) = menu.panel {
            state.renderContextMenu(pid, menu.x, menu.y, &mut regions, c);
        }

        // 标签条「▾ 全部面板」下拉。
        if let Some(drop) = tab_dropdown {
            state.renderTabDropdown(drop, &mut regions, c);
        }

        // 提交几何与区域表（事件回调读的是本趟结果）。
        state.commitFrame(geom, regions);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docking::dock_model::DockingTheme;

    #[test]
    fn dock_palette_follows_dark_theme() {
        let dark_theme = DockingTheme::standard().withDark(true);
        let dark = DockColors::load(&dark_theme);
        assert!(dark.surface[0] < 0.2);
        assert!(dark.on_surface[0] > 0.8);
        let light_theme = DockingTheme::standard();
        let light = DockColors::load(&light_theme);
        assert!(light.surface[0] > 0.9);
        assert!(light.on_surface[0] < 0.2);
    }
}
