//! 停靠布局的**持久化模型**与**声明式构造 DSL** —— 对齐 compose-docking 的
//! `DockLayout.kt` 与 `dock_layout {}` DSL。
//!
//! 与 KT 逐条对齐：
//! * [`DockLayout`] = **窗口列表**（主窗口 + 任意浮动窗口），是唯一被持久化的值；
//!   瞬时 UI 状态（拖拽中、菜单、边条 peek）留在 `DockState` 里。
//! * [`DockWindow`] 携带窗口 id、窗口种类、根树、最大化状态、窗口边界。
//! * [`MaximizedState`] 把「被最大化的面板」与「最大化前的根树」打包在一起，
//!   还原最大化因此是一次**纯值替换**（KT 语义），可安全跨进程持久化。
//! * 不变式与 KT 一致：窗口列表非空、`windows[0]` 必须是主窗口、
//!   其余只能是浮动窗口、窗口 id 不重复。
//!
//! 与运行时模型的关系：运行时仍是 `DockModel`（含自动隐藏边条等 Rust 扩展），
//! [`DockLayout`] 是它的**窗口视图**——[`DockLayout::fromModel`] 投影出窗口列表，
//! [`DockLayout::applyTo`] 再写回运行时模型。
//!
//! DSL 与 KT 的 `dock_layout { window(WINDOW_MAIN) { … } }` 对齐：KT 在组合期注册
//! dockable，Rust 侧面板由 `DockState::registerPanel` 先拿到 `PanelId`，
//! 因此本 DSL 只做**声明式布局树构造**，产物 [`DockLayoutSpec`] 可转成 `DockModel`
//! （`dock_state(spec.toModel(), env)`）或 [`DockLayout`]。

use crate::docking::dock_model::{
    AnchorId, DockDirection, DockRegion, NodeIdGenerator, PanelId, WindowBounds, WindowId,
    WindowKind, WINDOW_MAIN,
};
use crate::docking::dock_node::{
    insert_relative, make_split, parse_dock_layout, serialize_dock_node, DockNode,
    SplitOrientation, DOCK_RATIO_MAX, DOCK_RATIO_MIN,
};
use crate::docking::dock_state::{DockModel, FloatingPanel};

// ══════════════════════════ 窗口列表模型 ══════════════════════════

/// 最大化状态 —— 对齐 KT `MaximizedState`。
///
/// `saved_root` 是最大化**之前**的根树；还原时整棵树被换回，
/// 因此最大化/还原是可持久化的纯值变换。
#[derive(Clone, PartialEq, Debug)]
pub struct MaximizedState {
    /// 被最大化的面板。
    pub dockable_id: PanelId,
    /// 最大化前的根树（`None` = 最大化前窗口是空的）。
    pub saved_root: Option<DockNode>,
}

/// 一个停靠窗口 —— 对齐 KT `DockWindow`。
#[derive(Clone, PartialEq, Debug)]
pub struct DockWindow {
    /// 窗口 id（主窗口为 [`WINDOW_MAIN`]）。
    pub id: WindowId,
    /// 窗口种类。
    pub kind: WindowKind,
    /// 窗口的布局树（`None` = 空窗口）。
    pub root: Option<DockNode>,
    /// 最大化状态（仅主窗口可能非空）。
    pub maximized: Option<MaximizedState>,
    /// 窗口边界（浮动窗口有，主窗口为 `None`）。
    pub bounds: Option<WindowBounds>,
}

/// 完整停靠布局 —— 对齐 KT `DockLayout`。
#[derive(Clone, PartialEq, Debug)]
pub struct DockLayout {
    /// 窗口列表：`windows[0]` 必须是主窗口，其余是浮动窗口。
    pub windows: Vec<DockWindow>,
}

impl DockLayout {
    /// 只含一个空主窗口的布局（对齐 KT `DockLayout.empty()`）。
    pub fn empty() -> Self {
        DockLayout {
            windows: vec![DockWindow {
                id: WINDOW_MAIN,
                kind: WindowKind::Main,
                root: None,
                maximized: None,
                bounds: None,
            }],
        }
    }

