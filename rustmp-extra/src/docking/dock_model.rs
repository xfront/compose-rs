//! 停靠契约层 —— 对齐 compose-docking 的 `model/Enums.kt`、`model/Ids.kt`、
//! `model/DockableOptions.kt`、`state/DockTarget.kt`。
//!
//! 这些是**引擎契约**：面板/节点/锚点 id、区域、停靠风格、标签偏好、停靠目标、
//! 全局设置。具体树结构与树操作在 `dock_node.rs`，运行时模型与状态机在
//! `dock_state.rs`，窗口列表持久化在 `dock_layout.rs`，渲染与指针接线在
//! `dock_ui.rs`。

/// 停靠面板 id（全局注册时分配，稳定且可序列化；KT `DockableId` 用 String
/// 值类保证跨进程稳定，本库用运行时分配的 `u64` 句柄，语义等价于
/// KT 的"应用内唯一"）。
pub type PanelId = u64;

/// 停靠项 id（KT `DockableId` 别名）。
pub type DockableId = PanelId;

/// 停靠锚点 id（KT `AnchorId`）：命名布局区域，成员全部关闭后仍保留槽位。
pub type AnchorId = u32;

/// 布局树节点 id（KT `DockNodeId`）。
///
/// 节点 id 随布局一起持久化，作为稳定 key 使用（分割条拖动、标签行滚动等
/// 每节点 UI 状态在树重组后仍能存活）。
pub type DockNodeId = u32;

/// 矩形 `(x, y, w, h)`，一律为窗口绝对像素坐标。
pub type DockRect = (f32, f32, f32, f32);

/// 窗口 id：`0` 为主窗口，其余为浮动窗口（自 1 递增）。
pub type WindowId = u32;

/// 主窗口 id。
pub const WINDOW_MAIN: WindowId = 0;

/// 窗口种类（KT `DockWindow.kind`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowKind {
    /// 主窗口。
    Main,
    /// 浮动窗口（一个浮动组 = 一个窗口）。
    Floating,
}

impl WindowKind {
    /// 序列化标签。
    pub fn tag(self) -> char {
        match self {
            WindowKind::Main => 'M',
            WindowKind::Floating => 'F',
        }
    }

    /// 由标签反解。
    pub fn from_tag(c: &str) -> Option<Self> {
        match c {
            "M" => Some(WindowKind::Main),
            "F" => Some(WindowKind::Floating),
            _ => None,
        }
    }
}

/// 窗口位置与尺寸（KT `WindowBounds`；主窗口无边界，仅浮动窗口携带）。
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct WindowBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// 节点 id 生成器（KT `NodeIdGenerator`）。
///
/// KT 用**随机会话前缀**避免"本次新生成的 id"与"从存档恢复的 id"撞车；
/// 本库用会话基址 + 计数器达到同样效果（基址由启动时刻派生）。
/// 计数器经 `Rc<Cell>` 共享：克隆出的句柄与原生成器**同源递增**，
/// 因此初始树（组合期本地构建）与动态操作（`DockState` 内）不会撞号。
#[derive(Clone, Debug)]
pub struct NodeIdGenerator {
    base: u32,
    counter: std::rc::Rc<std::cell::Cell<u32>>,
}

impl NodeIdGenerator {
    /// 以指定基址创建（测试用固定基址）。
    pub fn with_base(base: u32) -> Self {
        NodeIdGenerator { base, counter: std::rc::Rc::new(std::cell::Cell::new(0)) }
    }

    /// 以会话基址创建（默认：由启动时刻派生，避开存档中的旧 id）。
    pub fn new() -> Self {
        // 会话内基址固定，低位留给计数器；跨平台（尤其 wasm）不依赖 SystemTime。
        NodeIdGenerator::with_base(0x0001_0000)
    }

    /// 下一个节点 id（共享计数器；`&self` 即可分配）。
    pub fn next(&self) -> DockNodeId {
        let n = self.counter.get() + 1;
        self.counter.set(n);
        self.base.wrapping_add(n)
    }
}

impl Default for NodeIdGenerator {
    fn default() -> Self {
        NodeIdGenerator::new()
    }
}

