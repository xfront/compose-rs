//! 停靠运行时模型与状态机 —— 对齐 compose-docking 的 `state/DockState.kt` 与
//! 参考实现的 `DockModel` / `DockState` 段。
//!
//! * [`DockModel`]：全部停靠状态（主树 + 自动隐藏 + 浮动窗口 + 最大化），存在单个
//!   [`MutableState`] 里，值整体替换即触发重组。
//! * [`DockState`]：`Clone` 句柄包（模型 + 面板注册表 / 节点 id 生成器 + 渲染交互
//!   会话 + 拖拽 UI + 菜单 + 设置 + 活动面板 + 命名布局），可安全被 `'static` 回调
//!   捕获；渲染与交互职责在 `dock_ui.rs` 中以 `impl DockState` 提供，
//!   不存在任何进程级单例或全局函数。
//! * MVI：全部布局变更是 [`DockIntent`]，经 [`reduce`]（纯函数，见 `dock_intent.rs`）
//!   归约到模型；本文件的公开方法只是 `dispatch` 薄壳。
//!
//! 语义对齐参考实现：`restore_from_edge` 仅在当前树恰为「原树减本组」时整树还原；
//! `mdl2` 存档的浮动行携带窗口 id 与整棵树。

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rustmp_runtime::prelude::{mutableStateOf, remember, MutableState};

use crate::docking::dock_intent::{reduce, DockIntent, DockOutcome};
use crate::docking::dock_model::{
    AnchorId, DockableOptions, DockDirection, DockNodeId, DockRect, DockRegion, DockTarget,
    DockingSettings, DockingTheme, NodeIdGenerator, PanelId, WindowBounds, WindowId, WINDOW_MAIN,
};
use crate::docking::dock_ui::{newUiSession, DockStateUi};
use crate::docking::dock_node::{
    parse_dock_layout, prune_node, remap_container, serialize_dock_node, tabs_group, DockEdge,
    DockNode, SavedTreePosition,
};
use crate::docking::dock_registry::DockRegistry;

// ══════════════════════════════ VS 停靠指南 ══════════════════════════════

/// VS 式停靠指南（dock guide）：拖拽期间**只有命中指南才投放**，
/// 而不是按目标矩形的五分区盲判——这是 VS 停靠手感的核心。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockGuide {
    /// 悬停目标组中心的 5 向罗盘（中心 = 并入标签组）。
    Inner { target: PanelId, dir: DockDirection },
    /// 主窗口四边的外侧指南（整窗分割，VS 的外圈菱形）。
    Outer { dir: DockDirection },
    /// 落在某组标签条上：作为标签插入到 `index`（同组即重排）。
    Tab { lead: PanelId, index: usize },
}

impl DockGuide {
    /// 指南对应的分割方向（`Tab` 视为中心）。
    pub fn direction(self) -> DockDirection {
        match self {
            DockGuide::Inner { dir, .. } | DockGuide::Outer { dir } => dir,
            DockGuide::Tab { .. } => DockDirection::Center,
        }
    }
}

/// 组内 5 向罗盘的指南矩形（中心格 + 四向格）。
pub fn dock_inner_guides(r: DockRect, th: &DockingTheme) -> [(DockDirection, DockRect); 5] {
    let (x, y, w, h) = r;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let s = th.guide_size;
    let step = s + th.guide_gap;
    [
        (DockDirection::Center, (cx - s / 2.0, cy - s / 2.0, s, s)),
        (DockDirection::North, (cx - s / 2.0, cy - step - s / 2.0, s, s)),
        (DockDirection::South, (cx - s / 2.0, cy + step - s / 2.0, s, s)),
        (DockDirection::West, (cx - step - s / 2.0, cy - s / 2.0, s, s)),
        (DockDirection::East, (cx + step - s / 2.0, cy - s / 2.0, s, s)),
    ]
}

/// 主窗口四边外侧指南：贴边中点，向内缩进半个指南。
pub fn dock_outer_guides(r: DockRect, th: &DockingTheme) -> [(DockDirection, DockRect); 4] {
    let (x, y, w, h) = r;
    let s = th.guide_size;
    let m = s / 2.0 + 6.0;
    [
        (DockDirection::West, (x + m - s / 2.0, y + h / 2.0 - s / 2.0, s, s)),
        (DockDirection::East, (x + w - m - s / 2.0, y + h / 2.0 - s / 2.0, s, s)),
        (DockDirection::North, (x + w / 2.0 - s / 2.0, y + m - s / 2.0, s, s)),
        (DockDirection::South, (x + w / 2.0 - s / 2.0, y + h - m - s / 2.0, s, s)),
    ]
}

/// 指南命中（带容差，容差取主题 `guide_pad`）。
pub fn dock_guide_hit(
    guides: &[(DockDirection, DockRect)],
    x: f32,
    y: f32,
    th: &DockingTheme,
) -> Option<DockDirection> {
    let p = th.guide_pad;
    guides.iter().find_map(|(dir, r)| {
        if x >= r.0 - p && x <= r.0 + r.2 + p && y >= r.1 - p && y <= r.1 + r.3 + p {
            Some(*dir)
        } else {
            None
        }
    })
}

// ══════════════════════════════ 交互瞬时状态 ══════════════════════════════

/// 拖拽期间的 UI 反馈（全字段 `Copy`，存于独立 `MutableState`）。
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DockDragUi {
    /// 被拖面板（`None` = 无拖拽）。
    pub source: Option<PanelId>,
    pub start_x: f32,
    pub start_y: f32,
    pub x: f32,
    pub y: f32,
    /// 是否已越过拖拽阈值（进入正式拖拽）。
    pub moved: bool,
    /// 悬停目标面板。
    pub target: Option<PanelId>,
    pub direction: Option<DockDirection>,
    /// 预览基准矩形（Inner = 目标组矩形，Outer = 主窗口矩形，Tab = 标签条矩形）。
    pub target_rect: Option<DockRect>,
    /// 停靠容器（DockArea 内容区）的真实矩形：判定期缓存、渲染期读取。
    pub container_rect: DockRect,
    /// 指针落在容器外缘停靠带时记录的根级方向。
    pub root_direction: Option<DockDirection>,
    /// 命中的 VS 指南（`None` = 悬停处不可投放）。
    pub guide: Option<DockGuide>,
    /// 标签条插入光标位置 `(x, bar_rect)`，仅 `Tab` 指南时有值。
    pub caret: Option<(f32, DockRect)>,
}

impl DockDragUi {
    /// 无拖拽的初始态。
    pub fn idle() -> Self {
        DockDragUi {
            source: None,
            start_x: 0.0,
            start_y: 0.0,
            x: 0.0,
            y: 0.0,
            moved: false,
            target: None,
            direction: None,
            target_rect: None,
            container_rect: (0.0, 0.0, 0.0, 0.0),
            root_direction: None,
            guide: None,
            caret: None,
        }
    }
}

/// 右键上下文菜单状态。
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DockContextMenu {
    pub panel: Option<PanelId>,
    pub x: f32,
    pub y: f32,
}

impl DockContextMenu {
    fn idle() -> Self {
        DockContextMenu { panel: None, x: 0.0, y: 0.0 }
    }
}

/// 标签条「全部面板」下拉状态：`(当前活动面板, 屏幕 x, 屏幕 y)`。
pub type DockTabDropdown = Option<(PanelId, f32, f32)>;

/// 当前浮层：右键菜单与标签下拉互斥，合并为一个响应式槽。
#[derive(Clone, Copy, PartialEq, Debug)]
enum DockOverlay {
    None,
    ContextMenu(DockContextMenu),
    TabDropdown(PanelId, f32, f32),
}

// ══════════════════════════════ 状态模型 ══════════════════════════════