    /// 主窗口（`windows[0]`）。
    pub fn mainWindow(&self) -> &DockWindow {
        &self.windows[0]
    }

    /// 主窗口（可变）。
    pub fn mainWindowMut(&mut self) -> &mut DockWindow {
        &mut self.windows[0]
    }

    /// 全部浮动窗口。
    pub fn floatingWindows(&self) -> &[DockWindow] {
        &self.windows[1..]
    }

    /// 按 id 查窗口。
    pub fn window(&self, id: WindowId) -> Option<&DockWindow> {
        self.windows.iter().find(|w| w.id == id)
    }

    /// 按 id 查窗口，缺失则 panic（对齐 KT `require_window`）。
    pub fn requireWindow(&self, id: WindowId) -> &DockWindow {
        self.window(id).unwrap_or_else(|| panic!("no window with id '{id}' in layout"))
    }

    /// 替换指定 id 的窗口，返回新布局（对齐 KT `replace_window`）。
    pub fn replaceWindow(&self, window: DockWindow) -> DockLayout {
        DockLayout {
            windows: self
                .windows
                .iter()
                .map(|w| if w.id == window.id { window.clone() } else { w.clone() })
                .collect(),
        }
    }

    /// 不变式检查（对齐 KT `DockLayout.init` 的 `require`）。
    ///
    /// * 窗口列表非空；
    /// * `windows[0]` 必须是主窗口；
    /// * 其余窗口只能是浮动窗口；
    /// * 窗口 id 不重复。
    pub fn isValid(&self) -> bool {
        if self.windows.is_empty() {
            return false;
        }
        if self.windows[0].kind != WindowKind::Main {
            return false;
        }
        if self.windows[1..].iter().any(|w| w.kind != WindowKind::Floating) {
            return false;
        }
        for i in 0..self.windows.len() {
            for j in (i + 1)..self.windows.len() {
                if self.windows[i].id == self.windows[j].id {
                    return false;
                }
            }
        }
        true
    }

    /// 面板所在的窗口 id（`None` = 该面板不在任何窗口里）。
    pub fn windowOf(&self, panel: PanelId) -> Option<WindowId> {
        self.windows
            .iter()
            .find(|w| w.root.as_ref().is_some_and(|r| r.collect_ids().contains(&panel)))
            .map(|w| w.id)
    }

    /// 从运行时模型投影出窗口列表。
    ///
    /// * 主窗口 = 根树 + 最大化状态；
    /// * 每个浮动组 = 一个浮动窗口（带边界）。
    ///
    /// 自动隐藏边条是 Rust 扩展、KT 模型无对应概念，故不进入窗口列表，
    /// 由 `DockModel` 自身保留（见 [`DockLayout::applyTo`]）。
    pub fn fromModel(m: &DockModel) -> DockLayout {
        let mut windows = Vec::with_capacity(1 + m.floating.len());
        windows.push(DockWindow {
            id: WINDOW_MAIN,
            kind: WindowKind::Main,
            root: m.root.clone(),
            maximized: m.maximized.map(|id| MaximizedState {
                dockable_id: id,
                saved_root: m.saved_before_maximize.clone(),
            }),
            bounds: None,
        });
        for f in &m.floating {
            windows.push(DockWindow {
                id: f.id,
                kind: WindowKind::Floating,
                // 浮动窗口与主窗口同构：完整保留布局树（KT 语义），
                // 跨窗口停靠产生的窗口内分割因此可被持久化。
                root: Some(f.root.clone()),
                maximized: None,
                bounds: Some(WindowBounds { x: f.x, y: f.y, width: f.w, height: f.h }),
            });
        }
        DockLayout { windows }
    }

