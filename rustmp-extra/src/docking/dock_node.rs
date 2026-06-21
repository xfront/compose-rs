//! 停靠布局树 —— 对齐 compose-docking 的 `model/DockNode.kt` 与引擎树操作。
//!
//! 树只有四种形态：
//! * [`DockNode::Leaf`] 单个停靠面板；
//! * [`DockNode::Split`] 二分节点（左右并排 / 上下堆叠 + 比例）；
//! * [`DockNode::Tabs`] 标签组（成员恒为 Leaf，带选中下标）；
//! * [`DockNode::Anchor`] 命名占位锚点（成员全部离开后仍保留槽位）。
//!
//! 节点带**稳定 id**（`DockNodeId`），随布局持久化，作为每节点 UI 状态的 key。
//! 出于 Rust 语义考虑，`PartialEq` 比较**结构**（忽略节点 id），便于
//! 「同形状、不同 id」的树互相比较。
//!
//! 同时提供几何单一真源（分割矩形 / 5 区判定 / 最小尺寸钳制）与树文本序列化
//! （`L/S/T/A` 格式，解析端兼容旧格式）。

use crate::docking::dock_model::{
    AnchorId, DockDirection, DockNodeId, DockRect, DockingSettings, DockingTheme,
    NodeIdGenerator, PanelId,
};
use crate::docking::dock_registry::DockRegistry;

// ══════════════════════════════ 常量 ══════════════════════════════

/// 分割条视觉宽度（px）。
pub const DOCK_SPLITTER_PX: f32 = 4.0;
/// 标签栏 / 单面板头高度（px）。
pub const DOCK_HEADER_H: f32 = 30.0;
/// 按下到进入拖拽的位移阈值（px）。
pub const DOCK_DRAG_THRESHOLD: f32 = 5.0;
/// 5 区罗盘的相对阈值（先判上下再判左右）。
pub const DOCK_ZONE_THRESHOLD: f32 = 0.28;
/// 整窗外缘停靠带宽度（px）：贴到容器任一边这条带内即视为整窗停靠，
/// 优先于组内罗盘（VS：从底部工具窗拖到左/右屏边 = 全高侧栏，而非底部条二分）。
pub const DOCK_OUTER_EDGE_GRAB: f32 = 24.0;
/// 分割子区域最小尺寸（px）。
pub const DOCK_MIN_EXTENT: f32 = 60.0;
/// 自动隐藏边条厚度（px）。
pub const DOCK_STRIP_THICKNESS: f32 = 30.0;
/// 比例下限 / 上限。
pub const DOCK_RATIO_MIN: f32 = 0.05;
pub const DOCK_RATIO_MAX: f32 = 0.95;
/// 浮动窗口最小尺寸。
pub const DOCK_FLOATING_MIN_W: f32 = 200.0;
pub const DOCK_FLOATING_MIN_H: f32 = 150.0;
/// VS 停靠指南针单格尺寸 / 间距（px）。
pub const DOCK_GUIDE_SIZE: f32 = 34.0;
pub const DOCK_GUIDE_GAP: f32 = 5.0;
/// 指南命中额外容差（px）——VS 的指南吸附区比图标略大。
pub const DOCK_GUIDE_PAD: f32 = 5.0;
/// 标签头最大宽度（超出按测量截断加省略号）。
pub const DOCK_TAB_MAX_W: f32 = 190.0;

// ══════════════════════════════ 枚举 ══════════════════════════════

/// 自动隐藏边缘。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockEdge {
    Left,
    Right,
    Top,
    Bottom,
}

impl DockEdge {
    /// 序列化序号。
    pub fn index(self) -> u8 {
        match self {
            DockEdge::Left => 0,
            DockEdge::Right => 1,
            DockEdge::Top => 2,
            DockEdge::Bottom => 3,
        }
    }

    /// 由序号反解。
    pub fn from_index(v: u8) -> Option<Self> {
        Some(match v {
            0 => DockEdge::Left,
            1 => DockEdge::Right,
            2 => DockEdge::Top,
            3 => DockEdge::Bottom,
            _ => return None,
        })
    }

    /// 左右边条（边条文字竖排）。
    pub fn is_side(self) -> bool {
        matches!(self, DockEdge::Left | DockEdge::Right)
    }

    /// 该边缘对应的停靠方向。
    pub fn direction(self) -> DockDirection {
        match self {
            DockEdge::Left => DockDirection::West,
            DockEdge::Right => DockDirection::East,
            DockEdge::Top => DockDirection::North,
            DockEdge::Bottom => DockDirection::South,
        }
    }
}

/// 分割方向。语义与参考实现一致：`Horizontal` = 左右并排（竖直分割条），
/// `Vertical` = 上下堆叠（水平分割条）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SplitOrientation {
    Horizontal,
    Vertical,
}

impl SplitOrientation {
    /// 序列化标签。
    pub fn tag(self) -> char {
        match self {
            SplitOrientation::Horizontal => 'H',
            SplitOrientation::Vertical => 'V',
        }
    }

    /// 由标签反解。
    pub fn from_tag(c: &str) -> Option<Self> {
        match c {
            "H" => Some(SplitOrientation::Horizontal),
            "V" => Some(SplitOrientation::Vertical),
            _ => None,
        }
    }
}

// ══════════════════════════════ 节点 id ══════════════════════════════

// 节点 id 由调用方显式传入 `&NodeIdGenerator`（`DockState.nodeIds()` 提供；
// 计数器经 `Rc<Cell>` 共享，克隆句柄同源递增），
// 本模块不再持有任何全局生成器。