/// 自动隐藏到某边缘的整组面板。
#[derive(Clone, Debug)]
pub struct HiddenPanel {
    /// 隐藏到的边缘。
    pub edge: DockEdge,
    /// 组内面板 id（顺序保持）。
    pub items: Vec<PanelId>,
    /// 隐藏时的活动面板。
    pub active: PanelId,
    /// 恢复位置（兄弟面板 + 相对方向 + 当时的分割比例）。
    pub saved: Option<SavedTreePosition>,
    /// 隐藏前的完整主树。仅靠 `saved.sibling` 恢复会在嵌套布局里递归到错误层级，
    /// 故内存态优先整树还原；不参与序列化与相等性比较。
    pub tree_before: Option<DockNode>,
}

impl PartialEq for HiddenPanel {
    fn eq(&self, other: &Self) -> bool {
        self.edge == other.edge
            && self.items == other.items
            && self.active == other.active
            && self.saved == other.saved
    }
}

/// 浮动窗口（对齐 KT `DockWindow(kind=Floating)`：与主窗口**同构**的布局树）。
///
/// `id` 是该浮动窗口的 [`WindowId`]，与 KT 的浮动窗口模型一一对应
/// （一个浮动组 = 一个浮动窗口）。布局树与主窗口一致支持分割嵌套——跨窗口停靠
/// 因此可以落边区域（在浮动窗口内分割），而不是只能并标签。
#[derive(Clone, PartialEq, Debug)]
pub struct FloatingPanel {
    /// 浮动窗口 id（自 1 递增，`0` 留给主窗口）。
    pub id: WindowId,
    /// 浮动窗口布局树（非空；单面板时为单成员标签组）。
    pub root: DockNode,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// 回靠位置（浮动前在主树中的位置）。
    pub saved: Option<SavedTreePosition>,
}

impl FloatingPanel {
    /// 由扁平标签组构造（兼容旧模型/测试/存档路径）。
    pub fn from_items(
        ids: &NodeIdGenerator,
        id: WindowId,
        items: Vec<PanelId>,
        active: PanelId,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        saved: Option<SavedTreePosition>,
    ) -> Self {
        let root = tabs_group(ids, &items, active);
        FloatingPanel { id, root, x, y, w, h, saved }
    }

    /// 组内全部面板 id。
    pub fn items(&self) -> Vec<PanelId> {
        self.root.collect_ids()
    }

    /// 活动面板（无选中时取第一个）。
    pub fn active(&self) -> PanelId {
        self.root
            .active_panel()
            .or_else(|| self.root.first_id())
            .unwrap_or(0)
    }

    /// 是否包含某面板。
    pub fn contains(&self, id: PanelId) -> bool {
        self.root.collect_ids().contains(&id)
    }
}

/// 全部停靠状态（存在单个 `MutableState` 里，值整体替换即触发重组）。
#[derive(Clone, PartialEq, Debug)]
pub struct DockModel {
    /// 主窗口布局树（`None` = 空窗口）。
    pub root: Option<DockNode>,
    /// 自动隐藏组。
    pub hidden: Vec<HiddenPanel>,
    /// 浮动窗口列表。
    pub floating: Vec<FloatingPanel>,
    /// 正在最大化的面板。
    pub maximized: Option<PanelId>,
    /// 最大化前的整树快照。
    pub saved_before_maximize: Option<DockNode>,
    /// 自动隐藏面板的滑出预览（peek）。
    pub expanded: Option<PanelId>,
}

impl DockModel {
    /// 以给定主树构造（其余为空）。
    pub fn new(root: DockNode) -> Self {
        DockModel {
            root: Some(root),
            hidden: Vec::new(),
            floating: Vec::new(),
            maximized: None,
            saved_before_maximize: None,
            expanded: None,
        }
    }

    /// 空模型。
    pub fn empty() -> Self {
        DockModel {
            root: None,
            hidden: Vec::new(),
            floating: Vec::new(),
            maximized: None,
            saved_before_maximize: None,
            expanded: None,
        }
    }

    /// 布局树 + hidden + floating 中所有面板 id（升序去重）。
    pub fn all_ids(&self) -> Vec<PanelId> {
        let mut v = self.root.as_ref().map(|r| r.collect_ids()).unwrap_or_default();
        for h in &self.hidden {
            v.extend(h.items.iter().copied());
        }
        for f in &self.floating {
            v.extend(f.items());
        }
        v.sort_unstable();
        v.dedup();
        v
    }
}

// ══════════════════════════════ 状态句柄 ══════════════════════════════

/// 停靠状态句柄 —— 模型 / 面板注册表 / 渲染交互会话的**唯一入口**。
///
/// `MutableState` 字段是 32 位 id 句柄，UI 会话与节点 id 生成器经 `Rc` 共享，
/// 故 `Clone` 只是复制句柄，可被 `'static` 手势闭包捕获。瞬时 UI 状态按订阅粒度
/// 收敛：悬停反馈归 UI 会话的单一 `hot` 槽、菜单/下拉归单一 `overlay` 槽、
/// 双击时间戳与互斥拖拽会话归 `DockInput`。渲染交互会话、注册表、id 生成器
/// 均归本类型自有：组合期由 [`rememberDockState`] 记住，事件期用同一句柄转发事件。
#[derive(Clone)]
pub struct DockState {
    model: MutableState<DockModel>,
    /// 面板注册表（响应式：改标题 / 注册面板会触发重组）。
    registry: MutableState<DockRegistry>,
    /// 节点 id 生成器（`Rc<Cell<u32>>` 共享计数，克隆同源递增）。
    node_ids: NodeIdGenerator,
    drag: MutableState<DockDragUi>,
    /// 当前浮层（右键菜单 / 标签下拉互斥）。
    overlay: MutableState<DockOverlay>,
    settings: MutableState<DockingSettings>,
    /// 最近聚焦的面板（KT `DockState.active_dockable_id`）。
    active: MutableState<Option<PanelId>>,
    /// 具名布局快照（KT `NamedLayouts`）。
    named: MutableState<HashMap<String, DockModel>>,
    /// 渲染与交互会话（几何 / 指针路由 / 主题 local / 拖拽会话）。
    pub(crate) ui: Rc<DockStateUi>,
}

impl DockState {
    /// 创建停靠状态句柄（组合外 / 测试可用；内部创建 `MutableState` 与
    /// `CompositionLocal`，须在 `ComposeContext::new()` 之后调用）。
    ///
    /// 组合期标准入口是 [`rememberDockState`]（注册面板 + 初始布局 + 记忆一步完成）。
    /// 组合外可先 `new(DockModel::empty())`，再 `registerPanel` 与 `reset`。
    pub fn new(initial: DockModel) -> DockState {
        let seed_active = initial.root.as_ref().and_then(|r| r.first_id());
        DockState {
            model: mutableStateOf(initial),
            registry: mutableStateOf(DockRegistry::new()),
            node_ids: NodeIdGenerator::new(),
            drag: mutableStateOf(DockDragUi::idle()),
            overlay: mutableStateOf(DockOverlay::None),
            settings: mutableStateOf(DockingSettings::default()),
            active: mutableStateOf(seed_active),
            named: mutableStateOf(HashMap::new()),
            ui: Rc::new(newUiSession()),
        }
    }

    /// MVI dispatch：快照模型与注册表 → 纯 `reduce` → 写回 + 应用副作用。
    fn dispatch(&self, intent: DockIntent) -> DockOutcome {
        let reg = self.registry.get();
        let mut m = self.model();
        let out = reduce(&mut m, &reg, &self.node_ids, intent);
        self.model.set(m);
        if let Some(a) = out.active {
            self.active.set(a);
        }
        out
    }

    // ──────────── 面板注册表 / 节点 id