    /// 把窗口列表写回运行时模型。
    ///
    /// 主窗口覆盖根树与最大化状态；浮动窗口重建浮动组（按窗口 id 对齐）。
    /// 自动隐藏边条与 peek 预览等 Rust 扩展状态保持不变。
    pub fn applyTo(&self, m: &mut DockModel) {
        let main = self.mainWindow();
        m.root = main.root.clone();
        match &main.maximized {
            Some(mx) => {
                m.maximized = Some(mx.dockable_id);
                m.saved_before_maximize = mx.saved_root.clone();
            }
            None => {
                m.maximized = None;
                m.saved_before_maximize = None;
            }
        }
        let mut floating = Vec::new();
        for w in self.floatingWindows() {
            let Some(root) = w.root.clone() else {
                continue;
            };
            if root.collect_ids().is_empty() {
                continue;
            }
            let b = w.bounds
                .unwrap_or(WindowBounds { x: 0.0, y: 0.0, width: 0.0, height: 0.0 });
            floating.push(FloatingPanel {
                id: w.id,
                root,
                x: b.x,
                y: b.y,
                w: b.width,
                h: b.height,
                saved: None,
            });
        }
        m.floating = floating;
    }
}

// ══════════════════════════ dl1 序列化 ══════════════════════════

/// 持久化格式版本头（`dl1`）。
pub const DOCK_LAYOUT_FORMAT: &str = "dl1";

/// 序列化为 `dl1` 文本（每窗口一行）。
///
/// 格式（字段以 `;` 分隔——布局树文本里含 `|`，故不能用 `|` 做分隔符）：
///
/// ```text
/// dl1
/// w=0;M;-;-;-;S(V,0.5000,T(1|1),T(2|2))
/// w=1;F;10.0,20.0,300.0,200.0;-;-;T(3|3)
/// ```
///
/// 各字段依次为：窗口 id、窗口种类（`M`/`F`，同 `mdl2` 的标签）、
/// 边界 `x,y,w,h`（`-` = 无）、被最大化的面板（`-` = 无）、
/// 最大化前的根树（`-` = 无）、根树（`-` = 空窗口）。
pub fn serialize_dock_layout(layout: &DockLayout) -> String {
    let mut out = String::from(DOCK_LAYOUT_FORMAT);
    out.push('\n');
    for w in &layout.windows {
        let bounds = match w.bounds {
            Some(b) => format!("{},{},{},{}", b.x, b.y, b.width, b.height),
            None => "-".to_string(),
        };
        let max = match &w.maximized {
            Some(mx) => mx.dockable_id.to_string(),
            None => "-".to_string(),
        };
        let saved = match w.maximized.as_ref().and_then(|m| m.saved_root.as_ref()) {
            Some(r) => serialize_dock_node(r),
            None => "-".to_string(),
        };
        let root = match &w.root {
            Some(r) => serialize_dock_node(r),
            None => "-".to_string(),
        };
        out.push_str(&format!(
            "w={};{};{};{};{};{}\n",
            w.id,
            w.kind.tag(),
            bounds,
            max,
            saved,
            root
        ));
    }
    out
}

/// 解析 `dl1` 文本 → 窗口列表。
///
/// 解析成功后仍需调用 [`DockLayout::isValid`] 校验不变式（KT 的 `init` 会在
/// 反序列化时抛错；Rust 侧改为显式校验，避免 panic）。
pub fn parse_dock_layout_text(text: &str, ids: &NodeIdGenerator) -> Option<DockLayout> {
    let mut lines = text.lines();
    if lines.next()? != DOCK_LAYOUT_FORMAT {
        return None;
    }
    let mut windows = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let body = line.strip_prefix("w=")?;
        let parts: Vec<&str> = body.split(';').collect();
        if parts.len() != 6 {
            return None;
        }
        let id: WindowId = parts[0].parse().ok()?;
        let kind = WindowKind::from_tag(parts[1])?;
        let bounds = if parts[2] == "-" {
            None
        } else {
            let nums: Vec<f32> = parts[2]
                .split(',')
                .map(|s| s.parse::<f32>().ok())
                .collect::<Option<Vec<f32>>>()?;
            if nums.len() != 4 {
                return None;
            }
            Some(WindowBounds {
                x: nums[0],
                y: nums[1],
                width: nums[2],
                height: nums[3],
            })
        };
        let maximized = if parts[3] == "-" {
            None
        } else {
            let dockable_id: PanelId = parts[3].parse().ok()?;
            let saved_root = if parts[4] == "-" {
                None
            } else {
                Some(parse_dock_layout(parts[4], ids)?)
            };
            Some(MaximizedState { dockable_id, saved_root })
        };
        let root = if parts[5] == "-" {
            None
        } else {
            Some(parse_dock_layout(parts[5], ids)?)
        };
        windows.push(DockWindow { id, kind, root, maximized, bounds });
    }
    Some(DockLayout { windows })
}