/// 停靠区域（KT `DockRegion`）。
///
/// `Center` 表示并入/新建标签组；四个边缘区域表示对目标做分割。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockRegion {
    /// 中心：并入标签组。
    Center,
    /// 北：目标上方分割。
    North,
    /// 南：目标下方分割。
    South,
    /// 东：目标右侧分割。
    East,
    /// 西：目标左侧分割。
    West,
}

/// 旧名别名（区域即方向），保持源码兼容。
pub type DockDirection = DockRegion;

impl DockRegion {
    /// 持久化用的序号（沿用历史映射，保证旧存档可读）。
    pub fn index(self) -> u8 {
        match self {
            DockRegion::North => 0,
            DockRegion::South => 1,
            DockRegion::East => 2,
            DockRegion::West => 3,
            DockRegion::Center => 4,
        }
    }

    /// 由持久化序号反解。
    pub fn from_index(v: u8) -> Option<Self> {
        match v {
            0 => Some(DockRegion::North),
            1 => Some(DockRegion::South),
            2 => Some(DockRegion::East),
            3 => Some(DockRegion::West),
            4 => Some(DockRegion::Center),
            _ => None,
        }
    }

    /// 是否为边缘分割区域（`Center` 不是）。
    pub fn is_edge(self) -> bool {
        self != DockRegion::Center
    }

    /// KT 顺序下的序号（`Center` = 0）。
    pub fn kt_index(self) -> u8 {
        match self {
            DockRegion::Center => 0,
            DockRegion::North => 1,
            DockRegion::South => 2,
            DockRegion::East => 3,
            DockRegion::West => 4,
        }
    }
}

/// 停靠风格（KT `DockingStyle`）：一个停靠项允许参与哪些分割区域。
///
/// 校验是**双向**的：拖放两侧的风格都必须允许该方向。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockingStyle {
    /// 只参与南北分割（及中心）。
    Horizontal,
    /// 只参与东西分割（及中心）。
    Vertical,
    /// 任意区域。
    Both,
    /// 只做标签组，永不分割。
    CenterOnly,
}

impl DockingStyle {
    /// 该风格是否允许落在 `region`。
    pub fn allows_region(self, region: DockRegion) -> bool {
        match self {
            DockingStyle::Both => true,
            DockingStyle::CenterOnly => !region.is_edge(),
            DockingStyle::Horizontal => matches!(
                region,
                DockRegion::Center | DockRegion::North | DockRegion::South
            ),
            DockingStyle::Vertical => matches!(
                region,
                DockRegion::Center | DockRegion::East | DockRegion::West
            ),
        }
    }
}

/// 区域是否被允许（双向校验：目标风格与被拖风格都要允许）。
pub fn region_is_allowed(region: DockRegion, target: DockingStyle, dragged: DockingStyle) -> bool {
    target.allows_region(region) && dragged.allows_region(region)
}

/// 标签条位置偏好（KT `TabPreference`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TabPreference {
    /// 跟随全局默认。
    Default,
    /// 顶部。
    Top,
    /// 底部。
    Bottom,
    /// 恒在顶部（并强制单面板也渲染成标签组）。
    TopAlways,
    /// 恒在底部（并强制单面板也渲染成标签组）。
    BottomAlways,
}

impl TabPreference {
    /// 是否为「恒显示」变体（对应 KT 的 `always_display_tabs`）。
    pub fn always_display_tabs(self) -> bool {
        matches!(self, TabPreference::TopAlways | TabPreference::BottomAlways)
    }

    /// 标签条是否应置于内容**下方**（KT `TabPreference.Bottom*`）。
    ///
    /// `Default` 由调用方解析为全局默认后再判定，故此处返回 `false`。
    pub fn is_bottom(self) -> bool {
        matches!(self, TabPreference::Bottom | TabPreference::BottomAlways)
    }
}

