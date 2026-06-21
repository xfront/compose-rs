//! 停靠 MVI 归约层 —— `DockIntent → reduce(DockModel, DockRegistry, ids) → DockModel`。
//!
//! 全部布局变更都是**纯函数**：`reduce` 只读写传入的 `&mut DockModel`，
//! 契约校验只读 `&DockRegistry`，节点分配只用传入的 `&NodeIdGenerator`，
//! 不触碰任何运行时状态 / 全局量。`DockState` 的公开方法只是
//! `dispatch(intent)` 薄壳（快照当前模型 → reduce → 写回 + 应用副作用）。
//!
//! [`DockOutcome`] 承载模型之外的副作用：`active`（活动面板覆写）与
//! `ok`（操作是否生效，对应 `dockTo` / `selectTab` 等的返回值）。

use crate::docking::dock_model::{
    region_is_allowed, AnchorId, DockDirection, DockNodeId, DockRegion, DockTarget, DockingStyle,
    NodeIdGenerator, PanelId, WindowBounds, WindowId, WINDOW_MAIN,
};
use crate::docking::dock_node::{
    find_group, find_tree_position, insert_relative, make_split, parse_dock_layout, prune_node,
    remove_panel, reorder_in_group, set_active, set_proportion_by_node_id, set_ratio_by_path,
    tabs_group, DockEdge, DockNode, SavedTreePosition, DOCK_FLOATING_MIN_H, DOCK_FLOATING_MIN_W,
};
use crate::docking::dock_registry::DockRegistry;
use crate::docking::dock_state::{DockModel, FloatingPanel, HiddenPanel};

/// 停靠意图（MVI 的 Intent）：一次布局变更请求。
#[derive(Clone, Debug)]
pub enum DockIntent {
    /// 停靠到主窗口 `target` 相对位置（`None` = 根级按方向）。
    Dock { id: PanelId, target: Option<PanelId>, direction: DockDirection, ratio: f32 },
    /// 停靠进指定窗口（主窗口或浮动窗口）。
    DockIntoWindow { group: DockNode, lead: PanelId, target: Option<PanelId>, window: WindowId, direction: DockDirection, ratio: f32 },
    /// 作为标签插入到 `lead` 所在标签组的 `index` 位。
    DockAsTab { id: PanelId, lead: PanelId, index: usize },
    /// 停靠到结构化目标（KT `dock(dockable_id, target, region, proportion)`）。
    DockTo { id: PanelId, target: DockTarget, region: DockRegion, proportion: Option<f32> },
    /// 关闭面板（摘除，注册保留）。
    Close(PanelId),
    /// 关掉同组除 `id` 外的全部可关闭面板。
    CloseOthers(PanelId),
    /// 关掉同组所有可关闭面板。
    CloseAll(PanelId),
    /// 切换标签组内的活动面板。
    SwitchTab(PanelId),
    /// 组内标签重排（`index` 为移除自身后的插入位置）。
    ReorderTab { id: PanelId, index: usize },
    /// 更新指定路径上的分割比例（分割条拖拽）。
    SetSplitRatio { path: Vec<u8>, ratio: f32 },
    /// 最大化面板。
    Maximize(PanelId),
    /// 还原最大化。
    Restore,
    /// 最大化 / 还原切换。
    ToggleMaximize(PanelId),
    /// 整组自动隐藏到边缘。
    HideToEdge { id: PanelId, edge: DockEdge },
    /// 从边缘恢复整组。
    RestoreFromEdge(PanelId),
    /// 自动隐藏开关。
    ToggleAutoHide(PanelId),
    /// 悬停边条时滑出预览。
    ExpandFromEdge(PanelId),
    /// 收起滑出预览。
    CollapseToEdge,
    /// 整组浮起为窗口。
    FloatPanel(PanelId),
    /// 浮动窗口回靠到保存的位置。
    UnfloatPanel(PanelId),
    /// 浮起 / 回靠切换。
    ToggleFloat(PanelId),
    /// 移入新的浮动窗口。
    MoveToNewWindow { id: PanelId, bounds: Option<WindowBounds> },
    /// 关闭浮动窗口（面板按 `saved` 回主窗口）。
    CloseFloatingWindow(WindowId),
    /// 取消属于该窗口的最大化。
    RestoreWindow(WindowId),
    /// 整个浮动窗口回靠主窗口。
    RedockFloating { window: WindowId, target: Option<PanelId>, direction: DockDirection, ratio: f32 },
    /// 把所有浮动窗口合回主窗口。
    MergeFloatingIntoMain,
    /// 从布局中彻底移除（注册保留）。
    Undock(PanelId),
    /// 显示面板（隐藏 → 钉回；未打开 → 插入主窗口）。
    Show(PanelId),
    /// 隐藏面板（= 摘除）。
    Hide(PanelId),
    /// 重置为给定布局（清空隐藏/浮动/最大化）。
    Reset { root: DockNode },
    /// 确保主窗口里有指定锚点（幂等）。
    EnsureAnchor { anchor_id: AnchorId, region: DockRegion, proportion: f32 },
    /// 按**节点 id** 选中标签。
    SelectTab { node_id: DockNodeId, index: usize },
    /// 按**节点 id** 移动标签。
    MoveTab { node_id: DockNodeId, from: usize, to: usize },
    /// 按**节点 id** 设置分割比例。
    SetSplitProportion { node_id: DockNodeId, proportion: f32 },
    /// 分割条双击复位为均分。
    ResetSplitProportion(DockNodeId),
    /// 设置某浮动窗口的位置与尺寸（钳制最小尺寸）。
    SetFloatingRect { id: PanelId, x: f32, y: f32, w: f32, h: f32 },
    /// 设置某窗口的位置与尺寸（主窗口忽略）。
    SetWindowBounds { window: WindowId, bounds: WindowBounds },
    /// 恢复内存快照。
    RestoreCapture { snapshot: DockModel },
    /// 恢复布局树文本（只接受仍注册的面板）。
    RestoreLayout { text: String },
}