    /// 注册面板并分配 id（写入注册表状态，组合期订阅者会重组）。
    pub fn registerPanel(
        &self,
        title: &str,
        options: DockableOptions,
        content: Rc<dyn Fn(DockRect)>,
    ) -> PanelId {
        let mut reg = self.registry.get();
        let id = reg.register(title, options, content);
        self.registry.set(reg);
        id
    }

    /// 面板注册表快照。
    pub fn registry(&self) -> DockRegistry {
        self.registry.get()
    }

    /// 节点 id 生成器（与动态树操作同源；克隆共享计数器）。
    pub fn nodeIds(&self) -> NodeIdGenerator {
        self.node_ids.clone()
    }

    /// 覆盖面板显示标题（i18n 场景：标题随语言切换，内容闭包不变）。
    pub fn setPanelTitle(&self, id: PanelId, title: &str) {
        self.registry.update(|r| r.setTitle(id, title));
    }

    /// 调用面板内容闭包（传入面板内容区矩形，窗口绝对坐标）。
    pub fn callPanel(&self, id: PanelId, rect: DockRect) {
        self.registry().callPanel(id, rect);
    }

    /// 分配下一个节点 id（与动态树操作同源递增）。
    pub fn allocNodeId(&self) -> DockNodeId {
        self.node_ids.next()
    }

    // ──────────── 模型读写

    /// 读快照（组合期调用会订阅，状态变化即重组）。
    pub fn model(&self) -> DockModel {
        self.model.get()
    }

    /// 以闭包读模型（组合期调用会订阅）。
    pub fn read<R>(&self, f: impl FnOnce(&DockModel) -> R) -> R {
        f(&self.model.get())
    }

    /// 当前拖拽 UI 状态。
    pub fn drag(&self) -> DockDragUi {
        self.drag.get()
    }

    /// 当前右键菜单状态（浮层为标签下拉时返回空闲菜单）。
    pub fn menu(&self) -> DockContextMenu {
        match self.overlay.get() {
            DockOverlay::ContextMenu(m) => m,
            _ => DockContextMenu::idle(),
        }
    }

    /// 写入拖拽 UI 状态（渲染层事件接线用）。
    pub fn setDrag(&self, d: DockDragUi) {
        self.drag.set(d);
    }

    /// 关闭当前浮层（菜单与下拉共用一份状态，清瞬时 UI 时只写一次）。
    pub(crate) fn closeOverlay(&self) {
        if self.overlay.peek() != DockOverlay::None {
            self.overlay.set(DockOverlay::None);
        }
    }

    /// 打开右键上下文菜单（自动收起标签下拉；`panel = None` 表示空白处）。
    pub fn openMenu(&self, panel: Option<PanelId>, x: f32, y: f32) {
        self.overlay.set(DockOverlay::ContextMenu(DockContextMenu { panel, x, y }));
    }

    /// 关闭右键菜单。
    pub fn closeMenu(&self) {
        if matches!(self.overlay.peek(), DockOverlay::ContextMenu(_)) {
            self.overlay.set(DockOverlay::None);
        }
    }

    /// 打开标签条「▼ 全部面板」下拉（自动收起右键菜单）。
    /// `lead` 为标签组的活动面板，`(x, y)` 为浮层左上角的窗口坐标。
    pub fn openTabDropdown(&self, lead: PanelId, x: f32, y: f32) {
        self.overlay.set(DockOverlay::TabDropdown(lead, x, y));
    }

    /// 关闭标签条下拉。
    pub fn closeTabDropdown(&self) {
        if matches!(self.overlay.peek(), DockOverlay::TabDropdown(..)) {
            self.overlay.set(DockOverlay::None);
        }
    }

    /// 当前标签条下拉状态。
    pub fn tabDropdown(&self) -> DockTabDropdown {
        match self.overlay.get() {
            DockOverlay::TabDropdown(lead, x, y) => Some((lead, x, y)),
            _ => None,
        }
    }

    /// 当前悬停的标签头（0 = 无）；与其余悬停反馈共用 `hot` 响应式槽。
    pub fn hoverTab(&self) -> PanelId {
        self.hot().tab
    }

    /// 设置悬停的标签头（事件期用 `peek` 比较，值不变不标脏）。
    pub fn setHoverTab(&self, id: PanelId) {
        if self.peekHot().tab != id {
            self.setHot(|h| h.tab = id);
        }
    }

    // ──────────── 布局查询

    /// 面板是否停靠在主窗口树中。
    pub fn isDocked(&self, id: PanelId) -> bool {
        self.read(|m| m.root.as_ref().is_some_and(|r| r.collect_ids().contains(&id)))
    }

    /// 面板是否处于自动隐藏。
    pub fn isHidden(&self, id: PanelId) -> bool {
        self.read(|m| m.hidden.iter().any(|h| h.items.contains(&id)))
    }

    /// 面板是否浮动中。
    pub fn isFloating(&self, id: PanelId) -> bool {
        self.read(|m| m.floating.iter().any(|f| f.contains(id)))
    }

    /// 面板是否最大化中。
    pub fn isMaximized(&self, id: PanelId) -> bool {
        self.read(|m| m.maximized == Some(id))
    }

    /// 面板是否在布局中（停靠 / 隐藏 / 浮动都算，对齐 KT `DockState.is_open`）。
    pub fn isOpen(&self, id: PanelId) -> bool {
        self.isDocked(id) || self.isHidden(id) || self.isFloating(id)
    }

    /// 面板所在窗口 id（对齐 KT `DockState.window_of`）：主窗口 = 0，浮动窗口 = 其 id。
    pub fn windowOf(&self, id: PanelId) -> Option<WindowId> {
        self.read(|m| {
            if let Some(f) = m.floating.iter().find(|f| f.contains(id)) {
                return Some(f.id);
            }
            if m.root.as_ref().is_some_and(|r| r.collect_ids().contains(&id)) {
                return Some(WINDOW_MAIN);
            }
            None
        })
    }

    /// `id` 所在标签组的全部成员（主窗口 / 浮动窗口）。
    pub fn groupOf(&self, id: PanelId) -> Vec<PanelId> {
        self.read(|m| {
            m.root
                .as_ref()
                .and_then(|r| crate::docking::dock_node::find_group(r, id).map(|g| g.collect_ids()))
                .or_else(|| {
                    m.floating
                        .iter()
                        .find(|f| f.contains(id))
                        .and_then(|f| crate::docking::dock_node::find_group(&f.root, id).map(|g| g.collect_ids()))
                })
                .unwrap_or_default()
        })
    }

    /// 全部窗口 id（主窗口恒在首位，对齐 KT `layout.windows`）。
    pub fn windowIds(&self) -> Vec<WindowId> {
        let mut out = vec![WINDOW_MAIN];
        out.extend(self.read(|m| m.floating.iter().map(|f| f.id).collect::<Vec<_>>()));
        out
    }

    /// 读取某窗口边界（主窗口返回 `None`）。
    pub fn windowBounds(&self, window: WindowId) -> Option<WindowBounds> {
        self.read(|m| {
            m.floating.iter().find(|f| f.id == window).map(|f| WindowBounds {
                x: f.x,
                y: f.y,
                width: f.w,
                height: f.h,
            })
        })
    }

    // ──────────── 设置 / 活动面板

    /// 当前停靠设置（组合期读取会订阅：改设置即重渲染）。
    pub fn settings(&self) -> DockingSettings {
        self.settings.get()
    }

    /// 替换整份设置。
    pub fn setSettings(&self, s: DockingSettings) {
        self.settings.set(s);
    }

    /// 链式设置（构造期使用）。
    pub fn withSettings(self, s: DockingSettings) -> Self {
        self.setSettings(s);
        self
    }