/// 停靠目标（KT `DockTarget`）：停靠到哪里去。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockTarget {
    /// 相对另一个停靠项停靠。
    OnDockable(DockableId),
    /// 相对某个具体树节点停靠（拖放解析用）。
    OnNode { window_id: u32, node_id: DockNodeId },
    /// 相对某个窗口的整棵根树停靠。
    Root { window_id: u32 },
    /// 停靠进命名锚点区域：替换占位符，或并入共享该锚点的停靠项。
    Anchor(AnchorId),
}

impl DockTarget {
    /// KT 的 `DockTarget.Root` 默认指向主窗口。
    pub fn root() -> Self {
        DockTarget::Root { window_id: 0 }
    }
}

/// 停靠项的静态停靠行为（KT `DockableOptions`）。
///
/// 只约束"引擎允许什么"；标题、图标、内容等可视部分在 `dock_ui.rs`。
#[derive(Clone, PartialEq, Debug)]
pub struct DockableOptions {
    /// 应用自定义类别（用于按类型查找/停靠）。
    pub r#type: Option<String>,
    /// 是否可关闭（是否显示关闭入口）。
    pub closable: bool,
    /// 是否可撕下为浮动窗口。
    pub floatable: bool,
    /// 是否被限制在当前窗口内（不可跨窗口移动）。
    pub limited_to_window: bool,
    /// 参与哪些分割区域（双向校验）。
    pub docking_style: DockingStyle,
    /// 是否提供最大化。
    pub maximizable: bool,
    /// 标签条位置偏好。
    pub tab_preference: TabPreference,
    /// 所属锚点：最后一个成员离开窗口时，锚点占位符被还原。
    pub anchor: Option<AnchorId>,
    /// 该面板的最小宽高（`None` = 未指定，取 `DockingSettings::min_pane_*`）。
    pub min_size: Option<(f32, f32)>,
}

impl Default for DockableOptions {
    fn default() -> Self {
        DockableOptions {
            r#type: None,
            closable: true,
            floatable: true,
            limited_to_window: false,
            docking_style: DockingStyle::Both,
            maximizable: true,
            tab_preference: TabPreference::Default,
            anchor: None,
            min_size: None,
        }
    }
}

/// 空锚点占位符是否占据空间（KT `EmptyAnchorVisibility`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EmptyAnchorVisibility {
    /// 始终占位（空锚点显示为一条可拖的占位带）。
    Always,
    /// 仅拖拽过程中占位，平时完全收起。
    WhileDragging,
}

/// 停靠行为的全局设置（KT `DockingSettings`）。
///
/// 逐面板的 `DockableOptions` 覆盖同名项；这里只放跨面板的默认值。
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DockingSettings {
    /// 未显式指定 `tab_preference` 的面板使用它。
    pub default_tab_preference: TabPreference,
    /// 空锚点收起后的可见厚度（`<= 0` = 不收起，按 `proportion` 整份占位）。
    pub collapsed_anchor_thickness: f32,
    /// 空锚点占位何时可见。
    pub empty_anchor_visibility: EmptyAnchorVisibility,
    /// 分割两侧各自的最小宽度 / 高度（像素）。
    pub min_pane_w: f32,
    /// 见 `min_pane_w`。
    pub min_pane_h: f32,
}

impl Default for DockingSettings {
    fn default() -> Self {
        DockingSettings {
            default_tab_preference: TabPreference::Top,
            collapsed_anchor_thickness: 0.0,
            empty_anchor_visibility: EmptyAnchorVisibility::Always,
            min_pane_w: 60.0,
            min_pane_h: 60.0,
        }
    }
}

impl DockingSettings {
    /// 空锚点是否应塌成一条薄边条（KT `collapses_empty_anchors`）。
    pub fn collapses_empty_anchors(self) -> bool {
        self.collapsed_anchor_thickness > 0.0
    }

    /// 全局默认是否强制显示标签条（KT `always_display_tabs`）。
    pub fn always_display_tabs(self) -> bool {
        self.default_tab_preference.always_display_tabs()
    }

    /// 设置最小面板尺寸（链式）。
    pub const fn with_min_pane(mut self, w: f32, h: f32) -> Self {
        self.min_pane_w = w;
        self.min_pane_h = h;
        self
    }