/// reduce 的副作用与结果（模型之外的全部输出）。
#[derive(Clone, Copy, Debug, Default)]
pub struct DockOutcome {
    /// 覆写活动面板（`None` = 不动；`Some(None)` = 清空）。
    pub active: Option<Option<PanelId>>,
    /// 操作是否生效（对应 `dockTo` / `selectTab` / `ensureAnchor` 等返回值）。
    pub ok: bool,
}

impl DockOutcome {
    fn none() -> Self {
        DockOutcome { active: None, ok: true }
    }

    fn failed() -> Self {
        DockOutcome { active: None, ok: false }
    }
}

// ══════════════════════════════ 纯查询辅助 ══════════════════════════════

/// 面板是否停靠在主窗口树中。
fn is_docked(m: &DockModel, id: PanelId) -> bool {
    m.root.as_ref().is_some_and(|r| r.collect_ids().contains(&id))
}

/// 面板是否处于自动隐藏。
fn is_hidden(m: &DockModel, id: PanelId) -> bool {
    m.hidden.iter().any(|h| h.items.contains(&id))
}

/// 面板是否浮动中。
fn is_floating(m: &DockModel, id: PanelId) -> bool {
    m.floating.iter().any(|f| f.contains(id))
}

/// 面板是否在布局中（停靠 / 隐藏 / 浮动都算）。
fn is_open(m: &DockModel, id: PanelId) -> bool {
    is_docked(m, id) || is_hidden(m, id) || is_floating(m, id)
}

/// 面板所在窗口 id：主窗口 = 0，浮动窗口 = 其 id。
fn window_of(m: &DockModel, id: PanelId) -> Option<WindowId> {
    if let Some(f) = m.floating.iter().find(|f| f.contains(id)) {
        return Some(f.id);
    }
    if is_docked(m, id) {
        return Some(WINDOW_MAIN);
    }
    None
}

/// `id` 所在标签组的全部成员（主窗口 / 浮动窗口）。
fn group_of(m: &DockModel, id: PanelId) -> Vec<PanelId> {
    m.root
        .as_ref()
        .and_then(|r| find_group(r, id).map(|g| g.collect_ids()))
        .or_else(|| {
            m.floating
                .iter()
                .find(|f| f.contains(id))
                .and_then(|f| find_group(&f.root, id).map(|g| g.collect_ids()))
        })
        .unwrap_or_default()
}

// ══════════════════════════════ 树变换辅助（原 DockState 私有项） ══════════════════════════════