// ══════════════════════════ 声明式布局构造 ══════════════════════════

/// DSL 里的一个窗格。
#[derive(Clone, PartialEq, Debug)]
pub enum DockPane {
    /// 单面板。
    Leaf(PanelId),
    /// 标签组（`selected` 为选中下标，越界时钳到最后一项）。
    Tabs { ids: Vec<PanelId>, selected: usize },
    /// 锚点占位。
    Anchor(AnchorId),
    /// 已构造好的布局树（逃生舱）。
    Node(DockNode),
    /// 分割容器：方向 + 子窗格（权重决定同级占比）。
    Split { orientation: SplitOrientation, parts: Vec<DockSlot> },
}

/// 带权重的窗格：`weight` 是同级之间的相对份额（`<= 0` 视作 1）。
///
/// 与 KT 的 `child(proportion)` 同义——两栏写 `0.25 / 0.75` 即左栏占 1/4。
#[derive(Clone, PartialEq, Debug)]
pub struct DockSlot {
    /// 窗格内容。
    pub pane: DockPane,
    /// 同级相对权重。
    pub weight: f32,
}

impl DockSlot {
    fn new(pane: DockPane, weight: f32) -> Self {
        DockSlot { pane, weight: if weight > 0.0 { weight } else { 1.0 } }
    }
}

/// 窗格收集器：一个窗口 / 分割子树的内容作用域。
#[derive(Clone, Default)]
pub struct DockPaneList {
    slots: Vec<DockSlot>,
}

impl DockPaneList {
    /// 追加一个单面板窗格（同级等分）。
    pub fn dock(&mut self, id: PanelId) {
        self.dockWeighted(id, 1.0);
    }

    /// 追加一个指定权重的单面板窗格。
    pub fn dockWeighted(&mut self, id: PanelId, weight: f32) {
        self.slots.push(DockSlot::new(DockPane::Leaf(id), weight));
    }

    /// 追加一个标签组窗格（选中第一个）。
    pub fn tabs(&mut self, ids: &[PanelId]) {
        self.tabsSelected(ids, 0);
    }

    /// 追加一个标签组窗格并指定选中项。
    pub fn tabsSelected(&mut self, ids: &[PanelId], selected: usize) {
        self.tabsWeighted(ids, selected, 1.0);
    }

    /// 追加一个指定权重的标签组窗格。
    pub fn tabsWeighted(&mut self, ids: &[PanelId], selected: usize, weight: f32) {
        self.slots.push(DockSlot::new(
            DockPane::Tabs { ids: ids.to_vec(), selected },
            weight,
        ));
    }

    /// 追加一个锚点占位窗格。
    pub fn anchor(&mut self, anchor_id: AnchorId) {
        self.slots.push(DockSlot::new(DockPane::Anchor(anchor_id), 1.0));
    }

    /// 直接追加一棵已构造的布局树。
    pub fn node(&mut self, node: DockNode) {
        self.nodeWeighted(node, 1.0);
    }

    /// 见 [`Self::node`]，带权重。
    pub fn nodeWeighted(&mut self, node: DockNode, weight: f32) {
        self.slots.push(DockSlot::new(DockPane::Node(node), weight));
    }

    /// 左右分割容器：本容器在父级里占 `weight` 份额。
    pub fn row(&mut self, weight: f32, init: impl FnOnce(&mut DockPaneList)) {
        self.splitWith(SplitOrientation::Horizontal, weight, init);
    }