    /// 最近聚焦的面板（KT `active_dockable_id`）。
    ///
    /// 记录的面板已关闭或从未打开时，回落到布局树里的第一个面板。
    pub fn activeDockable(&self) -> Option<PanelId> {
        let hint = self.active.peek();
        match hint {
            Some(id) if self.isOpen(id) => Some(id),
            _ => self.read(|m| m.root.as_ref().and_then(|r| r.first_id())),
        }
    }

    /// 显式设置活动面板；面板未打开时忽略。
    pub fn setActiveDockable(&self, id: PanelId) {
        if self.isOpen(id) && self.active.peek() != Some(id) {
            self.active.set(Some(id));
        }
    }

    // ──────────── 注册表查询

    /// 该面板能否浮起为独立窗口（已注册且 `options.floatable`）。
    pub fn canFloat(&self, id: PanelId) -> bool {
        self.registry()
            .info(id)
            .map(|i| i.options.floatable)
            .unwrap_or(false)
    }

    /// 该面板能否关闭（已注册且 `options.closable`）。
    pub fn canClose(&self, id: PanelId) -> bool {
        self.registry()
            .info(id)
            .map(|i| i.options.closable)
            .unwrap_or(false)
    }

    /// 面板允许的操作集合（KT `DockCapabilities`）。
    pub fn capabilities(&self, id: PanelId) -> DockCapabilities {
        let Some(info) = self.registry().info(id) else {
            return DockCapabilities::none();
        };
        DockCapabilities {
            can_dock: self.canDock(id, DockTarget::root(), DockRegion::Center),
            can_float: self.canFloat(id),
            can_close: self.canClose(id),
            // 注册表未扩展自动隐藏开关位：对齐参考默认（全部允许）。
            can_auto_hide: true,
            can_maximize: info.options.maximizable,
        }
    }

    // ════════════ MVI dispatch 薄壳（布局变更全部经 reduce） ════════════

    /// 停靠到主窗口 `target` 相对位置（`None` = 根级按方向）。
    pub fn dock(&self, id: PanelId, target: Option<PanelId>, direction: DockDirection, ratio: f32) {
        self.dispatch(DockIntent::Dock { id, target, direction, ratio });
    }

    /// 停靠到指定目标（对齐 KT `DockState.dock(dockable_id, target, region, proportion)`）。
    ///
    /// `proportion` 为 `None` 时用 KT 默认值：窗口根停靠 `0.25`、相对其它停靠项 `0.5`。
    /// 返回是否真的发生了停靠（目标已消失 / 风格不允许时返回 `false`）。
    pub fn dockTo(&self, id: PanelId, target: DockTarget, region: DockRegion, proportion: Option<f32>) -> bool {
        self.dispatch(DockIntent::DockTo { id, target, region, proportion }).ok
    }

    /// 作为标签插入到 `lead` 所在标签组的 `index` 位（VS 拖到标签条的语义）。
    pub fn dockAsTab(&self, id: PanelId, lead: PanelId, index: usize) {
        self.dispatch(DockIntent::DockAsTab { id, lead, index });
    }

    /// 关闭面板（先从树/隐藏/浮动中摘除）。
    pub fn close(&self, id: PanelId) {
        self.dispatch(DockIntent::Close(id));
    }

    /// VS「关闭其他」：关掉同组除 `id` 外的全部可关闭面板。
    pub fn closeOthers(&self, id: PanelId) {
        self.dispatch(DockIntent::CloseOthers(id));
    }

    /// VS「全部关闭」：关掉同组所有可关闭面板。
    pub fn closeAll(&self, id: PanelId) {
        self.dispatch(DockIntent::CloseAll(id));
    }

    /// 切换标签组内的活动面板。
    pub fn switchTab(&self, id: PanelId) {
        self.dispatch(DockIntent::SwitchTab(id));
    }

    /// 组内标签重排（`insert_index` 为移除自身后的插入位置）。
    pub fn reorderTab(&self, id: PanelId, insert_index: usize) {
        self.dispatch(DockIntent::ReorderTab { id, index: insert_index });
    }

    /// 更新指定路径上的分割比例（分割条拖拽）。
    pub fn setSplitRatio(&self, path: &[u8], ratio: f32) {
        self.dispatch(DockIntent::SetSplitRatio { path: path.to_vec(), ratio });
    }

    /// 最大化：保存整树并把根替换为该面板。
    pub fn maximize(&self, id: PanelId) {
        self.dispatch(DockIntent::Maximize(id));
    }

    /// 还原最大化前的整树。
    pub fn restore(&self) {
        self.dispatch(DockIntent::Restore);
    }

    /// 最大化 / 还原切换。
    pub fn toggleMaximize(&self, id: PanelId) {
        self.dispatch(DockIntent::ToggleMaximize(id));
    }

    /// 整组自动隐藏到边缘，记录恢复位置。
    pub fn hideToEdge(&self, id: PanelId, edge: DockEdge) {
        self.dispatch(DockIntent::HideToEdge { id, edge });
    }

    /// 从边缘恢复整组（优先整树还原，否则按 `saved` 原位恢复）。
    pub fn restoreFromEdge(&self, id: PanelId) {
        self.dispatch(DockIntent::RestoreFromEdge(id));
    }

    /// 自动隐藏开关：已隐藏则钉回，否则按面板在树中的位置选最近边缘隐藏。
    pub fn toggleAutoHide(&self, id: PanelId) {
        self.dispatch(DockIntent::ToggleAutoHide(id));
    }

    /// 悬停边条时滑出预览。
    pub fn expandFromEdge(&self, id: PanelId) {
        self.dispatch(DockIntent::ExpandFromEdge(id));
    }

    /// 收起滑出预览。
    pub fn collapseToEdge(&self) {
        self.dispatch(DockIntent::CollapseToEdge);
    }

    /// 整组浮起为窗口（同标签组作为一个单元一起浮起）。
    ///
    /// 面板不可浮起（[`Self::canFloat`] 为假）时不做任何事。
    pub fn floatPanel(&self, id: PanelId) {
        self.dispatch(DockIntent::FloatPanel(id));
    }

    /// 浮动窗口回靠到保存的位置。
    pub fn unfloatPanel(&self, id: PanelId) {
        self.dispatch(DockIntent::UnfloatPanel(id));
    }

    /// 浮起 / 回靠切换。
    pub fn toggleFloat(&self, id: PanelId) {
        self.dispatch(DockIntent::ToggleFloat(id));
    }

    /// 设置面板所在浮动窗口的位置与尺寸（钳制最小尺寸）。
    pub fn setFloatingRect(&self, id: PanelId, x: f32, y: f32, w: f32, h: f32) {
        self.dispatch(DockIntent::SetFloatingRect { id, x, y, w, h });
    }

    /// 设置某窗口的位置与尺寸（KT `set_window_bounds`）。主窗口无边界，忽略。
    pub fn setWindowBounds(&self, window: WindowId, bounds: WindowBounds) {
        self.dispatch(DockIntent::SetWindowBounds { window, bounds });
    }

    /// 关闭浮动窗口：其中每个面板按 `saved` 位置回到主窗口（无处可回则丢弃）。
    pub fn moveToNewWindow(&self, id: PanelId, bounds: Option<WindowBounds>) {
        self.dispatch(DockIntent::MoveToNewWindow { id, bounds });
    }

    pub fn closeWindow(&self, window: WindowId) {
        self.dispatch(DockIntent::CloseFloatingWindow(window));
    }

    /// 取消某窗口里面板的最大化（KT `restore(window_id)`）。
    ///
    /// 最大化只有一份全局记录：若活动最大化面板属于 `window` 则还原，否则不动。
    pub fn restoreWindow(&self, window: WindowId) {
        self.dispatch(DockIntent::RestoreWindow(window));
    }