/// 从隐藏组 / 浮动组里移除单个面板（空组删除）。
fn remove_from_aux(m: &mut DockModel, id: PanelId) {
    for h in &mut m.hidden {
        h.items.retain(|&x| x != id);
        if h.active == id {
            h.active = h.items.first().copied().unwrap_or(0);
        }
    }
    m.hidden.retain(|h| !h.items.is_empty());
    for f in &mut m.floating {
        let taken = std::mem::replace(&mut f.root, DockNode::leaf(&dummy_ids(), 0));
        if let Some(nr) = remove_panel(taken, id) {
            f.root = nr;
        }
    }
    m.floating.retain(|f| !f.root.collect_ids().is_empty());
    if m.maximized == Some(id) {
        m.maximized = None;
        m.saved_before_maximize = None;
    }
    if m.expanded == Some(id) {
        m.expanded = None;
    }
}

/// 兜底占位叶子用的生成器（`remove_from_aux` 的 `DockNode::leaf(0)` 占位）。
///
/// 占位叶子随即被 `remove_panel` 结果覆盖，id 恒不进入最终树；
/// 用一次性基址生成器避免借用调用方句柄。
fn dummy_ids() -> NodeIdGenerator {
    NodeIdGenerator::with_base(0xF000_0000)
}

/// 从主树与隐藏/浮动组中彻底摘除面板。
fn detach(m: &mut DockModel, id: PanelId) {
    if let Some(r) = m.root.take() {
        m.root = remove_panel(r, id);
    }
    remove_from_aux(m, id);
}

/// 把 `group` 插入窗口根槽的 `target` 相对位置（主窗口与浮动窗口共用）。
fn insert_group(
    ids: &NodeIdGenerator,
    root_slot: &mut Option<DockNode>,
    group: DockNode,
    target: Option<PanelId>,
    direction: DockDirection,
    ratio: f32,
) {
    *root_slot = Some(match root_slot.take() {
        Some(r) => {
            let t = target.filter(|t| r.collect_ids().contains(t));
            match t {
                Some(t) => insert_relative(ids, r, t, group, direction, ratio),
                None => {
                    if direction == DockDirection::Center {
                        match r.first_id() {
                            Some(t) => insert_relative(ids, r, t, group, DockDirection::Center, ratio),
                            None => group,
                        }
                    } else {
                        make_split(ids, r, group, direction, ratio)
                    }
                }
            }
        }
        None => group,
    });
}

/// 把一棵子树插回主窗口根（优先按 `saved` 原位）。
fn insert_into_root(ids: &NodeIdGenerator, m: &mut DockModel, group: DockNode, saved: Option<SavedTreePosition>) {
    let root = m.root.take();
    m.root = Some(match (root, saved) {
        (Some(r), Some(s)) if r.collect_ids().contains(&s.sibling) => {
            insert_relative(ids, r, s.sibling, group, s.direction, s.ratio)
        }
        (Some(r), _) => match r.first_id() {
            Some(t) => insert_relative(ids, r, t, group, DockDirection::Center, 0.3),
            None => group,
        },
        (None, _) => group,
    });
}

/// 该停靠是否合法（KT `can_dock`）：双向风格允许 + `limited_to_window`
/// 不跨窗口 + 被拖面板已注册。`DockState::canDock` 直通此纯函数。
pub fn can_dock(m: &DockModel, reg: &DockRegistry, id: PanelId, target: DockTarget, region: DockRegion) -> bool {
    let Some(dragged_info) = reg.info(id) else {
        return false;
    };
    let dragged_style = dragged_info.options.docking_style;
    let target_style = match target {
        DockTarget::OnDockable(p) => reg
            .info(p)
            .map(|i| i.options.docking_style)
            .unwrap_or(DockingStyle::Both),
        DockTarget::OnNode { window_id, node_id } => {
            let tree: Option<&DockNode> = if window_id == WINDOW_MAIN {
                m.root.as_ref()
            } else {
                m.floating.iter().find(|f| f.id == window_id).map(|f| &f.root)
            };
            tree.and_then(|r| r.find_node(node_id))
                .and_then(|n| n.active_panel())
                .and_then(|p| reg.info(p))
                .map(|i| i.options.docking_style)
                .unwrap_or(DockingStyle::Both)
        }
        DockTarget::Root { .. } | DockTarget::Anchor(_) => DockingStyle::Both,
    };
    if !region_is_allowed(region, target_style, dragged_style) {
        return false;
    }
    if dragged_info.options.limited_to_window {
        let cur = window_of(m, id);
        let dst = match target {
            DockTarget::OnDockable(p) => window_of(m, p),
            DockTarget::OnNode { window_id, .. } => Some(window_id),
            DockTarget::Root { window_id } => Some(window_id),
            DockTarget::Anchor(_) => None,
        };
        if let (Some(c), Some(d)) = (cur, dst) {
            if c != d {
                return false;
            }
        }
    }
    true
}