    /// 上下分割容器：本容器在父级里占 `weight` 份额。
    pub fn col(&mut self, weight: f32, init: impl FnOnce(&mut DockPaneList)) {
        self.splitWith(SplitOrientation::Vertical, weight, init);
    }

    /// 任意方向分割容器。
    pub fn splitWith(
        &mut self,
        orientation: SplitOrientation,
        weight: f32,
        init: impl FnOnce(&mut DockPaneList),
    ) {
        let mut sub = DockPaneList::default();
        init(&mut sub);
        self.slots.push(DockSlot::new(
            DockPane::Split { orientation, parts: sub.slots },
            weight,
        ));
    }

    /// 同级窗格数。
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn isEmpty(&self) -> bool {
        self.slots.is_empty()
    }

    /// 作为窗口内容：全部是面板时并成同一标签组（KT `window {}` 语义），
    /// 含分割/锚点窗格时按左右分割排布。
    pub fn toWindowNode(&self, nids: &NodeIdGenerator) -> Option<DockNode> {
        let tabifiable = self
            .slots
            .iter()
            .all(|s| matches!(s.pane, DockPane::Leaf(_) | DockPane::Tabs { .. }));
        if tabifiable && self.slots.len() > 1 {
            let mut ids: Vec<PanelId> = Vec::new();
            let mut selected = 0usize;
            let mut declared = false;
            for s in &self.slots {
                match &s.pane {
                    DockPane::Leaf(id) => ids.push(*id),
                    DockPane::Tabs { ids: g, selected: sel } => {
                        if !declared && *sel > 0 {
                            selected = ids.len() + (*sel).min(g.len().saturating_sub(1));
                            declared = true;
                        }
                        ids.extend(g.iter().copied());
                    }
                    _ => {}
                }
            }
            if !ids.is_empty() {
                return Some(tabs_node(nids, &ids, selected));
            }
        }
        self.toSplitNode(nids)
    }

    /// 作为分割子树（同级按权重串成二分链）。
    pub fn toSplitNode(&self, nids: &NodeIdGenerator) -> Option<DockNode> {
        chain_slots(self.slots.clone(), SplitOrientation::Horizontal, nids)
    }
}

/// 面板 id 列表 → 标签组节点。
fn tabs_node(nids: &NodeIdGenerator, ids: &[PanelId], selected: usize) -> DockNode {
    DockNode::Tabs {
        id: nids.next(),
        tabs: ids.iter().map(|&p| DockNode::leaf(nids, p)).collect(),
        selected_index: selected.min(ids.len() - 1),
    }
}

/// 单个窗格 → 布局树。
fn slot_node(slot: &DockSlot, nids: &NodeIdGenerator) -> Option<DockNode> {
    match &slot.pane {
        DockPane::Leaf(id) => Some(DockNode::leaf(nids, *id)),
        DockPane::Anchor(a) => Some(DockNode::anchor(nids, *a)),
        DockPane::Node(n) => Some(n.clone()),
        DockPane::Tabs { ids, selected } => {
            if ids.is_empty() {
                None
            } else {
                Some(tabs_node(nids, ids, *selected))
            }
        }
        DockPane::Split { orientation, parts } => chain_slots(parts.clone(), *orientation, nids),
    }
}

/// 同级窗格 → 二分链：每层首项占比 = 其权重 / 剩余权重之和。
///
/// 三栏等分因此得到 `1/3` 与 `1/2` 的级联比例，语义与逐层相对份额一致。
fn chain_slots(parts: Vec<DockSlot>, orientation: SplitOrientation, nids: &NodeIdGenerator) -> Option<DockNode> {
    let built: Vec<(f32, DockNode)> = parts
        .iter()
        .filter_map(|s| slot_node(s, nids).map(|n| (s.weight, n)))
        .collect();
    chain_built(built, orientation, nids)
}