    /// 把整个浮动窗口回靠到主窗口（拖拽浮动标题栏落到指南上时调用）。
    pub fn redockFloating(&self, window: WindowId, target: Option<PanelId>, direction: DockDirection, ratio: f32) {
        self.dispatch(DockIntent::RedockFloating { window, target, direction, ratio });
    }

    /// 把所有浮动窗口合回主窗口（KT `merge_floating_into_main`）。
    pub fn mergeFloatingIntoMain(&self) {
        self.dispatch(DockIntent::MergeFloatingIntoMain);
    }

    /// 从布局中彻底移除（对齐 KT `DockState.undock`）。
    pub fn undock(&self, id: PanelId) {
        self.dispatch(DockIntent::Undock(id));
    }

    /// 显示面板（KT `show`）：已在布局中 → 置活动；自动隐藏 → 钉回原位；
    /// 浮动中 → 置活动；未打开 → 插入主窗口（有锚点则落锚点，否则根级居中）。
    pub fn show(&self, id: PanelId) {
        self.dispatch(DockIntent::Show(id));
    }

    /// 隐藏面板（KT `hide`）：从布局中摘下但保留注册（可用 `show` 再显示）。
    pub fn hide(&self, id: PanelId) {
        self.dispatch(DockIntent::Hide(id));
    }

    /// 重置为给定布局，清空隐藏/浮动/最大化。
    pub fn reset(&self, root: DockNode) {
        self.dispatch(DockIntent::Reset { root });
        self.clearTransient();
    }

    /// 确保主窗口里有指定锚点（对齐 KT `DockState.ensure_anchor`）。
    ///
    /// 缺失时按 `region` 补一个占位节点；已存在（占位或已有成员）时返回 `false`。
    /// 该操作**幂等**。
    pub fn ensureAnchor(&self, anchor_id: AnchorId, region: DockRegion, proportion: f32) -> bool {
        self.dispatch(DockIntent::EnsureAnchor { anchor_id, region, proportion }).ok
    }

    /// 按**节点 id** 选中标签（对齐 KT `DockState.select_tab(node_id, index)`）。
    pub fn selectTab(&self, node_id: DockNodeId, index: usize) -> bool {
        self.dispatch(DockIntent::SelectTab { node_id, index }).ok
    }

    /// 按**节点 id** 移动标签（对齐 KT `DockState.move_tab(node_id, from, to)`）。
    pub fn moveTab(&self, node_id: DockNodeId, from: usize, to: usize) -> bool {
        self.dispatch(DockIntent::MoveTab { node_id, from, to }).ok
    }

    /// 按**节点 id** 设置分割比例（对齐 KT `DockState.set_split_proportion(node_id, proportion)`）。
    pub fn setSplitProportion(&self, node_id: DockNodeId, proportion: f32) -> bool {
        self.dispatch(DockIntent::SetSplitProportion { node_id, proportion }).ok
    }

    /// 分割条双击复位为均分（对齐 KT `DockState.reset_split_proportion(node_id)`）。
    pub fn resetSplitProportion(&self, node_id: DockNodeId) -> bool {
        self.dispatch(DockIntent::ResetSplitProportion(node_id)).ok
    }

    /// 该停靠是否合法（对齐 KT `DockState.can_dock`）。
    ///
    /// 校验三件事：目标风格与被拖风格**双向**允许该区域、
    /// `limited_to_window` 面板不得跨窗口、被拖面板必须已注册。
    pub fn canDock(&self, id: PanelId, target: DockTarget, region: DockRegion) -> bool {
        let reg = self.registry.get();
        self.read(|m| crate::docking::dock_intent::can_dock(m, &reg, id, target, region))
    }

    // ──────────── 内存快照

    /// 内存快照：整份停靠状态（含浮动窗口与自动隐藏）。
    pub fn capture(&self) -> DockModel {
        self.model()
    }

    /// 恢复内存快照（对齐 KT `restore_layout`）。
    pub fn restoreCapture(&self, snapshot: &DockModel) {
        self.dispatch(DockIntent::RestoreCapture { snapshot: snapshot.clone() });
        self.clearTransient();
    }

    /// 具名布局操作入口（KT `state.layouts`）。
    pub fn layouts(&self) -> NamedLayouts {
        NamedLayouts { state: self.clone() }
    }

    // ──────────── 序列化持久化

    /// 布局树序列化字符串。
    pub fn saveLayout(&self) -> String {
        self.read(|m| m.root.as_ref().map(serialize_dock_node).unwrap_or_default())
    }

    /// 恢复布局树；只接受仍注册的面板，返回是否成功。
    pub fn restoreLayout(&self, text: &str) -> bool {
        self.dispatch(DockIntent::RestoreLayout { text: text.to_string() }).ok
    }

    /// 完整状态（树 / 最大化 / 隐藏 / 浮动）。格式头 `mdl2`。
    ///
    /// `mdl2` 的浮动行携带**窗口 id 与整棵布局树**（字段用 `;` 分隔——树文本里含 `|`）：
    /// `float=wid;x,y,w,h;saved_sib;saved_dir;saved_ratio;TREE`。
    /// 读取仍兼容 `mdl1`（旧浮动行是扁平标签组）。
    pub fn saveFullState(&self) -> String {
        Self::encodeModel(&self.model())
    }

    /// 任意模型 -> `mdl2` 文本（不读写运行时状态；命名布局持久化复用此入口）。
    fn encodeModel(m: &DockModel) -> String {
        let mut s = String::from("mdl2\n");
        s.push_str("tree=");
        s.push_str(&m.root.as_ref().map(serialize_dock_node).unwrap_or_default());
        s.push('\n');
        s.push_str("max=");
        s.push_str(&m.maximized.map(|v| v.to_string()).unwrap_or_else(|| "-".into()));
        s.push('\n');
        s.push_str("saved_max=");
        s.push_str(
            &m.saved_before_maximize
                .as_ref()
                .map(serialize_dock_node)
                .unwrap_or_default(),
        );
        s.push('\n');
        for h in &m.hidden {
            s.push_str(&format!(
                "hidden={}|{}|{}|{:.4}|{}|{}\n",
                h.edge.index(),
                opt_u64(h.saved.map(|p| p.sibling as i64)),
                h.saved.map(|p| p.direction.index() as i64).unwrap_or(-1),
                h.saved.map(|p| p.ratio).unwrap_or(0.2),
                join_ids(&h.items),
                h.active,
            ));
        }
        for f in &m.floating {
            s.push_str(&format!(
                "float={};{:.1},{:.1},{:.1},{:.1};{};{};{:.4};{}\n",
                f.id,
                f.x,
                f.y,
                f.w,
                f.h,
                opt_u64(f.saved.map(|p| p.sibling as i64)),
                f.saved.map(|p| p.direction.index() as i64).unwrap_or(-1),
                f.saved.map(|p| p.ratio).unwrap_or(0.3),
                serialize_dock_node(&f.root),
            ));
        }
        s
    }

    /// 恢复完整状态；格式/数据非法返回 `false`（不改动现有状态）。
    ///
    /// 接受 `mdl2`（浮动行携带窗口 id + 整棵树）与旧 `mdl1`（扁平标签组，
    /// 窗口 id 按出现顺序重排）。
    pub fn restoreFullState(&self, text: &str) -> bool {
        self.restoreFullStateWith(text, &mut |id| Some(id))
    }

    /// 恢复完整状态，并让序列化里的面板 id 经过解析器（对齐 KT `DockableResolver`）。
    ///
    /// 典型用法：应用升级后面板 id 变化，把旧 id 映射到新注册的面板；解析为 `None`
    /// 的叶子（以及收敛后空掉的容器）整体丢弃。
    pub fn restoreFullStateWith(&self, text: &str, resolve: &mut dyn FnMut(PanelId) -> Option<PanelId>) -> bool {
        let reg = self.registry.get();
        let Some(mut m) = Self::decodeModelWith(text, &reg, &self.node_ids, resolve) else {
            return false;
        };
        self.model.update(|mm| std::mem::swap(mm, &mut m));
        self.clearTransient();
        true
    }