/// 按面板在树中的位置选最近边（几何不可用时的纯树推断版）。
fn nearest_edge_for(id: PanelId, tree: Option<&DockNode>) -> DockEdge {
    const VIEWPORT: (f32, f32, f32, f32) = (0.0, 0.0, 1000.0, 800.0);
    let (rx, ry, rw, rh) = VIEWPORT;
    let center = tree
        .and_then(|n| find_tree_position(n, id))
        .map(|p| match p.direction {
            DockDirection::West => (rx, ry + rh / 2.0),
            DockDirection::East => (rx + rw, ry + rh / 2.0),
            DockDirection::North => (rx + rw / 2.0, ry),
            DockDirection::South => (rx + rw / 2.0, ry + rh),
            _ => (rx + rw / 2.0, ry + rh / 2.0),
        })
        .unwrap_or((rx + rw / 2.0, ry + rh / 2.0));
    let dl = center.0 - rx;
    let dr = rx + rw - center.0;
    let dt = center.1 - ry;
    let db = ry + rh - center.1;
    let m = dl.min(dr).min(dt).min(db);
    if m == dl {
        DockEdge::Left
    } else if m == dr {
        DockEdge::Right
    } else if m == dt {
        DockEdge::Top
    } else {
        DockEdge::Bottom
    }
}

/// 下一个可用的浮动窗口 id（自 1 递增，`0` 留给主窗口）。
fn next_window_id(floating: &[FloatingPanel]) -> WindowId {
    floating.iter().map(|f| f.id).max().unwrap_or(WINDOW_MAIN).max(WINDOW_MAIN) + 1
}

// ══════════════════════════════ reduce ══════════════════════════════