// ══════════════════════════════ 布局树 ══════════════════════════════

/// 停靠布局树节点（KT `DockNode`）。
#[derive(Clone, Debug)]
pub enum DockNode {
    /// 单个停靠面板（KT `DockNode.Leaf`）。
    Leaf {
        id: DockNodeId,
        /// 面板 id。
        dockable_id: PanelId,
    },
    /// 二分节点（KT `DockNode.Split`）。
    Split {
        id: DockNodeId,
        orientation: SplitOrientation,
        /// `first` 占比（0..1）。
        proportion: f32,
        first: Box<DockNode>,
        second: Box<DockNode>,
    },
    /// 标签组（KT `DockNode.Tabs`）；成员恒为 [`DockNode::Leaf`]。
    Tabs {
        id: DockNodeId,
        tabs: Vec<DockNode>,
        selected_index: usize,
    },
    /// 命名占位锚点（KT `DockNode.Anchor`）：最后一个成员离开后还原此占位。
    Anchor {
        id: DockNodeId,
        anchor_id: AnchorId,
    },
}

impl PartialEq for DockNode {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                DockNode::Leaf { dockable_id: a, .. },
                DockNode::Leaf { dockable_id: b, .. },
            ) => a == b,
            (
                DockNode::Split { orientation: o1, proportion: p1, first: f1, second: s1, .. },
                DockNode::Split { orientation: o2, proportion: p2, first: f2, second: s2, .. },
            ) => o1 == o2 && p1 == p2 && f1 == f2 && s1 == s2,
            (
                DockNode::Tabs { tabs: t1, selected_index: i1, .. },
                DockNode::Tabs { tabs: t2, selected_index: i2, .. },
            ) => t1 == t2 && i1 == i2,
            (
                DockNode::Anchor { anchor_id: a, .. },
                DockNode::Anchor { anchor_id: b, .. },
            ) => a == b,
            _ => false,
        }
    }
}

impl DockNode {
    /// 单面板叶子（KT `Leaf`）—— 不带标签条的单面板停靠。
    pub fn leaf(ids: &NodeIdGenerator, dockable_id: PanelId) -> Self {
        DockNode::Leaf { id: ids.next(), dockable_id }
    }

    /// 由若干面板构造标签组（成员为叶子，选中第一个）。
    pub fn tabs(ids: &NodeIdGenerator, items: &[PanelId]) -> Self {
        DockNode::Tabs {
            id: ids.next(),
            tabs: items.iter().map(|&p| DockNode::leaf(ids, p)).collect(),
            selected_index: 0,
        }
    }

    /// 二分节点构造（比例钳制在 `[DOCK_RATIO_MIN, DOCK_RATIO_MAX]`）。
    pub fn split(ids: &NodeIdGenerator, orientation: SplitOrientation, proportion: f32, first: DockNode, second: DockNode) -> Self {
        DockNode::Split {
            id: ids.next(),
            orientation,
            proportion: proportion.clamp(DOCK_RATIO_MIN, DOCK_RATIO_MAX),
            first: Box::new(first),
            second: Box::new(second),
        }
    }

    /// 命名锚点占位（KT `Anchor`）。
    pub fn anchor(ids: &NodeIdGenerator, anchor_id: AnchorId) -> Self {
        DockNode::Anchor { id: ids.next(), anchor_id }
    }

    /// 本节点 id。
    pub fn id(&self) -> DockNodeId {
        match self {
            DockNode::Leaf { id, .. }
            | DockNode::Split { id, .. }
            | DockNode::Tabs { id, .. }
            | DockNode::Anchor { id, .. } => *id,
        }
    }

    /// 全部面板 id（按树序）。
    pub fn collect_ids(&self) -> Vec<PanelId> {
        match self {
            DockNode::Leaf { dockable_id, .. } => vec![*dockable_id],
            DockNode::Tabs { tabs, .. } => {
                let mut v = Vec::new();
                for t in tabs {
                    v.extend(t.collect_ids());
                }
                v
            }
            DockNode::Split { first, second, .. } => {
                let mut v = first.collect_ids();
                v.extend(second.collect_ids());
                v
            }
            DockNode::Anchor { .. } => Vec::new(),
        }
    }

    /// 子树中第一个面板 id。
    pub fn first_id(&self) -> Option<PanelId> {
        match self {
            DockNode::Leaf { dockable_id, .. } => Some(*dockable_id),
            DockNode::Tabs { tabs, .. } => tabs.first().and_then(|t| t.first_id()),
            DockNode::Split { first, .. } => first.first_id(),
            DockNode::Anchor { .. } => None,
        }
    }

    /// 本节点作为「标签组」时的面板 id 列表（Leaf → 自身；Tabs → 成员）。
    pub fn group_panels(&self) -> Vec<PanelId> {
        match self {
            DockNode::Leaf { dockable_id, .. } => vec![*dockable_id],
            DockNode::Tabs { tabs, .. } => tabs.iter().flat_map(|t| t.collect_ids()).collect(),
            _ => Vec::new(),
        }
    }

    /// 本节点作为「标签组」时的当前面板。
    pub fn active_panel(&self) -> Option<PanelId> {
        match self {
            DockNode::Leaf { dockable_id, .. } => Some(*dockable_id),
            DockNode::Tabs { tabs, selected_index, .. } => {
                tabs.get(*selected_index).and_then(|t| t.first_id())
            }
            _ => None,
        }
    }