    /// 文本 -> 模型；旧 id 经 `resolve` 重映射后仍按注册表剪枝（未注册一律丢弃）。
    pub fn decodeModelWith(
        text: &str,
        registry: &DockRegistry,
        ids: &NodeIdGenerator,
        resolve: &mut dyn FnMut(PanelId) -> Option<PanelId>,
    ) -> Option<DockModel> {
        let mut m = Self::decodeModelRaw(text, registry, ids)?;
        {
            let resolve = &mut *resolve;
            // 去重按容器独立：同一面板会合法地同时存在于 root 与最大化快照 / 浮窗中。
            m.root = m
                .root
                .take()
                .and_then(|n| remap_container(n, &mut *resolve, &|id| registry.exists(id)))
                .and_then(|n| prune_node(n, &|id| registry.exists(id)));
            m.saved_before_maximize = m
                .saved_before_maximize
                .take()
                .and_then(|n| remap_container(n, &mut *resolve, &|id| registry.exists(id)));
            for h in &mut m.hidden {
                let mut seen = std::collections::HashSet::new();
                let mut map = |id: PanelId| {
                    resolve(id).filter(|n| seen.insert(*n) && registry.exists(*n))
                };
                h.items = h.items.iter().copied().filter_map(&mut map).collect::<Vec<_>>();
                if !h.items.is_empty() && !h.items.contains(&h.active) {
                    h.active = h.items[0];
                }
            }
            m.hidden.retain(|h| !h.items.is_empty());
            let mut keep: Vec<FloatingPanel> = Vec::new();
            for f in m.floating.drain(..) {
                if let Some(root) = remap_container(f.root.clone(), &mut *resolve, &|id| registry.exists(id)) {
                    if !root.collect_ids().is_empty() {
                        let mut f = f;
                        f.root = root;
                        keep.push(f);
                    }
                }
            }
            m.floating = keep;
        }
        if m.root.is_none() && m.floating.is_empty() && m.hidden.is_empty() {
            return None;
        }
        m.maximized = m
            .maximized
            .filter(|id| m.root.as_ref().is_some_and(|r| r.collect_ids().contains(id)));
        Some(m)
    }