/// MVI 归约：对 `m` 就地应用 `intent`，返回模型外的副作用。
///
/// 唯一的布局变更入口；`ids` 来自 `DockState.nodeIds()`（共享计数器）。
pub fn reduce(
    m: &mut DockModel,
    reg: &DockRegistry,
    ids: &NodeIdGenerator,
    intent: DockIntent,
) -> DockOutcome {
    match intent {
        DockIntent::Dock { id, target, direction, ratio } => {
            let group = tabs_group(ids, &[id], id);
            detach(m, id);
            insert_group(ids, &mut m.root, group, target, direction, ratio);
            DockOutcome::none()
        }
        DockIntent::DockIntoWindow { group, lead, target, window, direction, ratio } => {
            for gid in group.collect_ids() {
                detach(m, gid);
            }
            if window == WINDOW_MAIN {
                insert_group(ids, &mut m.root, group, target, direction, ratio);
            } else if let Some(f) = m.floating.iter_mut().find(|f| f.id == window) {
                let mut slot = Some(std::mem::replace(&mut f.root, DockNode::leaf(&dummy_ids(), 0)));
                insert_group(ids, &mut slot, group, target, direction, ratio);
                f.root = slot.unwrap_or_else(|| DockNode::leaf(ids, lead));
            } else {
                // 目标窗口已消失：回落主窗口根级
                insert_group(ids, &mut m.root, group, None, direction, ratio);
            }
            DockOutcome::none()
        }
        DockIntent::DockAsTab { id, lead, index } => {
            let group = tabs_group(ids, &[id], id);
            detach(m, id);
            insert_group(ids, &mut m.root, group, Some(lead), DockDirection::Center, 0.5);
            if let Some(r) = m.root.as_mut() {
                reorder_in_group(r, id, index);
            }
            for f in &mut m.floating {
                if f.contains(id) {
                    reorder_in_group(&mut f.root, id, index);
                }
            }
            DockOutcome::none()
        }
        DockIntent::DockTo { id, target, region, proportion } => {
            if !can_dock(m, reg, id, target, region) {
                return DockOutcome::failed();
            }
            let ratio = proportion.unwrap_or(match target {
                DockTarget::Root { .. } => 0.25,
                _ => 0.5,
            });
            // 解析目标 → (具体面板, 区域, 目标窗口)；浮动窗口是完整停靠目标（KT 语义）
            let resolved = match target {
                DockTarget::OnDockable(p) => Some((Some(p), region, window_of(m, p).unwrap_or(WINDOW_MAIN))),
                DockTarget::OnNode { window_id, node_id } => {
                    let found = {
                        let tree: Option<&DockNode> = if window_id == WINDOW_MAIN {
                            m.root.as_ref()
                        } else {
                            m.floating.iter().find(|f| f.id == window_id).map(|f| &f.root)
                        };
                        tree.and_then(|r| r.find_node(node_id)).and_then(|n| n.first_id())
                    };
                    found.map(|p| (Some(p), region, window_id))
                }
                DockTarget::Root { window_id } => Some((None, region, window_id)),
                DockTarget::Anchor(anchor_id) => {
                    // 锚点：优先落到占位节点上，其次并入共享该锚点的停靠项
                    let found = m.root.as_ref().and_then(|r| {
                        r.find_anchor(anchor_id)
                            .and_then(|n| n.first_id())
                            .or_else(|| {
                                r.collect_ids().into_iter().find(|&p| {
                                    reg.info(p)
                                        .and_then(|i| i.options.anchor)
                                        .map(|a| a == anchor_id)
                                        .unwrap_or(false)
                                })
                            })
                    });
                    found.map(|p| (Some(p), region, WINDOW_MAIN))
                }
            };
            match resolved {
                Some((target_panel, target_region, target_window)) => {
                    if target_window == WINDOW_MAIN {
                        let group = tabs_group(ids, &[id], id);
                        detach(m, id);
                        insert_group(ids, &mut m.root, group, target_panel, target_region, ratio);
                    } else {
                        let group = tabs_group(ids, &[id], id);
                        for gid in group.collect_ids() {
                            detach(m, gid);
                        }
                        if let Some(f) = m.floating.iter_mut().find(|f| f.id == target_window) {
                            let mut slot = Some(std::mem::replace(&mut f.root, DockNode::leaf(&dummy_ids(), 0)));
                            insert_group(ids, &mut slot, group, target_panel, target_region, ratio);
                            f.root = slot.unwrap_or_else(|| DockNode::leaf(ids, id));
                        } else {
                            insert_group(ids, &mut m.root, group, None, target_region, ratio);
                        }
                    }
                    DockOutcome::none()
                }
                // 没有占位也没有成员 → 退化为窗口根停靠
                None => {
                    let group = tabs_group(ids, &[id], id);
                    detach(m, id);
                    insert_group(ids, &mut m.root, group, None, region, ratio);
                    DockOutcome::none()
                }
            }
        }
        DockIntent::Close(id) => {
            detach(m, id);
            DockOutcome::none()
        }
        DockIntent::CloseOthers(id) => {
            let others = group_of(m, id);
            for other in others {
                if other != id && reg.info(other).is_some_and(|p| p.options.closable) {
                    detach(m, other);
                }
            }
            DockOutcome::none()
        }
        DockIntent::CloseAll(id) => {
            let others = group_of(m, id);
            for other in others {
                if reg.info(other).is_some_and(|p| p.options.closable) {
                    detach(m, other);
                }
            }
            DockOutcome::none()
        }
        DockIntent::SwitchTab(id) => {
            if let Some(r) = m.root.as_mut() {
                set_active(r, id);
            }
            for f in &mut m.floating {
                if f.contains(id) {
                    set_active(&mut f.root, id);
                }
            }
            for h in &mut m.hidden {
                if h.items.contains(&id) {
                    h.active = id;
                }
            }
            DockOutcome { active: Some(Some(id)), ok: true }
        }
        DockIntent::ReorderTab { id, index } => {
            if let Some(r) = m.root.as_mut() {
                reorder_in_group(r, id, index);
            }
            for f in &mut m.floating {
                if f.contains(id) {
                    reorder_in_group(&mut f.root, id, index);
                }
            }
            DockOutcome::none()
        }
        DockIntent::SetSplitRatio { path, ratio } => {
            if let Some(r) = m.root.as_mut() {
                set_ratio_by_path(r, &path, ratio);
            }
            DockOutcome::none()
        }
        DockIntent::Maximize(id) => {
            if m.maximized.is_none() {
                m.saved_before_maximize = m.root.clone();
                m.root = Some(DockNode::tabs(ids, &[id]));
                m.maximized = Some(id);
            }
            DockOutcome::none()
        }
        DockIntent::Restore => {
            if m.maximized.take().is_some() {
                if let Some(saved) = m.saved_before_maximize.take() {
                    m.root = Some(saved);
                }
            }
            DockOutcome::none()
        }
        DockIntent::ToggleMaximize(id) => {
            if m.maximized == Some(id) {
                if m.maximized.take().is_some() {
                    if let Some(saved) = m.saved_before_maximize.take() {
                        m.root = Some(saved);
                    }
                }
            } else if m.maximized.is_none() {
                m.saved_before_maximize = m.root.clone();
                m.root = Some(DockNode::tabs(ids, &[id]));
                m.maximized = Some(id);
            }
            DockOutcome::none()
        }
        DockIntent::HideToEdge { id, edge } => {
            let Some(root) = m.root.as_ref() else { return DockOutcome::none() };
            let Some(group) = find_group(root, id) else { return DockOutcome::none() };
            // 保留原始方向与比例（与 float_panel 一致）：`edge` 只决定边条停靠位置，
            // 不该改写恢复位置——否则面板会回到错误的一侧或使用错误比例。
            let saved = find_tree_position(root, id);
            let items = group.collect_ids();
            let active = group.active_panel().unwrap_or(id);
            let tree_before = root.clone(); // detach 前拷贝：之后 m 需要可变借用
            for gid in &items {
                detach(m, *gid);
            }
            m.hidden.push(HiddenPanel {
                edge,
                items,
                active,
                saved,
                tree_before: Some(tree_before),
            });
            DockOutcome::none()
        }
        DockIntent::RestoreFromEdge(id) => {
            let Some(pos) = m.hidden.iter().position(|h| h.items.contains(&id)) else {
                return DockOutcome::none();
            };
            let h = m.hidden.remove(pos);
            // peek 的 expanded 记录的是触发边条的 tab（通常是组内第一个），而恢复
            // 传入的是当前点击的 tab（在 peek 内 switch_tab 后可能已换人）。只按
            // 单个 id 比较会漏清：残留的 expanded 在渲染 peek 时找不到 hidden 组。
            if m.expanded.map(|p| h.items.contains(&p)).unwrap_or(false) {
                m.expanded = None;
            }
            let group = tabs_group(ids, &h.items, h.active);
            let root = m.root.take();
            // 优先整树还原：只靠 saved.sibling 会在嵌套布局里递归进错误层级。
            // 仅当当前树恰好等于「原树移除本组」时才整树还原，避免覆盖隐藏期间
            // 发生的其它停靠改动。
            let exact = h.tree_before.as_ref().filter(|before| {
                let expected: Vec<PanelId> = before
                    .collect_ids()
                    .into_iter()
                    .filter(|id| !h.items.contains(id))
                    .collect();
                let now = root.as_ref().map(|r| r.collect_ids()).unwrap_or_default();
                now.len() == expected.len() && expected.iter().all(|id| now.contains(id))
            });
            m.root = Some(if let Some(before) = exact {
                before.clone()
            } else {
                match (root, h.saved) {
                    (Some(r), Some(s)) if r.collect_ids().contains(&s.sibling) => {
                        insert_relative(ids, r, s.sibling, group, s.direction, s.ratio)
                    }
                    (Some(r), _) => match r.first_id() {
                        Some(t) => insert_relative(ids, r, t, group, DockDirection::Center, 0.3),
                        None => group,
                    },
                    (None, _) => group,
                }
            });
            DockOutcome::none()
        }
        DockIntent::ToggleAutoHide(id) => {
            if is_hidden(m, id) {
                return reduce(m, reg, ids, DockIntent::RestoreFromEdge(id));
            }
            let edge = nearest_edge_for(id, m.root.as_ref());
            return reduce(m, reg, ids, DockIntent::HideToEdge { id, edge });
        }
        DockIntent::ExpandFromEdge(id) => {
            if m.expanded != Some(id) {
                m.expanded = Some(id);
            }
            DockOutcome::none()
        }
        DockIntent::CollapseToEdge => {
            m.expanded = None;
            DockOutcome::none()
        }
        DockIntent::FloatPanel(id) => {
            if !reg.info(id).map(|i| i.options.floatable).unwrap_or(false) {
                return DockOutcome::none();
            }
            let Some(root) = m.root.as_ref() else { return DockOutcome::none() };
            let Some(group) = find_group(root, id) else { return DockOutcome::none() };
            let saved = find_tree_position(root, id);
            let items = group.collect_ids();
            let active = group.active_panel().unwrap_or(id);
            for gid in &items {
                detach(m, *gid);
            }
            let n = m.floating.len() as f32;
            m.floating.push(FloatingPanel {
                id: next_window_id(&m.floating),
                root: tabs_group(ids, &items, active),
                x: 100.0 + n * 24.0,
                y: 100.0 + n * 24.0,
                w: 400.0,
                h: 300.0,
                saved,
            });
            DockOutcome::none()
        }
        DockIntent::UnfloatPanel(id) => {
            let Some(pos) = m.floating.iter().position(|f| f.contains(id)) else {
                return DockOutcome::none();
            };
            let f = m.floating.remove(pos);
            let group = f.root.clone();
            insert_into_root(ids, m, group, f.saved);
            DockOutcome::none()
        }
        DockIntent::ToggleFloat(id) => {
            if is_floating(m, id) {
                return reduce(m, reg, ids, DockIntent::UnfloatPanel(id));
            }
            return reduce(m, reg, ids, DockIntent::FloatPanel(id));
        }
        DockIntent::MoveToNewWindow { id, bounds } => {
            let Some(info) = reg.info(id) else { return DockOutcome::none() };
            if !info.options.floatable {
                return DockOutcome::none();
            }
            let Some(root) = m.root.as_ref() else { return DockOutcome::none() };
            let Some(group) = find_group(root, id) else { return DockOutcome::none() };
            let saved = find_tree_position(root, id);
            let group = group.clone();
            let items = group.collect_ids();
            for gid in &items {
                detach(m, *gid);
            }
            let n = m.floating.len() as f32;
            let b = bounds.unwrap_or(WindowBounds {
                x: 100.0 + n * 24.0,
                y: 100.0 + n * 24.0,
                width: 400.0,
                height: 300.0,
            });
            let wid = next_window_id(&m.floating);
            m.floating.push(FloatingPanel {
                id: wid,
                root: group,
                x: b.x,
                y: b.y,
                w: b.width,
                h: b.height,
                saved,
            });
            DockOutcome::none()
        }
        DockIntent::CloseFloatingWindow(window) => {
            if window == WINDOW_MAIN {
                return DockOutcome::none();
            }
            let back = m
                .floating
                .iter()
                .find(|f| f.id == window)
                .map(|f| (f.root.collect_ids(), f.active(), f.saved.clone()));
            let Some((items, active, saved)) = back else {
                return DockOutcome::none();
            };
            if items.is_empty() {
                return DockOutcome::none();
            }
            let Some(pos) = m.floating.iter().position(|f| f.id == window) else {
                return DockOutcome::none();
            };
            m.floating.remove(pos);
            let group = tabs_group(ids, &items, active);
            insert_into_root(ids, m, group, saved);
            DockOutcome::none()
        }
        DockIntent::RestoreWindow(window) => {
            if let Some(id) = m.maximized {
                if window_of(m, id) == Some(window) {
                    return reduce(m, reg, ids, DockIntent::Restore);
                }
            }
            DockOutcome::none()
        }
        DockIntent::RedockFloating { window, target, direction, ratio } => {
            let Some(pos) = m.floating.iter().position(|f| f.id == window) else {
                return DockOutcome::none();
            };
            let f = m.floating.remove(pos);
            let group = f.root;
            for gid in group.collect_ids() {
                detach(m, gid);
            }
            insert_group(ids, &mut m.root, group, target, direction, ratio);
            DockOutcome::none()
        }
        DockIntent::MergeFloatingIntoMain => {
            let wins: Vec<WindowId> = m.floating.iter().map(|f| f.id).collect();
            for w in wins {
                reduce(m, reg, ids, DockIntent::CloseFloatingWindow(w));
            }
            DockOutcome::none()
        }
        DockIntent::Undock(id) => {
            if is_open(m, id) {
                detach(m, id);
            }
            DockOutcome::none()
        }
        DockIntent::Show(id) => {
            if reg.info(id).is_none() {
                return DockOutcome::none();
            }
            if is_hidden(m, id) {
                reduce(m, reg, ids, DockIntent::RestoreFromEdge(id));
                return DockOutcome { active: Some(Some(id)), ok: true };
            }
            if is_open(m, id) {
                return DockOutcome { active: Some(Some(id)), ok: true };
            }
            let anchor = reg.info(id).and_then(|i| i.options.anchor);
            let lead = anchor.and_then(|a| {
                m.root
                    .as_ref()
                    .and_then(|r| r.find_anchor(a))
                    .and_then(|n| n.active_panel().or_else(|| n.first_id()))
            });
            let group = tabs_group(ids, &[id], id);
            detach(m, id);
            insert_group(ids, &mut m.root, group, lead, DockDirection::Center, 0.3);
            DockOutcome { active: Some(Some(id)), ok: true }
        }
        DockIntent::Hide(id) => {
            if is_open(m, id) {
                detach(m, id);
            }
            DockOutcome::none()
        }
        DockIntent::Reset { root } => {
            *m = DockModel::new(root);
            DockOutcome::none()
        }
        DockIntent::EnsureAnchor { anchor_id, region, proportion } => {
            // 已存在：树里有占位，或任一**已注册**面板声明占用该锚点（不必已打开）。
            let anchor_taken = |p: PanelId| {
                reg.info(p)
                    .and_then(|i| i.options.anchor)
                    .map(|a| a == anchor_id)
                    .unwrap_or(false)
            };
            let exists = m.root.as_ref().is_some_and(|r| {
                r.contains_anchor(anchor_id) || r.collect_ids().into_iter().any(anchor_taken)
            }) || reg.ids().into_iter().any(anchor_taken);
            if exists {
                return DockOutcome::failed();
            }
            let anchor = DockNode::anchor(ids, anchor_id);
            let root = m.root.take();
            m.root = Some(match root {
                Some(r) => match region {
                    DockRegion::Center => match r.first_id() {
                        Some(t) => insert_relative(ids, r, t, anchor, DockDirection::Center, proportion),
                        None => anchor,
                    },
                    DockRegion::North => make_split(ids, r, anchor, DockDirection::North, proportion),
                    DockRegion::South => make_split(ids, r, anchor, DockDirection::South, proportion),
                    DockRegion::East => make_split(ids, r, anchor, DockDirection::East, proportion),
                    DockRegion::West => make_split(ids, r, anchor, DockDirection::West, proportion),
                },
                None => anchor,
            });
            DockOutcome::none()
        }
        DockIntent::SelectTab { node_id, index } => {
            let mut ok = false;
            if let Some(r) = m.root.as_mut() {
                if let Some(DockNode::Tabs { tabs, selected_index, .. }) = r.find_node_mut(node_id) {
                    if index < tabs.len() {
                        *selected_index = index;
                        ok = true;
                    }
                }
            }
            DockOutcome { active: None, ok }
        }
        DockIntent::MoveTab { node_id, from, to } => {
            let mut ok = false;
            if let Some(r) = m.root.as_mut() {
                if let Some(DockNode::Tabs { tabs, .. }) = r.find_node_mut(node_id) {
                    if from < tabs.len() && to < tabs.len() && from != to {
                        let item = tabs.remove(from);
                        tabs.insert(to, item);
                        ok = true;
                    }
                }
            }
            DockOutcome { active: None, ok }
        }
        DockIntent::SetSplitProportion { node_id, proportion } => {
            let mut ok = false;
            if let Some(r) = m.root.as_mut() {
                ok = set_proportion_by_node_id(r, node_id, proportion);
            }
            DockOutcome { active: None, ok }
        }
        DockIntent::ResetSplitProportion(node_id) => {
            reduce(m, reg, ids, DockIntent::SetSplitProportion { node_id, proportion: 0.5 })
        }
        DockIntent::SetFloatingRect { id, x, y, w, h } => {
            if let Some(f) = m.floating.iter_mut().find(|f| f.contains(id)) {
                f.x = x;
                f.y = y;
                f.w = w.max(DOCK_FLOATING_MIN_W);
                f.h = h.max(DOCK_FLOATING_MIN_H);
            }
            DockOutcome::none()
        }
        DockIntent::SetWindowBounds { window, bounds } => {
            if window != WINDOW_MAIN {
                if let Some(f) = m.floating.iter_mut().find(|f| f.id == window) {
                    f.x = bounds.x;
                    f.y = bounds.y;
                    f.w = bounds.width;
                    f.h = bounds.height;
                }
            }
            DockOutcome::none()
        }
        DockIntent::RestoreCapture { snapshot } => {
            *m = snapshot;
            DockOutcome::none()
        }
        DockIntent::RestoreLayout { text } => {
            let Some(node) = parse_dock_layout(&text, ids) else {
                return DockOutcome::failed();
            };
            let Some(node) = prune_node(node, &|id| reg.exists(id)) else {
                return DockOutcome::failed();
            };
            m.root = Some(node);
            m.maximized = None;
            m.saved_before_maximize = None;
            m.expanded = None;
            DockOutcome::none()
        }
    }
}