    /// 按节点 id 查找子树节点。
    pub fn find_node(&self, id: DockNodeId) -> Option<&DockNode> {
        if self.id() == id {
            return Some(self);
        }
        match self {
            DockNode::Split { first, second, .. } => {
                first.find_node(id).or_else(|| second.find_node(id))
            }
            DockNode::Tabs { tabs, .. } => tabs.iter().find_map(|t| t.find_node(id)),
            _ => None,
        }
    }

    /// 按面板 id 查找其叶子节点。
    pub fn find_leaf(&self, panel: PanelId) -> Option<&DockNode> {
        match self {
            DockNode::Leaf { dockable_id, .. } if *dockable_id == panel => Some(self),
            DockNode::Split { first, second, .. } => {
                first.find_leaf(panel).or_else(|| second.find_leaf(panel))
            }
            DockNode::Tabs { tabs, .. } => tabs.iter().find_map(|t| t.find_leaf(panel)),
            _ => None,
        }
    }

    /// 按**节点 id** 查找子树节点（可变）。
    pub fn find_node_mut(&mut self, id: DockNodeId) -> Option<&mut DockNode> {
        if self.id() == id {
            return Some(self);
        }
        match self {
            DockNode::Split { first, second, .. } => {
                first.find_node_mut(id).or_else(|| second.find_node_mut(id))
            }
            DockNode::Tabs { tabs, .. } => tabs.iter_mut().find_map(|t| t.find_node_mut(id)),
            _ => None,
        }
    }

    /// 按锚点 id 查找占位节点。
    pub fn find_anchor(&self, anchor_id: AnchorId) -> Option<&DockNode> {
        match self {
            DockNode::Anchor { anchor_id: a, .. } if *a == anchor_id => Some(self),
            DockNode::Split { first, second, .. } => {
                first.find_anchor(anchor_id).or_else(|| second.find_anchor(anchor_id))
            }
            DockNode::Tabs { tabs, .. } => tabs.iter().find_map(|t| t.find_anchor(anchor_id)),
            _ => None,
        }
    }

    /// 选中的标签页（叶子）。
    pub fn selected_tab(&self) -> Option<&DockNode> {
        match self {
            DockNode::Tabs { tabs, selected_index, .. } => tabs.get(*selected_index),
            _ => None,
        }
    }

    /// 子树中是否含指定锚点。
    pub fn contains_anchor(&self, anchor_id: AnchorId) -> bool {
        match self {
            DockNode::Anchor { anchor_id: a, .. } => *a == anchor_id,
            DockNode::Split { first, second, .. } => {
                first.contains_anchor(anchor_id) || second.contains_anchor(anchor_id)
            }
            DockNode::Tabs { tabs, .. } => tabs.iter().any(|t| t.contains_anchor(anchor_id)),
            _ => false,
        }
    }
}

// ══════════════════════════════ 树操作 ══════════════════════════════

/// 由面板列表构造标签组，并选中指定面板（KT `Tabs(selected_index)` 语义）。
pub fn tabs_group(ids: &NodeIdGenerator, items: &[PanelId], active: PanelId) -> DockNode {
    let tabs: Vec<DockNode> = items.iter().map(|&p| DockNode::leaf(ids, p)).collect();
    let selected_index = tabs
        .iter()
        .position(|t| t.collect_ids().contains(&active))
        .unwrap_or(0);
    DockNode::Tabs { id: ids.next(), tabs, selected_index }
}

/// 把「单叶子组」摊平成叶子（其它形态原样返回）——并入标签组时用。
pub fn as_leaf(node: DockNode) -> DockNode {
    match node {
        DockNode::Tabs { tabs, .. } if tabs.len() == 1 => tabs.into_iter().next().unwrap(),
        other => other,
    }
}

/// 从树中移除一个面板；标签组删空返回 `None`，`Split` 某侧空则提升兄弟节点
/// （自动消除多余分割层）。锚点占位不受影响。
pub fn remove_panel(node: DockNode, id: PanelId) -> Option<DockNode> {
    match node {
        DockNode::Leaf { id: nid, dockable_id } => {
            if dockable_id == id {
                None
            } else {
                Some(DockNode::Leaf { id: nid, dockable_id })
            }
        }
        DockNode::Tabs { id: nid, mut tabs, mut selected_index } => {
            let before = tabs.len();
            tabs.retain(|t| !t.collect_ids().contains(&id));
            if tabs.is_empty() {
                return None;
            }
            if tabs.len() != before && selected_index >= tabs.len() {
                selected_index = 0;
            }
            Some(DockNode::Tabs { id: nid, tabs, selected_index })
        }
        DockNode::Split { id: nid, orientation, proportion, first, second } => {
            let a = remove_panel(*first, id);
            let b = remove_panel(*second, id);
            match (a, b) {
                (Some(a), Some(b)) => Some(DockNode::Split {
                    id: nid,
                    orientation,
                    proportion,
                    first: Box::new(a),
                    second: Box::new(b),
                }),
                (Some(a), None) | (None, Some(a)) => Some(a),
                (None, None) => None,
            }
        }
        anchor @ DockNode::Anchor { .. } => Some(anchor),
    }
}