fn chain_built(mut built: Vec<(f32, DockNode)>, orientation: SplitOrientation, nids: &NodeIdGenerator) -> Option<DockNode> {
    match built.len() {
        0 => None,
        1 => Some(built.pop().map(|(_, n)| n)?),
        n => {
            let total: f32 = built.iter().map(|(w, _)| *w).sum();
            let total = if total > 0.0 { total } else { n as f32 };
            let (weight, first) = built.remove(0);
            let second = chain_built(built, orientation, nids)?;
            Some(DockNode::split(
                nids,
                orientation,
                (weight / total).clamp(DOCK_RATIO_MIN, DOCK_RATIO_MAX),
                first,
                second,
            ))
        }
    }
}

/// 一个浮动窗口的声明。
#[derive(Clone, PartialEq, Debug)]
pub struct DockWindowSpec {
    /// 窗口 id（`None` = 自动分配，自 1 递增）。
    pub id: Option<WindowId>,
    /// 屏幕边界。
    pub bounds: WindowBounds,
    /// 窗口内容树。
    pub node: Option<DockNode>,
}

/// 顶层布局声明（KT `dock_layout {}` 的产物）。
#[derive(Clone, PartialEq, Debug, Default)]
pub struct DockLayoutSpec {
    /// 主窗口内容树。
    pub main: Option<DockNode>,
    /// 浮动窗口列表。
    pub floating: Vec<DockWindowSpec>,
}

impl DockLayoutSpec {
    /// 转成运行时模型（自动隐藏边条为空）。
    pub fn toModel(&self) -> DockModel {
        let mut m = DockModel {
            root: self.main.clone(),
            ..DockModel::empty()
        };
        for (i, w) in self.floating.iter().enumerate() {
            let Some(root) = w.node.clone() else {
                continue;
            };
            if root.collect_ids().is_empty() {
                continue;
            }
            m.floating.push(FloatingPanel {
                id: w.id.unwrap_or(i as WindowId + 1),
                root,
                x: w.bounds.x,
                y: w.bounds.y,
                w: w.bounds.width,
                h: w.bounds.height,
                saved: None,
            });
        }
        m
    }

    /// 转成窗口列表视图（持久化模型）。
    pub fn toLayout(&self) -> DockLayout {
        DockLayout::fromModel(&self.toModel())
    }
}

/// [`DockLayoutSpec`] 的构造作用域。
///
/// 持有 `NodeIdGenerator` 的克隆（计数器 `Rc<Cell>` 共享）：构造期间分配的
/// 节点 id 与传入的环境同源递增，不与动态操作撞号。
pub struct DockLayoutBuilder {
    ids: NodeIdGenerator,
    main: Option<DockNode>,
    floating: Vec<DockWindowSpec>,
}

impl DockLayoutBuilder {
    /// 以环境里的节点 id 生成器构造（同源计数）。
    pub fn new(ids: &NodeIdGenerator) -> Self {
        DockLayoutBuilder { ids: ids.clone(), main: None, floating: Vec::new() }
    }

    /// 单个面板占满主窗口。
    pub fn dock(&mut self, id: PanelId) {
        self.main = Some(DockNode::leaf(&self.ids, id));
    }

    /// 多个面板并到主窗口同一标签组。
    pub fn display(&mut self, ids: &[PanelId]) {
        self.displaySelected(ids, 0);
    }

    /// 多个面板并到主窗口同一标签组并指定选中项。
    pub fn displaySelected(&mut self, ids: &[PanelId], selected: usize) {
        let tabs: Vec<DockNode> = ids.iter().map(|&p| DockNode::leaf(&self.ids, p)).collect();
        self.main = if tabs.is_empty() {
            None
        } else {
            Some(DockNode::Tabs {
                id: self.ids.next(),
                tabs,
                selected_index: selected.min(ids.len() - 1),
            })
        };
    }

    /// 主窗口内容（多窗格 → 标签组）。
    pub fn main(&mut self, init: impl FnOnce(&mut DockPaneList)) {
        let mut sub = DockPaneList::default();
        init(&mut sub);
        self.main = sub.toWindowNode(&self.ids);
    }