    /// 文本 -> 模型（只做语法解析；注册表剪枝与 id 重映射留给 [`Self::decodeModelWith`]）。
    fn decodeModelRaw(text: &str, registry: &DockRegistry, ids: &NodeIdGenerator) -> Option<DockModel> {
        let mut lines = text.trim().lines();
        let version = match lines.next() {
            Some("mdl2") => 2,
            Some("mdl1") => 1,
            _ => return None,
        };
        let mut tree: Option<DockNode> = None;
        let mut max: Option<PanelId> = None;
        let mut saved_max: Option<DockNode> = None;
        let mut hidden: Vec<HiddenPanel> = Vec::new();
        let mut floating: Vec<FloatingPanel> = Vec::new();
        for line in lines {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k {
                // 此处只做文本解析，不剪枝：未注册面板要留给 decodeModelWith 先经
                // resolver 映射（升级后旧 id → 新面板），映射后再统一 prune。
                "tree" => tree = parse_dock_layout(v, ids),
                "max" => max = v.parse().ok(),
                "saved_max" => saved_max = parse_dock_layout(v, ids),
                "hidden" => {
                    let p: Vec<&str> = v.split('|').collect();
                    if p.len() >= 6 {
                        if let (Ok(edge), Ok(active)) =
                            (p[0].parse::<u8>(), p[5].parse::<PanelId>())
                        {
                            if let Some(edge) = DockEdge::from_index(edge) {
                                let items = parse_ids(p[4], registry);
                                if !items.is_empty() {
                                    hidden.push(HiddenPanel {
                                        edge,
                                        items,
                                        active,
                                        saved: parse_saved(p.get(1), p.get(2), p.get(3)),
                                        tree_before: None,
                                    });
                                }
                            }
                        }
                    }
                }
                "float" => {
                    if version >= 2 {
                        // mdl2：wid;x,y,w,h;sib;dir;ratio;TREE（树文本含 `|`，故用 `;` 分隔）
                        let p: Vec<&str> = v.split(';').collect();
                        if p.len() >= 6 {
                            let wid: WindowId = p[0].parse().unwrap_or(0);
                            let nums: Vec<f32> = p[1]
                                .split(',')
                                .filter_map(|s| s.parse().ok())
                                .collect();
                            let tree_text = p[5..].join(";");
                            if nums.len() == 4 {
                                if let Some(node) =
                                    parse_dock_layout(&tree_text, ids).and_then(|n| prune_node(n, &|id| registry.exists(id)))
                                {
                                    if !node.collect_ids().is_empty() {
                                        floating.push(FloatingPanel {
                                            id: if wid == 0 {
                                                next_floating_id(&floating)
                                            } else {
                                                wid
                                            },
                                            root: node,
                                            x: nums[0],
                                            y: nums[1],
                                            w: nums[2].max(crate::docking::dock_node::DOCK_FLOATING_MIN_W),
                                            h: nums[3].max(crate::docking::dock_node::DOCK_FLOATING_MIN_H),
                                            saved: parse_saved(p.get(2), p.get(3), p.get(4)),
                                        });
                                    }
                                }
                            }
                        }
                    } else {
                        // mdl1：x|y|w|h|sib|dir|ratio|items|active（扁平标签组）
                        let p: Vec<&str> = v.split('|').collect();
                        if p.len() >= 9 {
                            let nums: Vec<f32> = p[..4]
                                .iter()
                                .filter_map(|s| s.parse().ok())
                                .collect();
                            if nums.len() == 4 {
                                if let Ok(active) = p[8].parse::<PanelId>() {
                                    let items = parse_ids(p[7], registry);
                                    if !items.is_empty() {
                                        floating.push(FloatingPanel::from_items(
                                            ids,
                                            next_floating_id(&floating),
                                            items,
                                            active,
                                            nums[0],
                                            nums[1],
                                            nums[2].max(crate::docking::dock_node::DOCK_FLOATING_MIN_W),
                                            nums[3].max(crate::docking::dock_node::DOCK_FLOATING_MIN_H),
                                            parse_saved(p.get(4), p.get(5), p.get(6)),
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Some(DockModel {
            root: tree,
            hidden,
            floating,
            maximized: max,
            saved_before_maximize: saved_max,
            expanded: None,
        })
    }

    /// 把当前完整状态写入存储（KT `save_layout`）。
    pub fn saveLayoutTo(&self, storage: &dyn LayoutStorage, key: &str) {
        let text = self.saveFullState();
        storage.save_layout(key, &text);
    }

    /// 从存储恢复完整状态；键不存在或数据非法返回 `false`（KT `restore_layout`）。
    pub fn restoreLayoutFrom(&self, storage: &dyn LayoutStorage, key: &str) -> bool {
        self.restoreLayoutFromWith(storage, key, &mut |id| Some(id))
    }

    /// 同 [`Self::restoreLayoutFrom`]，但旧面板 id 先经解析器映射（KT `DockableResolver`）。
    pub fn restoreLayoutFromWith(
        &self,
        storage: &dyn LayoutStorage,
        key: &str,
        resolve: &mut dyn FnMut(PanelId) -> Option<PanelId>,
    ) -> bool {
        match storage.load_layout(key) {
            Some(text) => self.restoreFullStateWith(&text, resolve),
            None => false,
        }
    }

    /// 删除存储里的单个布局（KT `remove_saved_layout`）。
    pub fn removeSavedLayout(&self, storage: &dyn LayoutStorage, key: &str) {
        storage.remove_layout(key);
    }

    /// 命名布局集合写入存储。
    pub fn saveNamedLayoutsTo(&self, storage: &dyn LayoutStorage, key: &str) {
        let map = self.named.peek().into_iter().map(|(k, m)| (k, Self::encodeModel(&m))).collect();
        storage.save_layouts(key, &map);
    }

    /// 存储读回命名布局集合（整体覆盖现有集合）；键不存在返回 `false`。
    pub fn restoreNamedLayoutsFrom(&self, storage: &dyn LayoutStorage, key: &str) -> bool {
        self.restoreNamedLayoutsWith(storage, key, &mut |id| Some(id))
    }

    /// 同 [`Self::restoreNamedLayoutsFrom`]，但带面板解析器。
    ///
    /// 无法解析成已注册面板的快照整体丢弃（宁可少一条布局，也不恢复出半棵树）。
    pub fn restoreNamedLayoutsWith(
        &self,
        storage: &dyn LayoutStorage,
        key: &str,
        resolve: &mut dyn FnMut(PanelId) -> Option<PanelId>,
    ) -> bool {
        let Some(map) = storage.load_layouts(key) else {
            return false;
        };
        let reg = self.registry.get();
        let mut out: HashMap<String, DockModel> = HashMap::new();
        for (name, text) in map {
            if let Some(m) = Self::decodeModelWith(&text, &reg, &self.node_ids, resolve) {
                out.insert(name, m);
            }
        }
        self.named.update(|n| *n = out);
        true
    }
}

/// 组合期记住一整套停靠会话（KMP `rememberXxxState` 范式）。
///
/// `init` **只在首次组合执行**：先在 [`DockState`] 上注册面板（用 `nodeIds()` 构造
/// 初始布局树），此后重组直接复用 remember 槽里的同一句柄：
///
/// * 已注册面板（注册表 / 内容闭包 / id）不再重复注册；
/// * 布局树的**位置与状态**（分割比例、标签活动项、自动隐藏、浮动窗口、最大化、
///   拖拽与菜单态）由模型的 `MutableState` 保存，用户拖拽调整过的工作区不会被
///   初始树覆盖；
/// * 渲染交互会话（主题 local 句柄、几何表、指针路由、拖拽会话）保持同一实例，
///   祖先 `DockTheme` 与 `DockArea` 用的是同一份句柄。
///
/// 典型用法：
/// ```ignore
/// #[composable]
/// fn Workspace() {
///     let state = rememberDockState(|dock| {
///         let a = dock.registerPanel("A", DockableOptions::default(), Rc::new(|_| {}));
///         DockNode::tabs(&dock.nodeIds(), &[a])
///     });
///     rustmp_call!(DockArea, Modifier::new().offset(0.0, 0.0).size(800.0_f32, 600.0_f32), state);
/// }
/// ```
///
/// 事件期由宿主把记忆出的句柄放进自己的应用状态容器
/// （与 `rememberScrollState` 的用法一致），本函数不引入任何全局缓存。
pub fn rememberDockState(init: impl FnOnce(&DockState) -> DockNode) -> DockState {
    rememberDockStateWith(move |dock| (init(dock), ())).0
}

/// [`rememberDockState`] 的带产物变体：注册期间产出的附加数据（例如面板 id 表）
/// 与状态句柄一起被记住，跨重组稳定复用。
pub fn rememberDockStateWith<R: Clone + 'static>(
    init: impl FnOnce(&DockState) -> (DockNode, R),
) -> (DockState, R) {
    remember(|| {
        let state = DockState::new(DockModel::empty());
        let (root, extra) = init(&state);
        state.reset(root);
        if let Some(id) = state.model().root.as_ref().and_then(|r| r.first_id()) {
            state.setActiveDockable(id);
        }
        (state, extra)
    })
}

/// 下一个可用的浮动窗口 id（自 1 递增，`0` 留给主窗口）。
fn next_floating_id(floating: &[FloatingPanel]) -> WindowId {
    floating.iter().map(|f| f.id).max().unwrap_or(WINDOW_MAIN).max(WINDOW_MAIN) + 1
}

/// 面板能力集（KT `DockCapabilities`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DockCapabilities {
    pub can_dock: bool,
    pub can_float: bool,
    pub can_close: bool,
    pub can_auto_hide: bool,
    pub can_maximize: bool,
}

impl DockCapabilities {
    /// 全部允许。
    pub fn all() -> Self {
        DockCapabilities {
            can_dock: true,
            can_float: true,
            can_close: true,
            can_auto_hide: true,
            can_maximize: true,
        }
    }

    /// 全部禁止。
    pub fn none() -> Self {
        DockCapabilities {
            can_dock: false,
            can_float: false,
            can_close: false,
            can_auto_hide: false,
            can_maximize: false,
        }
    }
}

// ════════════ 序列化辅助（文件私有）════════════

/// 面板 id 列表 → 逗号串。
fn join_ids(ids: &[PanelId]) -> String {
    ids.iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// 逗号串 → 面板 id 列表（丢弃未注册面板）。
fn parse_ids(s: &str, registry: &DockRegistry) -> Vec<PanelId> {
    s.split(',')
        .filter_map(|v| v.parse().ok())
        .filter(|&id| registry.exists(id))
        .collect()
}

/// `Option<i64>` → 序列化字段（`None` 写 `-`）。
fn opt_u64(v: Option<i64>) -> String {
    v.map(|x| x.to_string()).unwrap_or_else(|| "-".into())
}

/// 三字段反解恢复位置。
fn parse_saved(
    sib: Option<&&str>,
    dir: Option<&&str>,
    ratio: Option<&&str>,
) -> Option<SavedTreePosition> {
    let sibling: PanelId = sib?.parse().ok()?;
    let direction = DockDirection::from_index(dir?.parse().ok()?)?;
    let ratio: f32 = ratio?.parse().ok()?;
    Some(SavedTreePosition { sibling, direction, ratio })
}

/// 键名净化：只保留 ASCII 字母数字、`-`、`_`，其它一律替换为下划线。
///
/// 因此键无法表示路径分隔符或 `..`，即便调用方把用户输入当键也不会越出目录。
pub(crate) fn safe_key(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    for c in key.chars() {
        out.push(if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            c
        } else {
            '_'
        });
    }
    if out.is_empty() {
        out.push_str("layout");
    }
    out
}

// ════════════ 具名布局快照集合 ════════════

/// 具名布局快照集合（KT `NamedLayouts`，经 [`DockState::layouts`] 取得）。
///
/// 快照含整份 [`DockModel`]（主窗口树 + 浮动窗口 + 自动隐藏边条）。
/// 恢复时已注销的面板会被剔除，其余按快照结构还原。
#[derive(Clone)]
pub struct NamedLayouts {
    state: DockState,
}

impl NamedLayouts {
    /// 保存当前布局为具名快照。快照里有未注册的面板时返回 `false`（仍会保存）。
    pub fn save(&self, name: &str) -> bool {
        let snap = self.state.model();
        let registry = self.state.registry();
        let known = snap.all_ids().iter().all(|p| registry.info(*p).is_some());
        self.state.named.update(|n| {
            n.insert(name.to_string(), snap);
        });
        known
    }

    /// 恢复具名快照；不存在返回 `false`。
    pub fn restore(&self, name: &str) -> bool {
        let Some(mut snap) = self.state.named.peek().get(name).cloned() else {
            return false;
        };
        let registry = self.state.registry();
        let stale: Vec<PanelId> = snap
            .all_ids()
            .into_iter()
            .filter(|p| registry.info(*p).is_none())
            .collect();
        for id in stale {
            snap.root = snap.root.take().and_then(|r| crate::docking::dock_node::remove_panel(r, id));
            for h in &mut snap.hidden {
                h.items.retain(|&x| x != id);
                if h.active == id {
                    h.active = h.items.first().copied().unwrap_or(0);
                }
            }
            snap.hidden.retain(|h| !h.items.is_empty());
            for f in &mut snap.floating {
                let taken = std::mem::replace(&mut f.root, DockNode::leaf(&self.state.nodeIds(), 0));
                if let Some(nr) = crate::docking::dock_node::remove_panel(taken, id) {
                    f.root = nr;
                }
            }
            snap.floating.retain(|f| !f.root.collect_ids().is_empty());
            if snap.maximized == Some(id) {
                snap.maximized = None;
                snap.saved_before_maximize = None;
            }
            if snap.expanded == Some(id) {
                snap.expanded = None;
            }
        }
        self.state.model.set(snap);
        true
    }

    /// 删除快照；不存在返回 `false`。
    pub fn remove(&self, name: &str) -> bool {
        let had = self.state.named.peek().contains_key(name);
        if had {
            self.state.named.update(|n| {
                n.remove(name);
            });
        }
        had
    }

    /// 是否存在指定快照。
    pub fn contains(&self, name: &str) -> bool {
        self.state.named.peek().contains_key(name)
    }

    /// 全部快照名（字典序，保证可预测）。
    pub fn names(&self) -> Vec<String> {
        let mut v = self.state.named.peek().keys().cloned().collect::<Vec<_>>();
        v.sort();
        v
    }
}

// ════════════ 布局存储 ════════════

/// 布局存储后端（对齐 KT `docking/storage/LayoutStorage.kt`）。
///
/// 两类条目分开：*layout* 是**单个**完整状态文本（[`DockState::saveFullState`] 的产物），
/// *layouts* 是**命名布局集合**（[`NamedLayouts`] 的全部快照）。KT 用 `suspend` 串行化 IO，
/// 本库调用点都在组合期或事件回调里（不允许跨帧挂起），故签名保持同步。
pub trait LayoutStorage {
    fn save_layout(&self, key: &str, layout: &str);
    fn load_layout(&self, key: &str) -> Option<String>;
    fn remove_layout(&self, key: &str);
    fn save_layouts(&self, key: &str, layouts: &HashMap<String, String>);
    /// 读命名布局集合；无该键返回 `None`（与「空集合」区分，便于识别首次启动）。
    fn load_layouts(&self, key: &str) -> Option<HashMap<String, String>>;
    fn remove_layouts(&self, key: &str);
}

/// 命名布局集合的文本编码：`dln1` + 若干「长度行 / 名字 / 正文」。
///
/// 用字符长度前缀而非分隔符，因为正文本身含换行（`mdl2` 是多行格式）。
pub fn encodeNamedLayouts(map: &HashMap<String, String>) -> String {
    let mut keys: Vec<&String> = map.keys().collect();
    keys.sort();
    let mut out = String::from("dln1");
    for k in keys {
        let v = &map[k];
        out.push('\n');
        out.push_str(&format!("{} {}", k.chars().count(), v.chars().count()));
        out.push('\n');
        out.push_str(k);
        out.push('\n');
        out.push_str(v);
    }
    out
}

/// [`encodeNamedLayouts`] 的逆；格式非法返回 `None`。
pub fn decodeNamedLayouts(text: &str) -> Option<HashMap<String, String>> {
    let cs: Vec<char> = text.chars().collect();
    let line_end = |i: usize| -> usize {
        let mut j = i;
        while j < cs.len() && cs[j] != '\n' {
            j += 1;
        }
        j
    };
    let h = line_end(0);
    if cs[..h].iter().collect::<String>() != "dln1" {
        return None;
    }
    let mut i = h + 1;
    let mut out = HashMap::new();
    while i < cs.len() {
        let j = line_end(i);
        let head: String = cs[i..j].iter().collect();
        i = j + 1;
        let mut it = head.split(' ');
        let n: usize = it.next()?.parse().ok()?;
        let m: usize = it.next()?.parse().ok()?;
        if i + n > cs.len() || i + n + 1 + m > cs.len() {
            return None;
        }
        let name: String = cs[i..i + n].iter().collect();
        i += n + 1;
        let body: String = cs[i..i + m].iter().collect();
        i += m;
        if i < cs.len() {
            if cs[i] != '\n' {
                return None;
            }
            i += 1;
        }
        out.insert(name, body);
    }
    Some(out)
}

/// 进程内存储：测试与没有文件系统的宿主用。
///
/// 实例自有（`Rc<RefCell>` backing map），Clone 共享同一份数据；
/// 不再依赖任何进程级容器，随持有者销毁。
#[derive(Clone, Default)]
pub struct MemoryLayoutStorage {
    inner: Rc<RefCell<MemoryMaps>>,
}

#[derive(Default, Debug)]
struct MemoryMaps {
    layouts: HashMap<String, String>,
    groups: HashMap<String, HashMap<String, String>>,
}

impl MemoryLayoutStorage {
    /// 清空全部内存条目（测试之间隔离状态用）。
    pub fn clear(&self) {
        *self.inner.borrow_mut() = MemoryMaps::default();
    }
}

impl LayoutStorage for MemoryLayoutStorage {
    fn save_layout(&self, key: &str, layout: &str) {
        self.inner
            .borrow_mut()
            .layouts
            .insert(key.to_string(), layout.to_string());
    }

    fn load_layout(&self, key: &str) -> Option<String> {
        self.inner.borrow().layouts.get(key).cloned()
    }

    fn remove_layout(&self, key: &str) {
        self.inner.borrow_mut().layouts.remove(key);
    }

    fn save_layouts(&self, key: &str, layouts: &HashMap<String, String>) {
        self.inner
            .borrow_mut()
            .groups
            .insert(key.to_string(), layouts.clone());
    }

    fn load_layouts(&self, key: &str) -> Option<HashMap<String, String>> {
        self.inner.borrow().groups.get(key).cloned()
    }

    fn remove_layouts(&self, key: &str) {
        self.inner.borrow_mut().groups.remove(key);
    }
}

/// 文件存储：`dir/<safe(key)>.dl`（单布局）与 `dir/<safe(key)>.dlgroup`（命名集合）。
///
/// 写入先落 `.tmp` 再 `rename`，进程中途被杀不会留下半截文件。IO 错误按「保存失败」
/// 处理，恢复侧读不到即返回 `false`。
pub struct FileLayoutStorage {
    dir: std::path::PathBuf,
}

impl FileLayoutStorage {
    /// 以目录创建文件存储（目录不存在时保存会自动创建）。
    pub fn new<P: Into<std::path::PathBuf>>(dir: P) -> Self {
        FileLayoutStorage { dir: dir.into() }
    }

    fn path_for(&self, key: &str, ext: &str) -> std::path::PathBuf {
        self.dir.join(format!("{}.{}", safe_key(key), ext))
    }
}

impl LayoutStorage for FileLayoutStorage {
    fn save_layout(&self, key: &str, layout: &str) {
        let path = self.path_for(key, "dl");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, layout).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    fn load_layout(&self, key: &str) -> Option<String> {
        std::fs::read_to_string(self.path_for(key, "dl")).ok()
    }

    fn remove_layout(&self, key: &str) {
        let _ = std::fs::remove_file(self.path_for(key, "dl"));
    }

    fn save_layouts(&self, key: &str, layouts: &HashMap<String, String>) {
        let text = encodeNamedLayouts(layouts);
        let path = self.path_for(key, "dlgroup");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    fn load_layouts(&self, key: &str) -> Option<HashMap<String, String>> {
        let text = std::fs::read_to_string(self.path_for(key, "dlgroup")).ok()?;
        decodeNamedLayouts(&text)
    }

    fn remove_layouts(&self, key: &str) {
        let _ = std::fs::remove_file(self.path_for(key, "dlgroup"));
    }
}