/// 方向 → 二分节点。`WEST/EAST` 左右分割，`NORTH/SOUTH` 上下分割；
/// 记住 `proportion / 1-proportion` 的方向语义（新面板占 `proportion` 份额）。
pub fn make_split(ids: &NodeIdGenerator, existing: DockNode, new: DockNode, dir: DockDirection, proportion: f32) -> DockNode {
    let r = proportion.clamp(DOCK_RATIO_MIN, DOCK_RATIO_MAX);
    match dir {
        DockDirection::West => DockNode::split(ids, SplitOrientation::Horizontal, r, new, existing),
        DockDirection::East => DockNode::split(ids, SplitOrientation::Horizontal, 1.0 - r, existing, new),
        DockDirection::North => DockNode::split(ids, SplitOrientation::Vertical, r, new, existing),
        DockDirection::South => DockNode::split(ids, SplitOrientation::Vertical, 1.0 - r, existing, new),
        DockDirection::Center => DockNode::split(ids, SplitOrientation::Horizontal, 1.0 - r, existing, new),
    }
}

/// 相对 `target` 插入 `new`；`CENTER` 并入目标标签组（目标为单面板时升级为标签组），
/// 其余方向建新分割。
pub fn insert_relative(
    ids: &NodeIdGenerator,
    node: DockNode,
    target: PanelId,
    new: DockNode,
    dir: DockDirection,
    proportion: f32,
) -> DockNode {
    let in_first = match &node {
        DockNode::Split { first, .. } => first.collect_ids().contains(&target),
        _ => node.collect_ids().contains(&target),
    };
    match node {
        DockNode::Leaf { id: nid, dockable_id } if dockable_id == target => {
            if dir == DockDirection::Center {
                // 单面板升级为标签组：目标在前，新面板在后。
                DockNode::Tabs {
                    id: nid,
                    tabs: vec![DockNode::Leaf { id: nid, dockable_id }, as_leaf(new)],
                    selected_index: 0,
                }
            } else {
                make_split(ids, DockNode::Leaf { id: nid, dockable_id }, new, dir, proportion)
            }
        }
        DockNode::Tabs { id: nid, mut tabs, selected_index }
            if tabs.iter().any(|t| t.collect_ids().contains(&target)) =>
        {
            if dir == DockDirection::Center {
                for t in as_leaf(new).group_panels() {
                    if !tabs.iter().any(|x| x.collect_ids().contains(&t)) {
                        tabs.push(DockNode::leaf(ids, t));
                    }
                }
                DockNode::Tabs { id: nid, tabs, selected_index }
            } else {
                make_split(ids, DockNode::Tabs { id: nid, tabs, selected_index }, new, dir, proportion)
            }
        }
        DockNode::Split { id: nid, orientation, proportion: r, first, second } => {
            if in_first {
                DockNode::Split {
                    id: nid,
                    orientation,
                    proportion: r,
                    first: Box::new(insert_relative(ids, *first, target, new, dir, proportion)),
                    second,
                }
            } else {
                DockNode::Split {
                    id: nid,
                    orientation,
                    proportion: r,
                    first,
                    second: Box::new(insert_relative(ids, *second, target, new, dir, proportion)),
                }
            }
        }
        other => make_split(ids, other, new, dir, proportion),
    }
}

/// 按路径更新某一层分割比例（路径元素 `0 = first`、`1 = second`）。
/// 用路径而非面板 id，避免「同 id 出现在多层」时改错祖先。
pub fn set_ratio_by_path(node: &mut DockNode, path: &[u8], ratio: f32) {
    // `path` 寻址的是分割节点**自身**（与渲染层传入的 splitter_path 一致）：
    // 根分割 = []，其 second 子分割 = [1]，再下一层 first = [1,0]。
    if let DockNode::Split { proportion: r, first, second, .. } = node {
        if path.is_empty() {
            *r = ratio.clamp(DOCK_RATIO_MIN, DOCK_RATIO_MAX);
            return;
        }
        let child = if path[0] == 0 { first } else { second };
        set_ratio_by_path(child, &path[1..], ratio);
    }
}

/// 读取指定路径分割节点的当前比例（Esc 取消拖拽时恢复原值用）。
pub fn ratio_by_path(node: &DockNode, path: &[u8]) -> Option<f32> {
    match node {
        DockNode::Split { proportion, first, second, .. } => {
            if path.is_empty() {
                Some(*proportion)
            } else {
                let child = if path[0] == 0 { first } else { second };
                ratio_by_path(child, &path[1..])
            }
        }
        _ => None,
    }
}

/// 按**节点 id** 更新分割比例（KT `set_split_proportion(node_id, proportion)`）。
pub fn set_proportion_by_node_id(node: &mut DockNode, node_id: DockNodeId, proportion: f32) -> bool {
    if node.id() == node_id {
        if let DockNode::Split { proportion: r, .. } = node {
            *r = proportion.clamp(DOCK_RATIO_MIN, DOCK_RATIO_MAX);
            return true;
        }
        return false;
    }
    match node {
        DockNode::Split { first, second, .. } => {
            set_proportion_by_node_id(first, node_id, proportion)
                || set_proportion_by_node_id(second, node_id, proportion)
        }
        DockNode::Tabs { tabs, .. } => tabs
            .iter_mut()
            .any(|t| set_proportion_by_node_id(t, node_id, proportion)),
        _ => false,
    }
}