    /// 直接指定主窗口树。
    pub fn mainNode(&mut self, node: DockNode) {
        self.main = Some(node);
    }

    /// 把 `id` 停靠到已有面板 `lead` 的某方向（KT `dock_on`）。
    ///
    /// `lead` 尚未出现在布局里时退化为追加到主窗口首面板。
    pub fn dockOn(&mut self, lead: PanelId, direction: DockDirection, id: PanelId, proportion: f32) {
        let group = DockNode::tabs(&self.ids, &[id]);
        self.main = Some(match self.main.take() {
            Some(r) if r.collect_ids().contains(&lead) => {
                insert_relative(&self.ids, r, lead, group, direction, proportion)
            }
            Some(r) => {
                let target = r.first_id().unwrap_or(lead);
                insert_relative(&self.ids, r, target, group, direction, proportion)
            }
            None => group,
        });
    }

    /// 在主窗口某边缘放一个锚点占位（KT `anchor_at_root`）。
    pub fn anchorAtRoot(&mut self, region: DockRegion, anchor_id: AnchorId, proportion: f32) {
        let node = DockNode::anchor(&self.ids, anchor_id);
        self.main = Some(match self.main.take() {
            Some(r) => make_split(&self.ids, r, node, region, proportion),
            None => node,
        });
    }

    /// 声明一个浮动窗口（KT `floating_window`）。
    pub fn floatingWindow(
        &mut self,
        bounds: WindowBounds,
        init: impl FnOnce(&mut DockFloatingBuilder),
    ) {
        let mut b = DockFloatingBuilder {
            ids: self.ids.clone(),
            id: None,
            bounds,
            list: DockPaneList::default(),
        };
        init(&mut b);
        let node = b.list.toWindowNode(&b.ids);
        self.floating.push(DockWindowSpec {
            id: b.id,
            bounds: b.bounds,
            node,
        });
    }
}

/// 浮动窗口声明作用域。
pub struct DockFloatingBuilder {
    ids: NodeIdGenerator,
    id: Option<WindowId>,
    bounds: WindowBounds,
    list: DockPaneList,
}

/// 浮动窗口声明作用域（见 [`DockLayoutBuilder::floatingWindow`]）。
impl DockFloatingBuilder {
    /// 指定浮动窗口 id（默认按声明顺序自动分配）。
    pub fn windowId(&mut self, id: WindowId) {
        self.id = Some(id);
    }

    /// 覆盖窗口边界。
    pub fn bounds(&mut self, bounds: WindowBounds) {
        self.bounds = bounds;
    }

    /// 浮动窗口内容（多窗格 → 标签组）。
    pub fn content(&mut self, init: impl FnOnce(&mut DockPaneList)) {
        init(&mut self.list);
    }

    /// 单个面板占满浮动窗口。
    pub fn dock(&mut self, id: PanelId) {
        self.list.dock(id);
    }

    /// 左右 / 上下分割。
    pub fn row(&mut self, proportion: f32, init: impl FnOnce(&mut DockPaneList)) {
        self.list.row(proportion, init);
    }

    /// 见 [`Self::row`]。
    pub fn col(&mut self, proportion: f32, init: impl FnOnce(&mut DockPaneList)) {
        self.list.col(proportion, init);
    }
}

/// 声明式构造布局（KT `dock_layout {}`）。
///
/// ```ignore
/// let spec = dock_layout(|l| {
///     l.main(|m| {
///         m.row(0.25, |c| c.dock(explorer));
///     });
///     l.floatingWindow(WindowBounds { x: 80.0, y: 80.0, width: 320.0, height: 240.0 }, |f| {
///         f.dock(props);
///     });
/// });
/// let state = dock_state(spec.toModel());
/// ```
pub fn dock_layout(ids: &NodeIdGenerator, init: impl FnOnce(&mut DockLayoutBuilder)) -> DockLayoutSpec {
    let mut b = DockLayoutBuilder::new(ids);
    init(&mut b);
    DockLayoutSpec { main: b.main, floating: b.floating }
}