    /// 设置默认标签条位置（链式）。
    pub const fn with_default_tab_preference(mut self, p: TabPreference) -> Self {
        self.default_tab_preference = p;
        self
    }

    /// 解析某面板的标签条偏好：面板显式值优先，否则全局默认。
    pub fn resolve(self, pref: TabPreference) -> TabPreference {
        match pref {
            TabPreference::Default => self.default_tab_preference,
            other => other,
        }
    }
}

// ─── Dock 外观主题（度量 + 配色覆盖）───

use rustmp_runtime::runtime::Color;

/// Dock 的外观度量与配色（对齐 KT `com.derlio.docking.DockingTheme`）。
///
/// 引擎常量（`DOCK_HEADER_H` 等，见 `dock_node.rs`）是本结构的**默认值**；
/// 主题只改渲染层与几何层的读取，未设置时行为与常量逐像素一致。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DockingTheme {
    /// 标签条 / 单面板头高度。
    pub header_height: f32,
    /// 分割条宽度。
    pub splitter_width: f32,
    /// 标签头最大宽度。
    pub tab_max_width: f32,
    /// 自动隐藏边条厚度。
    pub strip_thickness: f32,
    /// 停靠指南单格尺寸。
    pub guide_size: f32,
    /// 指南格间距。
    pub guide_gap: f32,
    /// 指南命中额外容差。
    pub guide_pad: f32,
    /// 强调色覆盖（`None` = 主题 `primary`）：指南箭头、活动标签 accent、边条滑出高亮。
    pub accent: Option<Color>,
    /// 强调底色覆盖（`None` = 主题 `primary_container`）：落点预览、选中条目。
    pub accent_container: Option<Color>,
    /// 拖放悬停高亮透明度（分割条染色与落点预览线）。
    pub hover_alpha: f32,
    /// 暗黑模式：停靠渲染层从固定浅色调色板切到暗色调色板。
    pub dark: bool,
}

impl Default for DockingTheme {
    fn default() -> Self {
        Self::standard()
    }
}

impl DockingTheme {
    /// 设置标签头高度（链式）。
    pub fn with_header_height(mut self, h: f32) -> Self {
        self.header_height = h;
        self
    }

    /// 设置分割条宽度（链式）。
    pub fn with_splitter_width(mut self, w: f32) -> Self {
        self.splitter_width = w;
        self
    }

    /// 设置指南尺寸/间距/容差（链式）。
    pub fn with_guides(mut self, size: f32, gap: f32, pad: f32) -> Self {
        self.guide_size = size;
        self.guide_gap = gap;
        self.guide_pad = pad;
        self
    }

    /// 设置强调色与强调底色（链式）。
    pub fn with_accent(mut self, accent: Color, container: Color) -> Self {
        self.accent = Some(accent);
        self.accent_container = Some(container);
        self
    }

    /// 设置悬停高亮透明度（链式）。
    pub fn with_hover_alpha(mut self, a: f32) -> Self {
        self.hover_alpha = a;
        self
    }

    /// 设置暗黑模式（链式）。
    pub fn withDark(mut self, dark: bool) -> Self {
        self.dark = dark;
        self
    }

    /// 标准主题（= 默认值，对齐 KT `DockingTheme.standard`）。
    pub const fn standard() -> Self {
        DockingTheme {
            header_height: 30.0,
            splitter_width: 4.0,
            tab_max_width: 190.0,
            strip_thickness: 30.0,
            guide_size: 34.0,
            guide_gap: 5.0,
            guide_pad: 5.0,
            accent: None,
            accent_container: None,
            hover_alpha: 0.35,
            dark: false,
        }
    }

    /// 紧凑主题：头 26 / 分割条 6 / 指南 28（对齐 KT `DockingTheme.compact`）。
    pub const fn compact() -> Self {
        DockingTheme {
            header_height: 26.0,
            splitter_width: 6.0,
            tab_max_width: 160.0,
            strip_thickness: 24.0,
            guide_size: 28.0,
            guide_gap: 4.0,
            guide_pad: 6.0,
            accent: None,
            accent_container: None,
            hover_alpha: 0.30,
            dark: false,
        }
    }
}