/// 找到含该面板的「组」节点（标签组或单叶子）。
pub fn find_group(node: &DockNode, id: PanelId) -> Option<DockNode> {
    match node {
        DockNode::Leaf { dockable_id, .. } if *dockable_id == id => Some(node.clone()),
        DockNode::Leaf { .. } => None,
        DockNode::Tabs { .. } => {
            if node.collect_ids().contains(&id) {
                Some(node.clone())
            } else {
                None
            }
        }
        DockNode::Split { first, second, .. } => {
            find_group(first, id).or_else(|| find_group(second, id))
        }
        DockNode::Anchor { .. } => None,
    }
}

/// 选中某面板所在的标签组（KT `select_tab` 的语义，按面板 id）。
pub fn set_active(node: &mut DockNode, id: PanelId) {
    match node {
        DockNode::Tabs { tabs, selected_index, .. } => {
            if let Some(pos) = tabs.iter().position(|t| t.collect_ids().contains(&id)) {
                *selected_index = pos;
            }
        }
        DockNode::Split { first, second, .. } => {
            set_active(first, id);
            set_active(second, id);
        }
        _ => {}
    }
}

/// 在同一标签组内把 `id` 移到 `insert_index`（0..len）。
pub fn reorder_in_group(node: &mut DockNode, id: PanelId, insert_index: usize) {
    if let DockNode::Tabs { tabs, .. } = node {
        if let Some(from) = tabs.iter().position(|t| t.collect_ids().contains(&id)) {
            let mut v = tabs.clone();
            let item = v.remove(from);
            let to = insert_index.min(v.len());
            v.insert(to, item);
            *tabs = v;
        }
    } else if let DockNode::Split { first, second, .. } = node {
        reorder_in_group(first, id, insert_index);
        reorder_in_group(second, id, insert_index);
    }
}

/// 恢复位置：兄弟面板 + 相对方向 + 当时的分割比例。
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SavedTreePosition {
    /// 兄弟面板 id。
    pub sibling: PanelId,
    /// 相对兄弟的方向。
    pub direction: DockDirection,
    /// 当时的分割比例。
    pub ratio: f32,
}

/// 记录面板在树中**直接父分割**的位置（兄弟 + 方向 + 比例），供浮动/自动隐藏后精确恢复。
///
/// 必须递归到包含 `id` 的最深分割：只要 `id` 落在某个 Split 的 second 分支就停，
/// 嵌套布局（IDE 的「左导航 / 中文档 / 右属性」）会把最右面板恢复到最左兄弟旁边。
pub fn find_tree_position(node: &DockNode, id: PanelId) -> Option<SavedTreePosition> {
    let DockNode::Split { orientation, proportion, first, second, .. } = node else {
        return None;
    };
    // 只有「直接包含 id 的组 / 叶子 / 锚点」的另一侧才是真正的兄弟；
    // 若这一侧本身还是 Split，id 位于更深子树，必须继续递归下去。
    let is_direct = |n: &DockNode| {
        matches!(
            n,
            DockNode::Tabs { .. } | DockNode::Leaf { .. } | DockNode::Anchor { .. }
        )
    };
    if first.collect_ids().contains(&id) {
        if is_direct(first) {
            if let Some(sibling) = second.first_id() {
                return Some(SavedTreePosition {
                    sibling,
                    direction: if *orientation == SplitOrientation::Horizontal {
                        DockDirection::West
                    } else {
                        DockDirection::North
                    },
                    ratio: *proportion,
                });
            }
        }
        return find_tree_position(first, id);
    }
    if second.collect_ids().contains(&id) {
        if is_direct(second) {
            if let Some(sibling) = first.first_id() {
                return Some(SavedTreePosition {
                    sibling,
                    direction: if *orientation == SplitOrientation::Horizontal {
                        DockDirection::East
                    } else {
                        DockDirection::South
                    },
                    ratio: 1.0 - *proportion,
                });
            }
        }
        return find_tree_position(second, id);
    }
    None
}

/// 沿「根 → 该面板」的 Split 路径递归，取**最后一个分叉方向**（离面板最近的边）：
/// 底部 → `Bottom`，其余三边按方向返回；中央/未找到 → `None`（走偏好兜底）。
pub fn edge_in_tree(node: &DockNode, id: PanelId, current: Option<DockEdge>) -> Option<DockEdge> {
    match node {
        DockNode::Leaf { dockable_id, .. } if *dockable_id == id => current,
        DockNode::Tabs { tabs, .. } => {
            for child in tabs {
                if child.collect_ids().contains(&id) {
                    return edge_in_tree(child, id, current);
                }
            }
            None
        }
        DockNode::Split { orientation, first, second, .. } => {
            let in_first = first.collect_ids().contains(&id);
            let in_second = second.collect_ids().contains(&id);
            let next = if in_first {
                Some(match orientation {
                    // 已在底部区（外层 Vertical second）：区内左右拆分不改变「底边」判定。
                    SplitOrientation::Horizontal if current == Some(DockEdge::Bottom) => DockEdge::Bottom,
                    SplitOrientation::Horizontal => DockEdge::Left,
                    SplitOrientation::Vertical => DockEdge::Top,
                })
            } else if in_second {
                Some(match orientation {
                    SplitOrientation::Horizontal if current == Some(DockEdge::Bottom) => DockEdge::Bottom,
                    SplitOrientation::Horizontal => DockEdge::Right,
                    SplitOrientation::Vertical => DockEdge::Bottom,
                })
            } else {
                return None;
            };
            edge_in_tree(first, id, next).or_else(|| edge_in_tree(second, id, next))
        }
        _ => None,
    }
}

// ══════════════════════════════ 几何 ══════════════════════════════

/// 几何单一真源：给定矩形与分割节点，算出两个子矩形（渲染/预览/命中一致）。
/// 分割条宽度从停靠主题读取。
pub fn dock_split_bounds(th: &DockingTheme, orientation: SplitOrientation, ratio: f32, rect: DockRect) -> (DockRect, DockRect) {
    let (x, y, w, h) = rect;
    let sp = th.splitter_width;
    match orientation {
        SplitOrientation::Horizontal => {
            let fw = (w * ratio - sp / 2.0).max(0.0);
            let sw = (w * (1.0 - ratio) - sp / 2.0).max(0.0);
            ((x, y, fw, h), (x + fw + sp, y, sw, h))
        }
        SplitOrientation::Vertical => {
            let fh = (h * ratio - sp / 2.0).max(0.0);
            let sh = (h * (1.0 - ratio) - sp / 2.0).max(0.0);
            ((x, y, w, fh), (x, y + fh + sp, w, sh))
        }
    }
}

/// 点是否落在矩形内（右/下边界闭区间）。
pub fn point_in(rect: DockRect, x: f32, y: f32) -> bool {
    x >= rect.0 && x <= rect.0 + rect.2 && y >= rect.1 && y <= rect.1 + rect.3
}

/// 5 区判定：先上下后左右，角落归 N/S；中心为合并标签。
pub fn dock_direction_in_rect(rect: DockRect, x: f32, y: f32) -> DockDirection {
    if rect.2 <= 0.0 || rect.3 <= 0.0 {
        return DockDirection::Center;
    }
    let rx = (x - rect.0) / rect.2;
    let ry = (y - rect.1) / rect.3;
    let t = DOCK_ZONE_THRESHOLD;
    if ry < t {
        DockDirection::North
    } else if ry > 1.0 - t {
        DockDirection::South
    } else if rx < t {
        DockDirection::West
    } else if rx > 1.0 - t {
        DockDirection::East
    } else {
        DockDirection::Center
    }
}

/// 拖放预览矩形（目标面板的半区或整体）。
pub fn dock_preview_rect(rect: DockRect, dir: DockDirection) -> DockRect {
    let (x, y, w, h) = rect;
    match dir {
        DockDirection::North => (x, y, w, h / 2.0),
        DockDirection::South => (x, y + h / 2.0, w, h / 2.0),
        DockDirection::West => (x, y, w / 2.0, h),
        DockDirection::East => (x + w / 2.0, y, w / 2.0, h),
        DockDirection::Center => rect,
    }
}

/// 单面板沿某轴的最小尺寸（未指定则取 `settings` 的全局值）。
pub fn leaf_min_along(reg: &DockRegistry, id: PanelId, along_width: bool, settings: DockingSettings) -> f32 {
    match reg.info(id).and_then(|i| i.options.min_size) {
        Some((w, h)) => {
            if along_width {
                w
            } else {
                h
            }
        }
        None => {
            if along_width {
                settings.min_pane_w
            } else {
                settings.min_pane_h
            }
        }
    }
}

/// 子树沿某轴所需的最小尺寸（对齐 KT `clamp_proportion` 的尺寸传播）。
///
/// 同轴分割累加、异轴分割取最大——嵌套分割时两侧的可压缩量不同。
pub fn min_extent_along(reg: &DockRegistry, node: &DockNode, along_width: bool, settings: DockingSettings) -> f32 {
    match node {
        DockNode::Leaf { dockable_id, .. } => leaf_min_along(reg, *dockable_id, along_width, settings),
        DockNode::Anchor { .. } => 0.0,
        DockNode::Tabs { tabs, .. } => tabs
            .iter()
            .map(|t| min_extent_along(reg, t, along_width, settings))
            .fold(0.0, f32::max),
        DockNode::Split { orientation, first, second, .. } => {
            let a = min_extent_along(reg, first, along_width, settings);
            let b = min_extent_along(reg, second, along_width, settings);
            let same_axis = matches!(orientation, SplitOrientation::Horizontal) == along_width;
            if same_axis {
                a + b
            } else {
                a.max(b)
            }
        }
    }
}

/// `path` 所指分割节点两侧的钳制比例（对齐 KT `clamp_proportion`）。
///
/// 返回 `(lo, hi)`：`first` 侧占比的合法区间；空间不足以容纳两侧最小尺寸时
/// 退化为中点，保证区间始终合法且非空。
pub fn ratio_bounds(
    reg: &DockRegistry,
    root: Option<&DockNode>,
    path: &[u8],
    along_width: bool,
    total: f32,
    settings: DockingSettings,
) -> (f32, f32) {
    let Some(node) = root.and_then(|r| split_at_path(r, path)) else {
        return (DOCK_RATIO_MIN, 1.0 - DOCK_RATIO_MIN);
    };
    let DockNode::Split { first, second, .. } = node else {
        return (DOCK_RATIO_MIN, 1.0 - DOCK_RATIO_MIN);
    };
    if total <= 0.0 {
        return (DOCK_RATIO_MIN, 1.0 - DOCK_RATIO_MIN);
    }
    let min_a = min_extent_along(reg, first, along_width, settings);
    let min_b = min_extent_along(reg, second, along_width, settings);
    let lo = (min_a / total).max(DOCK_RATIO_MIN);
    let hi = (1.0 - min_b / total).min(1.0 - DOCK_RATIO_MIN);
    if lo >= hi {
        // 两侧最小尺寸之和已超过可用空间：锁定在中点。
        (0.5, 0.5)
    } else {
        (lo, hi)
    }
}

/// 沿 `path` 定位分割节点（`path` 为该节点自身路径，根为 `[]`）。
pub fn split_at_path<'a>(root: &'a DockNode, path: &[u8]) -> Option<&'a DockNode> {
    let mut cur = root;
    for &step in path {
        let DockNode::Split { first, second, .. } = cur else {
            return None;
        };
        cur = if step == 0 { first } else { second };
    }
    Some(cur)
}

// ══════════════════════════════ 序列化 ══════════════════════════════

/// 树 → 文本（节点带稳定 id）：
///
/// * `L(<node_id>,<dockable_id>)` 单面板叶子；
/// * `S(<node_id>,<H|V>,<proportion>,<child1>,<child2>)` 二分节点；
/// * `T(<node_id>,<selected_index>,<leaf1>,<leaf2>,…)` 标签组；
/// * `A(<node_id>,<anchor_id>)` 命名锚点占位。
///
/// 解析端仍兼容旧格式 `T(id1,id2|active)` / `S(H,ratio,c1,c2)`（无节点 id）。
pub fn serialize_dock_node(node: &DockNode) -> String {
    match node {
        DockNode::Leaf { id, dockable_id } => format!("L({id},{dockable_id})"),
        DockNode::Split { id, orientation, proportion, first, second } => format!(
            "S({id},{},{:.4},{},{})",
            orientation.tag(),
            proportion,
            serialize_dock_node(first),
            serialize_dock_node(second)
        ),
        DockNode::Tabs { id, tabs, selected_index } => {
            let inner = tabs
                .iter()
                .map(serialize_dock_node)
                .collect::<Vec<_>>()
                .join(",");
            format!("T({id},{selected_index},{inner})")
        }
        DockNode::Anchor { id, anchor_id } => format!("A({id},{anchor_id})"),
    }
}

/// 找到从 `open` 起第一个匹配的闭括号位置。
fn find_close_paren(s: &str, open: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (i, c) in s.char_indices() {
        if i < open {
            continue;
        }
        if c == '(' {
            depth += 1;
        } else if c == ')' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

/// 按顶层逗号切分（括号内的逗号不计）。
fn split_top_level(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0usize;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

/// 解析一个节点，返回（节点, 消耗长度）。旧格式（无节点 id）的分支经
/// `ids` 分配新节点 id；新格式节点沿用存档 id。
fn parse_node(s: &str, ids: &NodeIdGenerator) -> Option<(DockNode, usize)> {
    // 单面板叶子：L(<node_id>,<dockable_id>)。
    if s.starts_with("L(") {
        let close = find_close_paren(s, 1)?;
        let parts = split_top_level(&s[2..close]);
        if parts.len() != 2 {
            return None;
        }
        let id: DockNodeId = parts[0].parse().ok()?;
        let dockable_id: PanelId = parts[1].parse().ok()?;
        return Some((DockNode::Leaf { id, dockable_id }, close + 1));
    }
    // 命名锚点：A(<node_id>,<anchor_id>)。
    if s.starts_with("A(") {
        let close = find_close_paren(s, 1)?;
        let parts = split_top_level(&s[2..close]);
        if parts.len() != 2 {
            return None;
        }
        let id: DockNodeId = parts[0].parse().ok()?;
        let anchor_id: AnchorId = parts[1].parse().ok()?;
        return Some((DockNode::Anchor { id, anchor_id }, close + 1));
    }
    // 标签组：T(<node_id>,<selected_index>,<leaf…>)；旧格式 T(id1,…|active) 亦兼容。
    if s.starts_with("T(") {
        let close = find_close_paren(s, 1)?;
        let inner = &s[2..close];
        if let Some((ids_s, active_s)) = inner.split_once('|') {
            // 旧格式：无节点 id 的面板列表 + 激活面板。
            let items: Vec<PanelId> = ids_s.split(',').filter_map(|v| v.parse().ok()).collect();
            if items.is_empty() {
                return None;
            }
            let active: PanelId = active_s.parse().ok()?;
            let tabs: Vec<DockNode> = items.iter().map(|&p| DockNode::leaf(ids, p)).collect();
            let selected_index = items.iter().position(|&p| p == active).unwrap_or(0);
            return Some((DockNode::Tabs { id: ids.next(), tabs, selected_index }, close + 1));
        }
        let parts = split_top_level(inner);
        if parts.len() < 2 {
            return None;
        }
        let id: DockNodeId = parts[0].parse().ok()?;
        let selected_index: usize = parts[1].parse().ok()?;
        let mut tabs = Vec::new();
        for p in &parts[2..] {
            let (child, _) = parse_node(p, ids)?;
            tabs.push(child);
        }
        if tabs.is_empty() {
            return None;
        }
        let selected_index = selected_index.min(tabs.len() - 1);
        return Some((DockNode::Tabs { id, tabs, selected_index }, close + 1));
    }
    // 二分节点：S(<node_id>,<H|V>,<proportion>,<c1>,<c2>)；旧格式 S(H,ratio,c1,c2) 兼容。
    if s.starts_with("S(") {
        let close = find_close_paren(s, 1)?;
        let parts = split_top_level(&s[2..close]);
        let (id, orientation, proportion, first, second) = match parts.len() {
            5 => {
                let id: DockNodeId = parts[0].parse().ok()?;
                let orientation = SplitOrientation::from_tag(parts[1])?;
                let proportion: f32 = parts[2].parse().ok()?;
                let (first, _) = parse_node(parts[3], ids)?;
                let (second, _) = parse_node(parts[4], ids)?;
                (id, orientation, proportion, first, second)
            }
            4 => {
                // 旧格式：无节点 id。
                let orientation = SplitOrientation::from_tag(parts[0])?;
                let proportion: f32 = parts[1].parse().ok()?;
                let (first, _) = parse_node(parts[2], ids)?;
                let (second, _) = parse_node(parts[3], ids)?;
                (ids.next(), orientation, proportion, first, second)
            }
            _ => return None,
        };
        return Some((
            DockNode::Split {
                id,
                orientation,
                proportion: proportion.clamp(DOCK_RATIO_MIN, DOCK_RATIO_MAX),
                first: Box::new(first),
                second: Box::new(second),
            },
            close + 1,
        ));
    }
    None
}

/// 文本 → 树；格式错误返回 `None`。
///
/// 注意：本函数解析的是**单棵布局树**，不是「布局」——布局（窗口列表）的解析见
/// `dock_layout.rs` 的 `parse_dock_layout_text`。
pub fn parse_dock_layout(s: &str, ids: &NodeIdGenerator) -> Option<DockNode> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let (node, used) = parse_node(s, ids)?;
    if used == s.len() {
        Some(node)
    } else {
        None
    }
}

/// [`parse_dock_layout`] 的语义别名：解析**单棵布局树**（不是窗口列表）。
pub fn parse_dock_node(s: &str, ids: &NodeIdGenerator) -> Option<DockNode> {
    parse_dock_layout(s, ids)
}

/// 只保留仍注册的面板，空标签组删除、空分割提升兄弟；锚点占位恒保留。
pub fn prune_node(node: DockNode, valid: &dyn Fn(PanelId) -> bool) -> Option<DockNode> {
    match node {
        DockNode::Leaf { id, dockable_id } => {
            if valid(dockable_id) {
                Some(DockNode::Leaf { id, dockable_id })
            } else {
                None
            }
        }
        DockNode::Tabs { id, mut tabs, mut selected_index } => {
            let before = tabs.len();
            tabs.retain(|t| t.collect_ids().iter().all(|&i| valid(i)));
            if tabs.is_empty() {
                return None;
            }
            if tabs.len() != before && selected_index >= tabs.len() {
                selected_index = 0;
            }
            Some(DockNode::Tabs { id, tabs, selected_index })
        }
        anchor @ DockNode::Anchor { .. } => Some(anchor),
        DockNode::Split { id, orientation, proportion, first, second } => {
            let a = prune_node(*first, valid);
            let b = prune_node(*second, valid);
            match (a, b) {
                (Some(a), Some(b)) => Some(DockNode::Split {
                    id,
                    orientation,
                    proportion,
                    first: Box::new(a),
                    second: Box::new(b),
                }),
                (Some(a), None) | (None, Some(a)) => Some(a),
                (None, None) => None,
            }
        }
    }
}

// ══════════════════════════════ 反序列化解析器 ══════════════════════════════

/// 旧面板 id → 新面板 id 的映射（对齐 KT `DockableResolver`）。
///
/// 返回 `None` 表示该叶子无法解析，随之从树中丢弃；空掉的容器逐层收敛
/// （与 [`prune_node`] 对未注册面板的处理同构）。
pub type DockableResolver<'a> = dyn FnMut(PanelId) -> Option<PanelId> + 'a;

/// 按解析器重写树内所有叶子 id。
pub fn remap_ids(node: DockNode, resolve: &mut DockableResolver) -> Option<DockNode> {
    match node {
        DockNode::Leaf { id, dockable_id } => {
            resolve(dockable_id).map(|new_id| DockNode::Leaf { id, dockable_id: new_id })
        }
        DockNode::Tabs { id, tabs, selected_index } => {
            let before = tabs.len();
            let tabs: Vec<DockNode> = tabs.into_iter().filter_map(|t| remap_ids(t, resolve)).collect();
            if tabs.is_empty() {
                return None;
            }
            let selected_index = if tabs.len() != before && selected_index >= tabs.len() {
                0
            } else {
                selected_index
            };
            Some(DockNode::Tabs { id, tabs, selected_index })
        }
        anchor @ DockNode::Anchor { .. } => Some(anchor),
        DockNode::Split { id, orientation, proportion, first, second } => {
            match (remap_ids(*first, resolve), remap_ids(*second, resolve)) {
                (Some(a), Some(b)) => Some(DockNode::Split {
                    id,
                    orientation,
                    proportion,
                    first: Box::new(a),
                    second: Box::new(b),
                }),
                (Some(a), None) | (None, Some(a)) => Some(a),
                (None, None) => None,
            }
        }
    }
}

/// 重映射**单个容器**内的面板 id：去重只在本容器内进行。
///
/// 同一面板会合法地同时出现在 `root` 与 `saved_before_maximize`（最大化快照），
/// 也会出现在 hidden / floating 的恢复信息里。若跨容器共享 `seen`，往返后
/// 最大化快照中会丢掉仍停靠在主窗口里的面板。
pub fn remap_container(
    node: DockNode,
    resolve: &mut DockableResolver,
    valid: &dyn Fn(PanelId) -> bool,
) -> Option<DockNode> {
    let mut seen = std::collections::HashSet::new();
    let mut map =
        |id: PanelId| resolve(id).filter(|n| seen.insert(*n) && valid(*n));
    remap_ids(node, &mut map)
}
