//! Compose runtime — 状态、组合器、重组作用域、槽位、CompositionLocal、重组调度。
//!
//! 严格对齐 `androidx.compose.runtime` 的核心模型，同时遵守工程约束：
//! - **无 `Arc` / `unsafe`**：视觉节点为 `Rc<NodeCell>` 对象图（`NodeRef` 即身份），
//!   状态 / 作用域 / 任务仍用中央 `u32` 句柄；回调 `Box<dyn FnMut>` 以 take-put 模式防重入借用
//! - `MutableState` — 可观察状态：读取注册读者，写入失效读者
//! - `RecomposeScope` — 状态变更只重跑**读到该状态**的作用域（定向重组）
//! - 子作用域按「父作用域内位置」复用（对齐 SlotTable 组身份语义），
//!   `remember` 槽位跨重组存活；每个作用域的槽存储为 [`crate::slot_table::SlotTable`]
//!   gap-buffer（线性数组 + 可搬移空隙 + group 标记 + Anchor），插入/删除走 gap 复用
//! - `CompositionLocal` — 沿作用域祖先链查找的隐式环境
//! - `Recomposer` / `advance_frame` — 重组与帧调度
//! - 节点树变更（插入/删除/移动/清空）统一经 [`crate::applier::NodeApplier`]，
//!   对齐 Compose `Applier`；宿主可注入自定义实现
//! - [`crate::snapshot`] 对齐 Compose `Snapshot`：隔离读 + 批量写 + apply 提交 +
//!   read/write observer；默认无快照时状态读写行为不变

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use crate::foundation::Constraints;
use crate::layout::{Node, NodeRef};
use crate::slot_table::{GroupKey, SlotTable};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum ComposerPathPart {
    Group(GroupKey),
    Data(u64),
}

struct ComposerGroup {
    key: GroupKey,
    next_data: usize,
    next_group: usize,
}

#[derive(Default)]
pub(crate) struct ComposerState {
    groups: Vec<ComposerGroup>,
    next_data: usize,
    next_group: usize,
    pub(crate) next_node: usize,
    slot_paths: HashMap<Vec<ComposerPathPart>, usize>,
    touched_groups: HashSet<Vec<GroupKey>>,
    touched_slots: HashSet<usize>,
    touched_children: HashSet<ScopeId>,
}

// ══════════════════════════════ 句柄 ══════════════════════════════

/// 重组作用域句柄。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ScopeId(pub u32);

/// 可观察状态句柄（arena 索引）。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct StateId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum ReaderKey {
    Scope(ScopeId),
    Observer(u64),
    /// restart group 级读者：状态变化时标记该组，下次重组即使 changed==0 也重跑。
    Group(RestartGroupId),
}

#[derive(Clone, Copy)]
enum ReadCtx {
    Scope(ScopeId),
    Observer(u64),
}

/// 组合期的调用帧。把原来的 `scope_stack` / `parent_stack` 合并成带标签栈：
/// - `Scope`：真实作用域 + 内容落点节点（node 可空）；
/// - `ScopeHint`：定向重组时从节点父链重建的祖先，只供 CompositionLocal 查找；
/// - `Node`：detached scope 建锚节点等只有落点、没有对应作用域的临时帧。
#[derive(Clone)]
enum CompositionFrame {
    Scope { sid: ScopeId, node: Option<NodeRef> },
    ScopeHint { sid: ScopeId },
    Node { node: NodeRef },
}

impl CompositionFrame {
    #[inline]
    fn scope_id(&self) -> Option<ScopeId> {
        match self {
            CompositionFrame::Scope { sid, .. } | CompositionFrame::ScopeHint { sid } => Some(*sid),
            CompositionFrame::Node { .. } => None,
        }
    }

    #[inline]
    fn node(&self) -> Option<NodeRef> {
        match self {
            CompositionFrame::Scope { node, .. } => node.clone(),
            CompositionFrame::Node { node } => Some(node.clone()),
            CompositionFrame::ScopeHint { .. } => None,
        }
    }
}

/// 协程任务句柄。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TaskId(pub u32);

/// 语义动作闭包句柄（Compose `SemanticsPropertyKey<() -> Boolean>` 的 arena 化表示）。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SemanticsActionHandle(pub(crate) u32);

pub(crate) enum SemanticActionEntry {
    Unit(Box<dyn FnMut() -> bool>),
    Text(Box<dyn FnMut(String) -> bool>),
    Scroll(Box<dyn FnMut(f32) -> bool>),
}

pub(crate) struct SemanticActionSlot {
    owner: Option<ScopeId>,
    entry: SemanticActionEntry,
}

pub(crate) enum SemanticActionArg {
    Unit,
    Text(String),
    Scroll(f32),
}

// ══════════════════════════════ Arena ══════════════════════════════

pub(crate) struct StateSlot {
    value: Box<dyn Any>,
    version: u64,
    /// 已提交的旧值及其版本；当前值始终保存在 `value`。
    history: Vec<StateRecord>,
    // 类型擦除的同值比较：`set`/`update` 在「值未变」时跳过失效，
    // 避免同值反复触发重组（对齐 Compose 快照系统的「结构相等才通知」策略）。
    eq: Box<dyn Fn(&dyn Any, &dyn Any) -> bool>,
}

struct StateRecord {
    version: u64,
    value: Box<dyn Any>,
}

impl StateSlot {
    fn value_at(&self, version: u64) -> &dyn Any {
        if version >= self.version {
            return self.value.as_ref();
        }
        self.history
            .iter()
            .rev()
            .find(|record| record.version <= version)
            .map_or(self.value.as_ref(), |record| record.value.as_ref())
    }
}

struct ObserverSlot {
    f: Box<dyn FnMut()>,
    owner: Option<ScopeId>,
}

/// 协程任务（取消 = 置空 future，下次 drain 移除）。
pub struct TaskSlot {
    fut: Option<std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>>,
    /// 归属作用域（Compose `LaunchedEffect` 随组合销毁取消；对齐 `remember_coroutine_scope`）。
    pub(crate) owner: Option<ScopeId>,
    /// `drain_tasks` 取出 Future 期间取消也会生效，防止挂起任务被重新放回。
    pub(crate) cancelled: bool,
}

pub(crate) struct ScopeData {
    /// 内容发射到的容器节点。
    pub(crate) node: Option<NodeRef>,
    /// remember 槽位（位置即身份，跨重组存活）—— SlotTable gap-buffer（对齐 Compose）。
    pub(crate) slots: SlotTable,
    /// 子作用域槽；重组时按 group 路径与显式 key 匹配，而非向量下标。
    pub(crate) child_scopes: Vec<ScopeId>,
    /// 本作用域在父 Composer group 中的路径；独立组合没有该路径。
    pub(crate) group_path: Option<Vec<GroupKey>>,
    /// Composer group 栈、路径到 data 槽的映射和本轮触达集合。
    pub(crate) composer: ComposerState,
    content: Option<Box<dyn Fn() + 'static>>,
    /// 组合父作用域；普通位置子作用域与独立子组合都沿该链继承 CompositionLocal。
    pub(crate) parent_scope: Option<ScopeId>,
    /// CompositionLocal 覆盖（provides 写入本层）。
    pub(crate) locals: HashMap<TypeId, Box<dyn Any>>,
    pub(crate) disposed: bool,
}

pub struct RuntimeData {
    /// 全部对象节点（仅用于 GC 枚举/诊断；节点身份由 `NodeRef` 自身决定）。
    pub(crate) node_objects: HashSet<NodeRef>,
    /// 组合根节点（GC 可达性扫描的起点；多个 Composition 各有一份）。
    pub(crate) root_nodes: Vec<NodeRef>,
    /// 有子树被摘除 / 作用域销毁 → 下次空闲时做一次节点 GC。
    pub(crate) node_gc_pending: bool,
    pub(crate) scopes: Vec<Option<ScopeData>>,
    pub(crate) states: Vec<StateSlot>,
    /// 每次全局状态提交递增；快照创建时固定此版本。
    state_version: u64,
    pub(crate) readers: HashMap<u32, HashSet<ReaderKey>>,
    pub(crate) scope_reads: HashMap<u32, HashSet<u32>>,
    pub(crate) observers: Vec<Option<ObserverSlot>>,
    pub(crate) observer_reads: HashMap<u64, HashSet<u32>>,
    pub(crate) tasks: Vec<Option<TaskSlot>>,
    pub(crate) frames: Vec<CompositionFrame>,
    pub(crate) read_stack: Vec<ReadCtx>,
    pub(crate) pending: Vec<ScopeId>,
    pub(crate) pending_set: HashSet<ScopeId>,
    /// 待处理的失效读者（借用外统一消费）。
    pub(crate) invalidations: Vec<ReaderKey>,
    /// 待执行的作用域清理器（借用外统一执行）。
    pub(crate) disposal_queue: Vec<Box<dyn FnMut()>>,
    /// 已取消的协程 Future；借用外析构，避免 Drop 回调重入 RuntimeData。
    pub(crate) cancelled_futures: Vec<std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>>,
    /// 帧驱动（动画每帧调度其作用域重组），归属组合作用域、随作用域销毁注销。
    pub(crate) frame_drivers: HashMap<u64, FrameDriver>,
    /// 帧驱动自增 id 序号（用于 remove_frame_driver）。
    frame_driver_seq: u64,
    /// 重组监听（状态变化 → 请求重绘），按 id 存放以便关窗时注销。
    pub(crate) recompose_listeners: HashMap<u64, Box<dyn FnMut()>>,
    /// 重组监听自增 id。
    listener_seq: u64,
    /// 每次成功重组后执行的副作用（Compose `SideEffect`），作用域销毁时丢弃。
    pub(crate) post_recompose: Vec<(ScopeId, Box<dyn FnOnce()>)>,
    pub(crate) frame_delta: f32,
    pub(crate) frame: u64,
    /// 单调帧时钟（纳秒）— 对齐 Compose `MonotonicFrameClock`：动画按墙钟计时，
    /// 与真实刷新率/掉帧无关（旧实现按「帧数 ÷ 假定 60fps」，120Hz 上动效快一倍）。
    pub(crate) frame_time_nanos: f64,
    /// 当前键盘焦点作用域（按 scope 身份持久化，跨重组不丢）。
    pub(crate) focused_scope: Option<ScopeId>,
    /// 当前悬停节点（最近一次 mouse move 命中的、带 hover_handler 的祖先）。
    pub(crate) hovered_node: Option<NodeRef>,
    /// 在飞的「按下」（抬起时结算点击用）。
    pub(crate) press: Option<crate::layout::Press>,
    /// 在飞的波纹（按下期间生长、抬手后淡出）。
    pub(crate) ripples: Vec<crate::layout::Ripple>,
    /// 上一帧 perform_layout 使用的约束（按根记录：多窗口各自尺寸独立，
    /// 用于检测单个窗口尺寸变化 → 该根整体失效重布局）。
    pub(crate) last_constraints: HashMap<ScopeId, Constraints>,

    // ── 交互会话：从 thread_local 收拢到运行时，随窗口/组合生命周期一起释放 ──
    /// 最近一次点击的节点内局部坐标（Slider / 富文本读取）。
    pub(crate) last_click: (f32, f32),
    /// 最近一次指针的窗口全局坐标（拖拽释放结算用）。
    pub(crate) last_pointer: (f32, f32),
    /// 一维比例拖拽会话（分隔条 / 滑杆）。
    pub(crate) drag_session: Option<crate::layout::DragSession>,
    /// 二维拖拽会话（取色器 / 停靠面板）。
    pub(crate) drag_2d: Option<crate::layout::Drag2D>,
    /// 下拉刷新目标：稳定 key → 目标节点 + 回调。
    pub(crate) pull_targets: HashMap<u64, crate::layout::PullTarget>,
    /// 活动下拉会话。
    pub(crate) pull_session: Option<crate::layout::PullSession>,
    /// 下拉目标 key 序号。
    pub(crate) pull_key_seq: u64,
    /// 活动滚动条拖拽会话。
    pub(crate) scrollbar_session: Option<crate::layout::ScrollbarSession>,
    /// 纯修饰符滚动容器的跨重组偏移暂存（按稳定 NodeKey）。
    pub(crate) scroll_carry: HashMap<crate::layout::NodeKey, f32>,
    /// pointer_input 处理器、捕获与按压起点（原来是四个 thread_local）。
    pub(crate) gesture: crate::gesture::GestureState,
    /// 当前组合根的语义树（随 runtime 生命周期释放，不再跨窗口共享）。
    pub semantics_tree: crate::semantics::SemanticsTree,
    /// lambda 语义动作闭包（对齐 Compose SemanticsActions 的函数值属性）。
    pub(crate) semantic_actions: Vec<Option<SemanticActionSlot>>,

    // ── 组合期 Composer 上下文（原 6 个 thread_local，收拢至 RUNTIME 单一容器）──
    /// 显式 Composer 栈（enter_composer 压栈 / Guard 析构弹栈）。
    pub(crate) composer_stack: Vec<Composer>,
    /// 调用点参数快照（changed 位掩码用）。
    pub(crate) compose_arg_snapshots: HashMap<(u64, usize), ArgSnapshot>,
    /// 可比较参数类型注册表（TypeId → clone/eq）。
    pub(crate) compose_arg_types: HashMap<TypeId, ArgTypeInfo>,
    /// restart group 状态表。
    pub(crate) restart_groups: HashMap<RestartGroupId, RestartGroupState>,
    /// restart group 嵌套栈。
    pub(crate) restart_group_stack: Vec<RestartGroupId>,
    /// 活跃 restart group 的节点/槽/读取捕获栈。
    pub(crate) group_captures: Vec<GroupCapture>,
    /// emit_scope 期间暂停捕获的嵌套深度。
    pub(crate) capture_pause_depth: usize,
}

thread_local! {
    static RUNTIME: RefCell<RuntimeData> = RefCell::new(RuntimeData::new());
    /// `rt_local!` 的唯一容器（Runtime 基础设施级，widget 文件里不再各自声明 thread_local）。
    /// key 是 `RtLocal` 静态地址，值为 `Rc<RefCell<T>>`，可在 runtime 借用内安全取出。
    static RT_LOCALS: RefCell<HashMap<usize, Box<dyn Any>>> = RefCell::new(HashMap::new());
    /// `run_frame_drivers` 的 (id, 归属作用域) 快照缓冲：逐帧复用，避免每帧一次 `Vec` 分配。
    /// 归属作用域在注册时确定、之后不变，故快照即权威 —— 省掉逐驱动一次哈希查找。
    static DRIVER_IDS: RefCell<Vec<(u64, Option<ScopeId>)>> = const { RefCell::new(Vec::new()) };
    /// `run_scope` 的祖先链缓冲（定向重组每帧都会用到，逐次分配浪费）。
    static SCOPE_CHAIN: RefCell<Vec<ScopeId>> = const { RefCell::new(Vec::new()) };
    /// 组合根 → 窗口 token（多窗口：定向重组按 root 恢复归属窗口）。
    /// token 是宿主窗口句柄的数值，runtime 不解释其类型。
    static ROOT_WINDOW: RefCell<HashMap<ScopeId, u64>> = RefCell::new(HashMap::new());
    /// 当前窗口 token：宿主在事件/绘制临界区设置；`run_scope` 定向重组时按 root 覆盖。
    static CURRENT_WINDOW_TOKEN: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// 注册组合根归属的窗口 token（开窗时调用，关窗时 [`unregister_root_window`]）。
pub fn register_root_window(root: NodeRef, token: u64) {
    let key = with_rt(|rt| crate::layout::root_scope(rt, root));
    ROOT_WINDOW.with(|m| {
        m.borrow_mut().insert(key, token);
    });
}

/// 注销组合根的窗口归属（关窗时调用）。
pub fn unregister_root_window(root: NodeRef) {
    let key = with_rt(|rt| crate::layout::root_scope(rt, root));
    ROOT_WINDOW.with(|m| {
        m.borrow_mut().remove(&key);
    });
}

/// 读取/设置当前窗口 token；返回设置前的值以便调用方恢复。
pub fn set_current_window_token(token: Option<u64>) -> Option<u64> {
    CURRENT_WINDOW_TOKEN.with(|c| c.replace(token))
}

/// 当前窗口 token（宿主 `current_window()` 在宿主自身上下文为空时回退读它）。
pub fn current_window_token() -> Option<u64> {
    CURRENT_WINDOW_TOKEN.with(|c| c.get())
}

impl RuntimeData {
    /// 节点读取统一入口；返回对象句柄，调用方用 `borrow()` 读字段。
    #[inline]
    pub fn node(&self, node: impl Into<NodeRef>) -> NodeRef {
        node.into()
    }

    /// 节点写入统一入口；返回对象句柄，调用方用 `borrow_mut()` 写字段。
    #[inline]
    pub fn node_mut(&self, node: impl Into<NodeRef>) -> NodeRef {
        node.into()
    }

    /// 对象节点总数（诊断/断言用）。
    #[inline]
    pub fn node_count(&self) -> usize {
        self.node_objects.len()
    }

    /// 所有已分配节点对象（仅遍历，不暴露下标语义）。
    #[inline]
    pub fn all_nodes(&self) -> impl Iterator<Item = &NodeRef> {
        self.node_objects.iter()
    }

    fn new() -> Self {
        Self {
            node_objects: HashSet::new(),
            root_nodes: Vec::new(),
            node_gc_pending: false,
            scopes: Vec::new(),
            states: Vec::new(),
            state_version: 0,
            readers: HashMap::new(),
            scope_reads: HashMap::new(),
            observers: Vec::new(),
            observer_reads: HashMap::new(),
            tasks: Vec::new(),
            frames: Vec::new(),
            read_stack: Vec::new(),
            pending: Vec::new(),
            pending_set: HashSet::new(),
            invalidations: Vec::new(),
            disposal_queue: Vec::new(),
            cancelled_futures: Vec::new(),
            frame_drivers: HashMap::new(),
            frame_driver_seq: 0,
            recompose_listeners: HashMap::new(),
            listener_seq: 0,
            post_recompose: Vec::new(),
            frame_delta: 0.0,
            frame: 0,
            frame_time_nanos: 0.0,
            focused_scope: None,
            hovered_node: None,
            press: None,
            ripples: Vec::new(),
            last_constraints: HashMap::new(),
            last_click: (0.0, 0.0),
            last_pointer: (0.0, 0.0),
            drag_session: None,
            drag_2d: None,
            pull_targets: HashMap::new(),
            pull_session: None,
            pull_key_seq: 0,
            scrollbar_session: None,
            scroll_carry: HashMap::new(),
            gesture: crate::gesture::GestureState::default(),
            semantics_tree: crate::semantics::SemanticsTree::new(),
            semantic_actions: Vec::new(),
            composer_stack: Vec::new(),
            compose_arg_snapshots: HashMap::new(),
            compose_arg_types: build_comparable_types(),
            restart_groups: HashMap::new(),
            restart_group_stack: Vec::new(),
            group_captures: Vec::new(),
            capture_pause_depth: 0,
        }
    }

    #[inline]
    pub(crate) fn current_scope_id(&self) -> Option<ScopeId> {
        self.frames.iter().rev().find_map(CompositionFrame::scope_id)
    }

    #[inline]
    pub(crate) fn current_node_ref(&self) -> Option<NodeRef> {
        self.frames.iter().rev().find_map(CompositionFrame::node)
    }

    #[inline]
    pub(crate) fn has_scope_frame(&self, sid: ScopeId) -> bool {
        self.frames
            .iter()
            .any(|f| f.scope_id() == Some(sid))
    }

    #[inline]
    pub(crate) fn scope_frames_rev(&self) -> impl Iterator<Item = ScopeId> + '_ {
        self.frames
            .iter()
            .rev()
            .filter_map(CompositionFrame::scope_id)
    }
}

impl Default for RuntimeData {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn with_rt<R>(f: impl FnOnce(&mut RuntimeData) -> R) -> R {
    RUNTIME.with(|rt| f(&mut rt.borrow_mut()))
}

fn alloc_semantic_action(entry: SemanticActionEntry) -> SemanticsActionHandle {
    with_rt(|rt| {
        let owner = rt.current_scope_id();
        let id = rt.semantic_actions.len() as u32;
        rt.semantic_actions
            .push(Some(SemanticActionSlot { owner, entry }));
        SemanticsActionHandle(id)
    })
}

/// 注册无参语义动作（对齐 `on_click { .. }` / `on_long_click { .. }`）。
pub fn register_semantic_action(f: impl FnMut() -> bool + 'static) -> SemanticsActionHandle {
    alloc_semantic_action(SemanticActionEntry::Unit(Box::new(f)))
}

/// 注册文本语义动作（对齐 `on_set_text { .. }`）。
pub fn register_text_semantic_action(
    f: impl FnMut(String) -> bool + 'static,
) -> SemanticsActionHandle {
    alloc_semantic_action(SemanticActionEntry::Text(Box::new(f)))
}

/// 注册滚动语义动作（对齐 `on_scroll_by { .. }`）。
pub fn register_scroll_semantic_action(
    f: impl FnMut(f32) -> bool + 'static,
) -> SemanticsActionHandle {
    alloc_semantic_action(SemanticActionEntry::Scroll(Box::new(f)))
}

/// 调用语义动作闭包：take-put 执行，回调可安全重入 runtime。
pub(crate) fn invoke_semantic_action(handle: SemanticsActionHandle, arg: SemanticActionArg) -> bool {
    let taken = with_rt(|rt| rt.semantic_actions.get_mut(handle.0 as usize)?.take());
    let Some(SemanticActionSlot { owner, mut entry }) = taken else {
        return false;
    };
    let result = match (&mut entry, arg) {
        (SemanticActionEntry::Unit(f), SemanticActionArg::Unit) => f(),
        (SemanticActionEntry::Text(f), SemanticActionArg::Text(text)) => f(text),
        (SemanticActionEntry::Scroll(f), SemanticActionArg::Scroll(delta)) => f(delta),
        _ => false,
    };
    with_rt(|rt| {
        if let Some(slot) = rt.semantic_actions.get_mut(handle.0 as usize) {
            *slot = Some(SemanticActionSlot { owner, entry });
        }
    });
    result
}

/// 将 RuntimeData 的所有权暂时移出 RefCell，供布局递归使用。
///
/// 自定义 measure policy 需要在此期间重新进入组合；调用方必须先取得所有权，不能在
/// `with_rt` 的活跃借用里调用本函数。嵌套布局按同样的方式逐层移交，无需裸指针。
pub(crate) fn with_rt_lease<R>(f: impl FnOnce(&mut RuntimeData) -> R) -> R {
    struct Restore(Option<RuntimeData>);

    impl Drop for Restore {
        fn drop(&mut self) {
            if let Some(rt) = self.0.take() {
                RUNTIME.with(|slot| *slot.borrow_mut() = rt);
            }
        }
    }

    let rt = RUNTIME.with(|slot| std::mem::take(&mut *slot.borrow_mut()));
    let mut restore = Restore(Some(rt));
    f(restore.0.as_mut().expect("runtime lease is active"))
}

/// 暂停外层布局对 RuntimeData 的所有权，把真实运行时放回 RefCell。
///
/// 用户 measure policy / 子组合在此期间可正常调用 `with_rt`；guard Drop 时无论正常
/// 返回还是 panic 都会把真实运行时交还给外层 `&mut RuntimeData`。
pub(crate) fn park_runtime(rt: &mut RuntimeData) -> ParkedRuntime<'_> {
    let mut parked = RuntimeData::default();
    std::mem::swap(rt, &mut parked);
    RUNTIME.with(|slot| *slot.borrow_mut() = parked);
    ParkedRuntime { rt, active: true }
}

pub(crate) struct ParkedRuntime<'a> {
    rt: &'a mut RuntimeData,
    active: bool,
}

impl Drop for ParkedRuntime<'_> {
    fn drop(&mut self) {
        if self.active {
            let mut parked = RUNTIME.with(|slot| std::mem::take(&mut *slot.borrow_mut()));
            std::mem::swap(self.rt, &mut parked);
            self.active = false;
        }
    }
}

/// 公开 runtime 访问（测试 / 平台后端事件注入用）。
pub fn with_runtime<R>(f: impl FnOnce(&mut RuntimeData) -> R) -> R {
    with_rt(f)
}

/// 当前组合函数所在的作用域挂载节点（Composition Context）。
/// 组合期读它即可拿到当前节点，再用 `NodeRef::put_data/data` 读写随节点生命周期释放的状态。
pub fn current_node() -> Option<NodeRef> {
    with_rt(|rt| rt.current_node_ref())
}

/// `thread_local!` 的集中替代：所有 `rt_local!` 状态统一放在 Runtime 基础设施的
/// `RT_LOCALS` 中，以 `Rc<RefCell<T>>` 取出后闭包在 runtime 借用之外执行。
///
/// widget 文件里不再各自声明 thread_local；真正节点归属的状态应优先用
/// [`crate::layout::NodeData`] + [`current_node`] 挂到当前组合节点上。
pub struct RtLocal<T> {
    init: fn() -> T,
    // 用 fn() -> T 而非 T：RtLocal 本身要能放进 static（Sync），
    // 但 T 多为 Cell/RefCell，不能是 Sync。
    _marker: std::marker::PhantomData<fn() -> T>,
}

impl<T: 'static> RtLocal<T> {
    pub const fn new(init: fn() -> T) -> Self {
        Self {
            init,
            _marker: std::marker::PhantomData,
        }
    }

    #[inline]
    fn cell(&'static self) -> Rc<RefCell<T>> {
        let key = self as *const Self as usize;
        // 唯一容器放在 Runtime 基础设施层：`rt_local!` 的读写可能发生在 runtime 借用内
        // （组合/布局回调），任何「先 runtime 再 fallback」的方案都会分裂成两份状态。
        // 这里始终按静态地址取同一个 Rc<RefCell<T>>，widget 文件里不再散落 thread_local。
        RT_LOCALS.with(|m| {
            m.borrow_mut()
                .entry(key)
                .or_insert_with(|| Box::new(Rc::new(RefCell::new((self.init)()))))
                .downcast_ref::<Rc<RefCell<T>>>()
                .expect("rt_local key 冲突")
                .clone()
        })
    }

    #[inline]
    pub fn with<R>(&'static self, f: impl FnOnce(&T) -> R) -> R {
        let cell = self.cell();
        f(&cell.borrow())
    }

    #[inline]
    pub fn with_mut<R>(&'static self, f: impl FnOnce(&mut T) -> R) -> R {
        let cell = self.cell();
        f(&mut cell.borrow_mut())
    }

    #[inline]
    pub fn try_with<R>(&'static self, f: impl FnOnce(&T) -> R) -> Result<R, ()> {
        Ok(self.with(f))
    }
}

/// 声明一个挂在 `RuntimeData` 上的类型化状态（替代 `thread_local!`）。
#[macro_export]
macro_rules! rt_local {
    ($(
        $(#[$meta:meta])*
        static $name:ident: $ty:ty = const { $init:expr };
    )*) => {
        $(
            $(#[$meta])*
            static $name: $crate::runtime::RtLocal<$ty> =
                $crate::runtime::RtLocal::new(|| $init);
        )*
    };
    ($(
        $(#[$meta:meta])*
        static $name:ident: $ty:ty = $init:expr;
    )*) => {
        $(
            $(#[$meta])*
            static $name: $crate::runtime::RtLocal<$ty> =
                $crate::runtime::RtLocal::new(|| $init);
        )*
    };
}

pub(crate) fn snapshot_version() -> u64 {
    with_rt(|rt| rt.state_version)
}

/// 主线程任务队列：后台线程（如文件对话框的阻塞 `rfd` 调用）把结果回调投递到这里，
/// 由 `Kernel::frame` 在「运行时 `RefCell` 借用尚未建立」时排空，从而安全调用
/// `MutableState::set` 等需 `with_rt` 的操作。等价于 rui `spawn_blocking` 后把结果
/// 送回 GUI 线程——因为 `MutableState` 写入只能在主线程运行时里进行。
static MAIN_TASKS: Mutex<Vec<Box<dyn FnOnce() + Send>>> = Mutex::new(Vec::new());

/// 跨线程唤醒钩子：宿主在启动事件循环后注入一个「唤醒 winit 事件循环」的闭包。
/// `post_to_main` 入队后调用它，保证后台线程投递的任务能及时被主线程排空
/// （否则事件循环 `ControlFlow::Wait` 休眠时，任务会一直等到下一次用户事件）。
static WAKE_HOOK: Mutex<Option<Box<dyn Fn() + Send + Sync>>> = Mutex::new(None);

/// 注入唤醒钩子（宿主入口调用一次）。
pub fn set_wake_hook(f: impl Fn() + Send + Sync + 'static) {
    *WAKE_HOOK.lock().unwrap() = Some(Box::new(f));
}

/// 把一个任务投递到主线程（GUI 运行时线程）执行。供后台线程回传结果。
/// 入队后立即经唤醒钩子泵一次事件循环，确保休眠期也能及时送达。
pub fn post_to_main(f: impl FnOnce() + Send + 'static) {
    MAIN_TASKS.lock().unwrap().push(Box::new(f));
    if let Some(h) = WAKE_HOOK.lock().unwrap().as_ref() {
        h();
    }
}

/// 排空主线程任务队列。`Kernel::frame` 在重组前调用——此时运行时 `RefCell` 借用尚未建立，
/// 任务内可安全再入 `with_rt`（如 `MutableState::set`）。
pub fn drain_main_tasks() {
    // 取出整个队列（留下空 Vec）并立即释放锁，避免持锁期间运行回调（回调内可能再次 post_to_main）。
    let mut tasks = std::mem::take(&mut *MAIN_TASKS.lock().unwrap());
    for t in tasks.drain(..) {
        t();
    }
}

/// 当前组合作用域（浮层注册 / 动画帧驱动注册用）。
pub fn current_scope_id() -> Option<ScopeId> {
    with_rt(|rt| rt.current_scope_id())
}

/// 键盘导航方向键（与 winit 解耦，核心库不依赖窗口后端）。
#[derive(Clone, Copy, Debug)]
pub enum NavKey {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Delete,
}

/// 设置键盘焦点作用域（按 scope 身份持久化，跨重组不丢）。
/// 焦点变化时失效新旧作用域（读取 `focused_scope()` 的 UI 如聚焦外框得以重组）。
pub fn set_focus(scope: ScopeId) {
    if !crate::ui::window::focus_allowed(scope) {
        return;
    }
    with_rt(|rt| {
        if rt.focused_scope == Some(scope) {
            return;
        }
        let old = rt.focused_scope.replace(scope);
        if let Some(o) = old {
            schedule_scope_rt(rt, o);
        }
        schedule_scope_rt(rt, scope);
    });
}

/// 读取当前键盘焦点作用域。
pub fn focused_scope() -> Option<ScopeId> {
    with_rt(|rt| rt.focused_scope)
}

/// 清除键盘焦点（同时失效原焦点作用域）。
pub fn clear_focus() {
    with_rt(|rt| {
        if let Some(o) = rt.focused_scope.take() {
            schedule_scope_rt(rt, o);
        }
    });
}

/// 只清除属于指定窗口的键盘焦点（多窗口失焦隔离）。
///
/// 窗口 A 失焦、窗口 B 获焦若在同一轮交叠，无差别 `clear_focus()` 会把 B 刚建立的
/// 焦点一起清掉。焦点按 scope 身份持久化，而 scope 归属哪个窗口由 `ROOT_WINDOW`
/// 记录，故此处先比对归属再决定是否清除。返回是否真的清了（供宿主决定是否连带
/// blur 文本输入焦点）。
pub fn clear_focus_in_window(token: u64) -> bool {
    let sid = with_rt(|rt| rt.focused_scope);
    let Some(sid) = sid else { return false };
    if scope_window_token(sid) != Some(token) {
        return false;
    }
    clear_focus();
    true
}

// ══════════════════════════════ State ══════════════════════════════

/// 可写可观察状态 — Compose `MutableState<T>`（句柄 Copy，克隆即复制索引）。
pub struct MutableState<T: 'static> {
    id: StateId,
    _marker: std::marker::PhantomData<fn() -> T>,
}

// 句柄无条件 Copy/Clone（不要求 T: Copy）——arena 索引即身份
impl<T: 'static> Clone for MutableState<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: 'static> Copy for MutableState<T> {}

// 句柄身份即相等性：让 compose_call! 的参数快照能识别“同一个状态句柄”。
impl<T: 'static> PartialEq for MutableState<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// 只读状态接口 — Compose `State<T>` 的 `value` getter。
///
/// `MutableState<T>` 实现它；业务函数接收 `impl StateRead<T>` 即可表达只读契约。
pub trait StateRead<T: 'static> {
    /// 读当前值并注册组合依赖（对齐 Compose `State.value`）。
    fn read_state(&self) -> T;
}

impl<T: Clone + 'static> StateRead<T> for MutableState<T> {
    fn read_state(&self) -> T {
        self.read_clone()
    }
}
impl<T: Clone + 'static> StateRead<T> for State<T> {
    fn read_state(&self) -> T {
        self.0.read_clone()
    }
}

/// 只读状态句柄 — Compose `State<T>`。
///
/// 由 `MutableState::as_state()` 转换而来，只暴露读取，无法写入。
#[derive(Clone, Copy, PartialEq)]
pub struct State<T: 'static>(MutableState<T>);

impl<T: 'static> State<T> {
    /// 从可变状态派生只读视图。
    pub fn from_mutable(mutable: MutableState<T>) -> Self {
        State(mutable)
    }
}

impl<T: Copy + 'static> State<T> {
    pub fn get(&self) -> T {
        self.0.get()
    }
}
impl<T: Clone + 'static> State<T> {
    pub fn read_clone(&self) -> T {
        self.0.read_clone()
    }
}

fn record_previous_state(rt: &mut RuntimeData, key: u32, value: Box<dyn Any>) {
    let version = rt.state_version;
    rt.state_version += 1;
    let slot = &mut rt.states[key as usize];
    if let Some(oldest) = crate::snapshot::oldest_active_version() {
        let keep_from = slot
            .history
            .iter()
            .rposition(|record| record.version <= oldest)
            .unwrap_or(0);
        slot.history.drain(..keep_from);
    } else {
        slot.history.clear();
    }
    slot.history.push(StateRecord { version, value });
    slot.version = rt.state_version;
}

fn commit_state_value(rt: &mut RuntimeData, key: u32, value: Box<dyn Any>) -> bool {
    let slot = &mut rt.states[key as usize];
    if (slot.eq)(slot.value.as_ref(), value.as_ref()) {
        return false;
    }
    let previous = std::mem::replace(&mut slot.value, value);
    record_previous_state(rt, key, previous);
    invalidate_state(rt, key);
    true
}

/// `mutable_state_list_of()` — Compose `SnapshotStateList`。
///
/// 底层为 `MutableState<Vec<T>>`：任何 `get/add/remove` 都经底层注册依赖，
/// 写操作触发一次失效（对齐 Compose 的批量通知语义）。
#[derive(Clone, Copy)]
pub struct SnapshotStateList<T: 'static> {
    inner: MutableState<Vec<T>>,
}

impl<T: PartialEq + Clone + 'static> SnapshotStateList<T> {
    pub fn new() -> Self {
        Self {
            inner: mutable_state_of(Vec::new()),
        }
    }
    pub fn from_vec(items: Vec<T>) -> Self {
        Self {
            inner: mutable_state_of(items),
        }
    }
    /// 读取元素（注册依赖）。
    pub fn get(&self, index: usize) -> T {
        self.inner.with_value(|v| v[index].clone())
    }
    pub fn len(&self) -> usize {
        self.inner.with_value(|v| v.len())
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn add(&self, item: T) {
        self.inner.update(|v| v.push(item));
    }
    pub fn remove_at(&self, index: usize) -> T {
        let mut removed = None;
        self.inner.update(|v| removed = Some(v.remove(index)));
        removed.expect("remove_at index out of bounds")
    }
    pub fn clear(&self) {
        self.inner.update(|v| v.clear());
    }
    /// 读取快照（注册依赖），供遍历使用。
    pub fn snapshot(&self) -> Vec<T> {
        self.inner.with_value(|v| v.clone())
    }
}

impl<T: PartialEq + Clone + 'static> Default for SnapshotStateList<T> {
    fn default() -> Self {
        Self::new()
    }
}

pub fn mutable_state_list_of<T: PartialEq + Clone + 'static>() -> SnapshotStateList<T> {
    SnapshotStateList::new()
}

/// `mutable_state_map_of()` — Compose `SnapshotStateMap`。
#[derive(Clone, Copy)]
pub struct SnapshotStateMap<K: 'static, V: 'static> {
    inner: MutableState<Vec<(K, V)>>,
}

impl<K: PartialEq + Clone + 'static, V: PartialEq + Clone + 'static> SnapshotStateMap<K, V> {
    pub fn new() -> Self {
        Self {
            inner: mutable_state_of(Vec::new()),
        }
    }
    pub fn get(&self, key: &K) -> Option<V> {
        self.inner.with_value(|v| {
            v.iter()
                .find(|(k, _)| k == key)
                .map(|(_, value)| value.clone())
        })
    }
    pub fn put(&self, key: K, value: V) {
        self.inner.update(|v| {
            if let Some(entry) = v.iter_mut().find(|(k, _)| *k == key) {
                entry.1 = value;
            } else {
                v.push((key, value));
            }
        });
    }
    pub fn remove(&self, key: &K) -> Option<V> {
        let mut removed = None;
        self.inner.update(|v| {
            if let Some(pos) = v.iter().position(|(k, _)| k == key) {
                removed = Some(v.remove(pos).1);
            }
        });
        removed
    }
    pub fn len(&self) -> usize {
        self.inner.with_value(|v| v.len())
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub fn snapshot(&self) -> Vec<(K, V)> {
        self.inner.with_value(|v| v.clone())
    }
}

impl<K: PartialEq + Clone + 'static, V: PartialEq + Clone + 'static> Default
    for SnapshotStateMap<K, V>
{
    fn default() -> Self {
        Self::new()
    }
}

pub fn mutable_state_map_of<K: PartialEq + Clone + 'static, V: PartialEq + Clone + 'static>(
) -> SnapshotStateMap<K, V> {
    SnapshotStateMap::new()
}

/// `mutable_state_of(initial)`。
///
/// 要求 `T: PartialEq`：`MutableState::set`/`update` 据此在值未变化时不触发失效，
/// 从而避免「同值反复写 → 重组无限不收敛」之类的问题。
pub fn mutable_state_of<T: PartialEq + 'static>(value: T) -> MutableState<T> {
    let id = with_rt(|rt| {
        let id = rt.states.len() as u32;
        rt.states.push(StateSlot {
            value: Box::new(value),
            version: rt.state_version,
            history: Vec::new(),
            eq: Box::new(|a: &dyn Any, b: &dyn Any| a.downcast_ref::<T>() == b.downcast_ref::<T>()),
        });
        StateId(id)
    });
    MutableState {
        id,
        _marker: std::marker::PhantomData,
    }
}

impl<T: 'static> MutableState<T> {
    fn key(&self) -> u32 {
        self.id.0
    }

    /// 派生只读状态视图（Compose `MutableState<T>` → `State<T>`）。
    pub fn as_state(&self) -> State<T> {
        State::from_mutable(*self)
    }

    pub(crate) fn register_state_read(&self) {
        register_read(self.id.0);
    }

    pub(crate) fn notify_state_changed(&self) {
        let key = self.id.0;
        with_rt(|rt| invalidate_state(rt, key));
        process_invalidations();
        crate::snapshot::notify_write(StateId(key));
    }

    /// 读非 Copy 类型（借阅窗口）。
    pub fn with_value<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        register_read(self.key());
        let key = self.key();
        let mut f = Some(f);
        if let Some(result) = crate::snapshot::with_snapshot_value(key, |cached| {
            let f = f.take().expect("read callback invoked once");
            if let Some(value) = cached {
                return f(value);
            }
            let version = crate::snapshot::current_version().expect("active snapshot");
            with_rt(|rt| {
                f(rt.states[key as usize]
                    .value_at(version)
                    .downcast_ref::<T>()
                    .unwrap())
            })
        }) {
            return result;
        }
        let f = f.take().expect("read callback not invoked");
        with_rt(|rt| f(rt.states[key as usize].value.downcast_ref::<T>().unwrap()))
    }

    /// 原地借阅写（不触发失效，用于批量更新后手动 `invalidate`）。
    pub fn peek_mut<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let key = self.key();
        with_rt(|rt| f(rt.states[key as usize].value.downcast_mut::<T>().unwrap()))
    }
}

impl<T: 'static + PartialEq> MutableState<T> {
    /// 写入并在值变化时失效读者（Compose `value = x`）。
    ///
    /// 与 Compose `Snapshot` 一致：仅当新值与旧值不相等时才通知读者；
    /// 同值写入不会触发重组，从根上消除「组合期写自己读的 state」类死循环。
    pub fn set(&self, value: T) {
        let key = self.key();
        // 快照内写：只进隔离写集合，不立即全局生效/失效（apply 时统一提交）。
        if crate::snapshot::in_snapshot() {
            if !crate::snapshot::write_capture(key, Box::new(value)) {
                panic!("Cannot modify a state object in a read-only snapshot");
            }
            return;
        }
        let changed = with_rt(|rt| commit_state_value(rt, key, Box::new(value)));
        if changed {
            process_invalidations();
            crate::snapshot::notify_write(StateId(key));
        }
    }

    /// 原地更新并在值变化时失效读者（Compose `value = value.apply(...)`）。
    pub fn update(&self, f: impl FnOnce(&mut T))
    where
        T: Clone,
    {
        let key = self.key();
        if crate::snapshot::in_snapshot() {
            // 快照内：基于快照视图读旧值，算新值后写入隔离集合。
            let old = self.read_clone();
            let mut new = old;
            f(&mut new);
            if !crate::snapshot::write_capture(key, Box::new(new)) {
                panic!("Cannot modify a state object in a read-only snapshot");
            }
            return;
        }
        let changed = with_rt(|rt| {
            let slot = &mut rt.states[key as usize];
            let old = slot.value.downcast_ref::<T>().unwrap().clone();
            f(slot.value.downcast_mut::<T>().unwrap());
            if !(slot.eq)(slot.value.as_ref(), &old) {
                record_previous_state(rt, key, Box::new(old));
                invalidate_state(rt, key);
                true
            } else {
                false
            }
        });
        if changed {
            process_invalidations();
            crate::snapshot::notify_write(StateId(key));
        }
    }
}

impl<T: Copy + 'static> MutableState<T> {
    /// 读并注册依赖（Compose `value` getter）。
    pub fn get(&self) -> T {
        register_read(self.key());
        let key = self.key();
        // 快照内读优先命中写集合/读缓存（对齐 Compose snapshot isolation）。
        crate::snapshot::read_or(key, || {
            let version = crate::snapshot::current_version().unwrap_or(u64::MAX);
            with_rt(|rt| {
                *rt.states[key as usize]
                    .value_at(version)
                    .downcast_ref::<T>()
                    .unwrap()
            })
        })
    }

    /// 读但不注册依赖（Compose `unread_value`，绘制/事件读取用）。
    pub fn read_unregistered(&self) -> T {
        let key = self.key();
        crate::snapshot::read_or(key, || {
            let version = crate::snapshot::current_version().unwrap_or(u64::MAX);
            with_rt(|rt| {
                *rt.states[key as usize]
                    .value_at(version)
                    .downcast_ref::<T>()
                    .unwrap()
            })
        })
    }
}

impl<T: Clone + 'static> MutableState<T> {
    /// 读克隆（非 Copy 类型，注册依赖）。
    pub fn read_clone(&self) -> T {
        register_read(self.id.0);
        let key = self.id.0;
        crate::snapshot::read_clone_or(key, || {
            let version = crate::snapshot::current_version().unwrap_or(u64::MAX);
            with_rt(|rt| {
                rt.states[key as usize]
                    .value_at(version)
                    .downcast_ref::<T>()
                    .unwrap()
                    .clone()
            })
        })
    }
}

// ── 依赖注册与失效 ──────────────────────────────────────────────────────────

fn register_read(key: u32) {
    let group = current_restart_group();
    with_rt(|rt| {
        // 组级读取额外记录：跳过函数体时据此重放依赖，状态失效据此标记组。
        capture_read(rt, key);
        if let Some(&ctx) = rt.read_stack.last() {
            match ctx {
                ReadCtx::Scope(sid) => {
                    let reader = match group {
                        Some(g) if g.scope == sid => ReaderKey::Group(g),
                        _ => ReaderKey::Scope(sid),
                    };
                    rt.readers.entry(key).or_default().insert(reader);
                    rt.scope_reads.entry(sid.0).or_default().insert(key);
                }
                ReadCtx::Observer(oid) => {
                    rt.readers
                        .entry(key)
                        .or_default()
                        .insert(ReaderKey::Observer(oid));
                    rt.observer_reads.entry(oid).or_default().insert(key);
                }
            }
        }
    });
}

fn unsubscribe_scope(rt: &mut RuntimeData, sid: ScopeId) {
    if let Some(old) = rt.scope_reads.remove(&sid.0) {
        for k in old {
            if let Some(set) = rt.readers.get_mut(&k) {
                set.retain(|r| match r {
                    ReaderKey::Scope(s) => *s != sid,
                    ReaderKey::Group(g) => g.scope != sid,
                    ReaderKey::Observer(_) => true,
                });
                if set.is_empty() {
                    rt.readers.remove(&k);
                }
            }
        }
    }
}

fn unsubscribe_observer(rt: &mut RuntimeData, oid: u64) {
    if let Some(old) = rt.observer_reads.remove(&oid) {
        for k in old {
            if let Some(set) = rt.readers.get_mut(&k) {
                set.remove(&ReaderKey::Observer(oid));
                if set.is_empty() {
                    rt.readers.remove(&k);
                }
            }
        }
    }
}

fn invalidate_state(rt: &mut RuntimeData, key: u32) {
    let affected: Vec<ReaderKey> = rt
        .readers
        .get(&key)
        .map(|s| s.iter().copied().collect())
        .unwrap_or_default();
    if affected.is_empty() {
        return;
    }
    // 仅收集，处理放到借用外（观察者闭包需要再入 runtime）
    rt.invalidations.extend(affected);
}

/// 失效传播 / 重组收敛的最大轮数 —— 超过即强制退出，把「必然冻死」降级为「可定位告警」。
const MAX_INVALIDATION_ROUNDS: usize = 64;
const MAX_RECOMPOSE_ROUNDS: usize = 64;

static INVALIDATION_WARNED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static RECOMPOSE_WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 循环未收敛告警（同名只打印一次，避免每帧刷屏）。
fn warn_unconverged(what: &str, rounds: usize) {
    eprintln!(
        "[compose] {what} 连续 {rounds} 轮仍未收敛，已强制退出以避免死循环。\n\
         \x20       常见原因：① 组合期写入自己正在读的 state（自失效作用域）；\n\
         \x20       ② 观察者互相失效；③ 状态在重组中被无条件重写。"
    );
}

/// 消费本轮失效（在 with_rt 借用外调用）。
fn process_invalidations() {
    let mut rounds = 0usize;
    loop {
        let batch: Vec<ReaderKey> = with_rt(|rt| std::mem::take(&mut rt.invalidations));
        if batch.is_empty() {
            break;
        }
        rounds += 1;
        if rounds > MAX_INVALIDATION_ROUNDS {
            if !INVALIDATION_WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                warn_unconverged("process_invalidations", MAX_INVALIDATION_ROUNDS);
            }
            break;
        }
        let mut any = false;
        for r in batch {
            match r {
                ReaderKey::Scope(sid) => {
                    schedule_scope(sid);
                    any = true;
                }
                ReaderKey::Observer(oid) => {
                    run_observer(oid);
                    any = true;
                }
                ReaderKey::Group(id) => {
                    mark_restart_group_invalid(id);
                    schedule_scope(id.scope);
                    any = true;
                }
            }
        }
        if any {
            run_recompose_listeners();
        }
    }
}

fn run_recompose_listeners() {
    let mut listeners = with_rt(|rt| std::mem::take(&mut rt.recompose_listeners));
    for l in listeners.values_mut() {
        l();
    }
    with_rt(|rt| rt.recompose_listeners = listeners);
}

/// 观察者运行（借用外执行闭包，take-put）。
fn run_observer(oid: u64) {
    let mut slot = with_rt(|rt| {
        unsubscribe_observer(rt, oid);
        rt.read_stack.push(ReadCtx::Observer(oid));
        rt.observers
            .get_mut(oid as usize)
            .and_then(|slot| slot.take())
    });
    if let Some(mut slot) = slot.take() {
        (slot.f)();
        with_rt(|rt| {
            rt.read_stack.pop();
            let alive = slot.owner.is_none_or(|owner| {
                rt.scopes
                    .get(owner.0 as usize)
                    .and_then(|scope| scope.as_ref())
                    .is_some_and(|scope| !scope.disposed)
            });
            if alive && rt.observers[oid as usize].is_none() {
                rt.observers[oid as usize] = Some(slot);
            } else if !alive {
                unsubscribe_observer(rt, oid);
            }
        });
    } else {
        with_rt(|rt| {
            rt.read_stack.pop();
        });
    }
}

fn schedule_scope_rt(rt: &mut RuntimeData, sid: ScopeId) {
    if rt.pending_set.insert(sid) {
        rt.pending.push(sid);
    }
}

/// 读取状态句柄的 arena id（测试 / 调试用：验证 remember 身份）。
pub fn state_id<T: 'static>(st: MutableState<T>) -> u32 {
    st.id.0
}

/// 提交快照的隔离写集合到全局状态并失效读者（对齐 Compose `MutableSnapshot.apply()`）。
pub fn apply_snapshot(sid: crate::snapshot::SnapshotId) {
    crate::snapshot::apply_with(sid, |key, value| {
        with_rt(|rt| {
            commit_state_value(rt, key, value);
        });
    });
    process_invalidations();
}

/// 调度作用域重组（幂等）。
pub fn schedule_scope(sid: ScopeId) {
    with_rt(|rt| schedule_scope_rt(rt, sid));
}

// ══════════════════════════════ 作用域 ══════════════════════════════

/// Composer 句柄 — 组合函数第一个参数。
///
/// 对齐 Compose `Composer`：携带本次调用的调用点身份、所属重组作用域与 changed 位掩码。
/// `#[composable]` 生成的隐藏入口把它压入显式栈，嵌套调用经 `current_composer()` 读到父帧。
#[derive(Clone, Copy, Debug)]
pub struct Composer {
    scope: Option<ScopeId>,
    site: u64,
    changed: Changed,
}

impl Composer {
    /// 本次 composable 调用的 changed 位掩码。
    pub fn changed(&self) -> Changed {
        self.changed
    }

    /// 发起本次调用时所在的重组作用域。
    pub fn scope(&self) -> Option<ScopeId> {
        self.scope
    }

    /// 调用点身份（宏在展开点生成）。
    pub fn call_site(&self) -> u64 {
        self.site
    }
}

struct ArgSnapshot {
    value: Box<dyn Any>,
}

/// 可比较参数类型的类型擦除操作：clone 进 Any + 相等判断。
struct ArgTypeInfo {
    clone: fn(&dyn Any) -> Box<dyn Any>,
    eq: fn(&dyn Any, &dyn Any) -> bool,
}

fn register_comparable<T: Clone + PartialEq + 'static>(map: &mut HashMap<TypeId, ArgTypeInfo>) {
    map.insert(
        TypeId::of::<T>(),
        ArgTypeInfo {
            clone: |a| Box::new(a.downcast_ref::<T>().expect("arg type").clone()),
            eq: |a, b| {
                a.downcast_ref::<T>()
                    .zip(b.downcast_ref::<T>())
                    .is_some_and(|(a, b)| a == b)
            },
        },
    );
}

fn build_comparable_types() -> HashMap<TypeId, ArgTypeInfo> {
    let mut map = HashMap::new();
    register_comparable::<bool>(&mut map);
    register_comparable::<char>(&mut map);
    register_comparable::<i8>(&mut map);
    register_comparable::<i16>(&mut map);
    register_comparable::<i32>(&mut map);
    register_comparable::<i64>(&mut map);
    register_comparable::<isize>(&mut map);
    register_comparable::<u8>(&mut map);
    register_comparable::<u16>(&mut map);
    register_comparable::<u32>(&mut map);
    register_comparable::<u64>(&mut map);
    register_comparable::<usize>(&mut map);
    register_comparable::<f32>(&mut map);
    register_comparable::<f64>(&mut map);
    register_comparable::<String>(&mut map);
    register_comparable::<&'static str>(&mut map);
    register_comparable::<crate::foundation::Color>(&mut map);
    register_comparable::<crate::foundation::Dp>(&mut map);
    register_comparable::<crate::foundation::Size>(&mut map);
    register_comparable::<crate::foundation::Offset>(&mut map);
    register_comparable::<crate::foundation::Rect>(&mut map);
    register_comparable::<MutableState<i32>>(&mut map);
    register_comparable::<MutableState<usize>>(&mut map);
    register_comparable::<MutableState<bool>>(&mut map);
    register_comparable::<MutableState<String>>(&mut map);
    register_comparable::<MutableState<&'static str>>(&mut map);
    map
}

/// 调用点参数变化跟踪：可比较类型按值比较并缓存快照，其余保守认为变化。
///
/// 用 `TypeId` 注册表而非 trait 特化：稳定 Rust 下 autoref 特化对
/// `Box<dyn Fn()>` / `ColorScheme` 等不可比较类型无法可靠回退。
#[doc(hidden)]
pub fn compose_changed_bit<T: 'static>(arg: &T, site: u64, index: usize) -> bool {
    let any = arg as &dyn Any;
    let type_id = any.type_id();
    with_rt(|rt| {
        let Some(info) = rt.compose_arg_types.get(&type_id) else {
            return true;
        };
        let key = (site, index);
        match rt.compose_arg_snapshots.get(&key) {
            Some(snap) if (info.eq)(any, &*snap.value) => false,
            _ => {
                let cloned = (info.clone)(any);
                rt.compose_arg_snapshots.insert(key, ArgSnapshot { value: cloned });
                true
            }
        }
    })
}

/// 由宏在展开点把 `file!/line!/column!` 折叠为稳定的调用点身份。
#[doc(hidden)]
pub fn call_site_hash(site: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    site.hash(&mut hasher);
    hasher.finish()
}

/// 当前 Composer 句柄：优先取显式注入的调用帧，否则从当前重组作用域构造。
pub fn current_composer() -> Composer {
    // draw 闭包可能在 with_rt 借用内调用 composable；此时安全降级为空上下文。
    RUNTIME.with(|rt| match rt.try_borrow() {
        Ok(rt) => match rt.composer_stack.last().copied() {
            Some(c) => c,
            None => Composer {
                scope: rt.current_scope_id(),
                site: 0,
                changed: Changed::UNKNOWN,
            },
        },
        Err(_) => Composer {
            scope: None,
            site: 0,
            changed: Changed::UNKNOWN,
        },
    })
}

/// 为一次 composable 调用构造 Composer（宏在调用点传入 key 与 changed）。
#[doc(hidden)]
pub fn composer_for_call(site: u64, changed: Changed) -> Composer {
    RUNTIME.with(|rt| match rt.try_borrow() {
        Ok(rt) => Composer {
            scope: rt.current_scope_id(),
            site,
            changed,
        },
        Err(_) => Composer {
            scope: None,
            site,
            changed,
        },
    })
}

/// `enter_composer` 的 RAII Guard：作用域结束/panic 均弹栈。
pub struct ComposerGuard {
    /// RUNTIME 已被借（如 draw 闭包内）时压栈失败，Drop 不再弹栈。
    pushed: bool,
}

impl Drop for ComposerGuard {
    fn drop(&mut self) {
        if !self.pushed {
            return;
        }
        RUNTIME.with(|rt| {
            if let Ok(mut rt) = rt.try_borrow_mut() {
                rt.composer_stack.pop();
            }
        });
    }
}

/// 压入 Composer 帧，返回 Guard（供宏生成代码在 `__compose_call` 内使用）。
#[doc(hidden)]
pub fn enter_composer(composer: Composer) -> ComposerGuard {
    // draw 闭包在 with_rt 借用内调用 composable 时无法压栈；安全降级为不压栈。
    let pushed = RUNTIME.with(|rt| match rt.try_borrow_mut() {
        Ok(mut rt) => {
            rt.composer_stack.push(composer);
            true
        }
        Err(_) => false,
    });
    ComposerGuard { pushed }
}

/// 在给定 Composer 上下文中执行组合逻辑（RAII 平衡）。
pub fn with_composer<R>(composer: Composer, f: impl FnOnce() -> R) -> R {
    let _guard = enter_composer(composer);
    f()
}

/// 当前 composable 调用的 changed 位掩码。
pub fn current_changed() -> Changed {
    current_composer().changed
}

// ═══════════════ Restart Group（changed 位真正跳过重组） ═══════════════
//
// 对齐 Compose `start_restart_group/end_restart_group`：每个 composable 调用点一个组。
// changed==0 且组内无状态失效时跳过函数体——节点从上次捕获回放（run_scope 已 clear
// 父子树），remember 槽位重新 touch，状态依赖重新注册。状态失效按组粒度记录，
// 因此只有真正读到该状态的组会在下次重组重跑。

/// 重启组身份：调用点 key + 所属重组作用域。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RestartGroupId {
    pub(crate) scope: ScopeId,
    pub(crate) key: u64,
}

#[derive(Default)]
struct GroupCapture {
    nodes: Vec<NodeRef>,
    slots: Vec<usize>,
    reads: Vec<u32>,
}

struct RestartGroupState {
    nodes: Vec<NodeRef>,
    slots: Vec<usize>,
    reads: Vec<u32>,
    invalid: bool,
}

/// 暂停组捕获的 Guard：`emit_scope` 在子作用域内组合时用。
pub(crate) struct CapturePauseGuard;

impl Drop for CapturePauseGuard {
    fn drop(&mut self) {
        with_rt(|rt| rt.capture_pause_depth = rt.capture_pause_depth.saturating_sub(1));
    }
}

pub(crate) fn pause_group_capture() -> CapturePauseGuard {
    with_rt(|rt| rt.capture_pause_depth += 1);
    CapturePauseGuard
}

pub(crate) fn capture_node_for_restart_group(rt: &mut RuntimeData, node: NodeRef) {
    if rt.capture_pause_depth > 0 {
        return;
    }
    for cap in rt.group_captures.iter_mut() {
        cap.nodes.push(node.clone());
    }
}

fn capture_slot(cursor: usize) {
    with_rt(|rt| {
        if rt.capture_pause_depth > 0 {
            return;
        }
        for cap in rt.group_captures.iter_mut() {
            cap.slots.push(cursor);
        }
    });
}

fn capture_read(rt: &mut RuntimeData, key: u32) {
    if rt.capture_pause_depth > 0 {
        return;
    }
    for cap in rt.group_captures.iter_mut() {
        cap.reads.push(key);
    }
}

/// 当前 restart group（供 register_read 注册组级读者）。
fn current_restart_group() -> Option<RestartGroupId> {
    with_rt(|rt| rt.restart_group_stack.last().copied())
}

/// 重启组 Guard：Drop 时退出 composer group 并保存本次捕获（或恢复上层捕获）。
pub struct RestartGroupGuard {
    id: Option<RestartGroupId>,
    execute: bool,
    captured: bool,
}

/// 进入重启组。宏在 `__compose_call` 开头调用；`site == 0`（普通直接调用）不启用跳过。
pub fn start_restart_group(site: u64, changed: Changed) -> RestartGroupGuard {
    // 组合外调用 / draw 闭包内降级场景不启用 restart group。
    let Some(scope) = current_composer().scope else {
        return RestartGroupGuard {
            id: None,
            execute: true,
            captured: false,
        };
    };
    let id = RestartGroupId { scope, key: site };

    if site != 0 {
        with_rt(|rt| {
            if let Some(s) = rt.scopes.get_mut(scope.0 as usize).and_then(|s| s.as_mut()) {
                enter_composer_group(s, Some(site));
            }
            rt.restart_group_stack.push(id);
        });
    }

    let (execute, replay) = if site == 0 {
        (true, None)
    } else {
        with_rt(|rt| match rt.restart_groups.get_mut(&id) {
            Some(st) if changed == Changed::NONE && !st.invalid => {
                let replay = GroupCapture {
                    nodes: st.nodes.clone(),
                    slots: st.slots.clone(),
                    reads: st.reads.clone(),
                };
                st.invalid = false;
                (false, Some(replay))
            }
            Some(st) => {
                st.invalid = false;
                (true, None)
            }
            None => (true, None),
        })
    };

    // 捕获栈只在执行时进入；回放不算新捕获。
    let captured = with_rt(|rt| execute && site != 0 && rt.capture_pause_depth == 0);
    if captured {
        with_rt(|rt| rt.group_captures.push(GroupCapture::default()));
    }

    if let Some(replay) = replay {
        replay_group(&id, replay);
    }

    RestartGroupGuard {
        id: if site != 0 { Some(id) } else { None },
        execute,
        captured,
    }
}

fn replay_group(id: &RestartGroupId, replay: GroupCapture) {
    // 1. 回放节点：run_scope 已 clear 父子树，按调用顺序重挂保持顺序。
    let parent = with_rt(|rt| rt.current_node_ref());
    if let Some(parent) = parent {
        // 追加到当前已有节点之后：前面的组可能已执行并挂入新节点。
        let start = with_rt(|rt| rt.node(&parent).borrow().children.len());
        with_rt(|rt| {
            crate::applier::apply(|ap, rt| {
                for (i, node) in replay.nodes.iter().enumerate() {
                    ap.insert_bottom_up(rt, parent.clone(), start + i, node.clone());
                }
            }, rt);
        });
    }
    // 2. touch remember 槽位，避免 finish_composer_pass 把它们当陈旧槽清除。
    with_rt(|rt| {
        if let Some(s) = rt.scopes.get_mut(id.scope.0 as usize).and_then(|s| s.as_mut()) {
            for cursor in replay.slots {
                s.composer.touched_slots.insert(cursor);
            }
        }
    });
    // 3. 重放状态依赖：跳过时仍需订阅，状态变化才会让本组下次重跑。
    with_rt(|rt| {
        for key in replay.reads {
            rt.readers
                .entry(key)
                .or_default()
                .insert(ReaderKey::Group(*id));
            rt.scope_reads.entry(id.scope.0).or_default().insert(key);
        }
    });
}

impl Drop for RestartGroupGuard {
    fn drop(&mut self) {
        let Some(id) = self.id else { return };
        with_rt(|rt| {
            let capture = if self.captured {
                rt.group_captures.pop()
            } else {
                None
            };
            if self.execute {
                if let Some(capture) = capture {
                    rt.restart_groups.insert(
                        id,
                        RestartGroupState {
                            nodes: capture.nodes,
                            slots: capture.slots,
                            reads: capture.reads,
                            invalid: false,
                        },
                    );
                }
            }
            rt.restart_group_stack.pop();
            if let Some(s) = rt.scopes.get_mut(id.scope.0 as usize).and_then(|s| s.as_mut()) {
                s.composer.groups.pop();
            }
        });
    }
}

/// 宏生成代码用：本组本次是否应执行函数体。
pub fn restart_group_should_execute(guard: &RestartGroupGuard) -> bool {
    guard.execute
}

/// 状态失效时标记对应组（借用外调用，避免嵌套 RuntimeData 借）。
pub(crate) fn mark_restart_group_invalid(id: RestartGroupId) {
    with_rt(|rt| {
        if let Some(st) = rt.restart_groups.get_mut(&id) {
            st.invalid = true;
        }
    });
}

/// Jetpack Compose `changed` 位掩码：第 i 位表示第 i 个参数可能变化。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changed(pub u32);

impl Changed {
    /// 确定未变化。
    pub const NONE: Self = Changed(0);
    /// 未计算位掩码，保守认为所有参数都可能变化。
    pub const UNKNOWN: Self = Changed(u32::MAX);

    /// 无调用点上下文时的保守构造。
    pub fn of<T>(_args: T) -> Self {
        Self::UNKNOWN
    }

    /// 由位掩码构造（宏在调用点按参数比较生成）。
    pub fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    /// 原始位掩码。
    pub fn bits(self) -> u32 {
        self.0
    }

    /// 是否至少有一个参数可能变化。
    pub fn is_changed(self) -> bool {
        self.0 != 0
    }
}

/// 分配新作用域（无 c 版本，供 `emit_scope_impl` 在 root 路径使用）。
fn alloc_scope() -> ScopeId {
    with_rt(|rt| {
        let sid = ScopeId(rt.scopes.len() as u32);
        rt.scopes.push(Some(ScopeData {
            node: None,
            slots: SlotTable::new(),
            child_scopes: Vec::new(),
            group_path: None,
            composer: ComposerState::default(),
            content: None,
            parent_scope: None,
            locals: HashMap::new(),
            disposed: false,
        }));
        sid
    })
}

/// 在指定父作用域下按 key 发射子组合（对齐 Compose `SubcomposeLayout.subcompose`）。
///
/// 临时把父 scope / 父节点压入栈，复用 `emit_keyed_scope` 的 keyed 作用域语义，
/// 使同一 slot 的子内容跨轮复用 remember 状态。
pub fn subcompose_scope(parent: ScopeId, key: u64, content: impl Fn() + 'static) -> ScopeId {
    let node = with_rt(|rt| {
        rt.scopes
            .get(parent.0 as usize)
            .and_then(|o| o.as_ref())
            .and_then(|s| s.node.clone())
    });
    with_rt(|rt| {
        rt.frames.push(CompositionFrame::Scope {
            sid: parent,
            node: node.clone(),
        });
    });
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        emit_subcompose_scope(key, content)
    }));
    with_rt(|rt| {
        rt.frames.pop();
    });
    match result {
        Ok(sid) => sid,
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

fn emit_subcompose_scope(key: u64, content: impl Fn() + 'static) -> ScopeId {
    emit_scope_impl(Vec::new(), None, Some(key), true, content)
}

/// 发射重组作用域：内容作为 `content` 运行，其发射的 widget 挂到当前父节点。
///
/// 子作用域按父作用域内位置复用（槽位语义），父重组时立即重跑。
/// 父作用域从线程局部 `scope_stack` 读取（不再需要显式传入 `c`）。
pub fn emit_scope(content: impl Fn() + 'static) -> ScopeId {
    emit_scope_impl(Vec::new(), None, None, false, content)
}

/// 按 key 发射子作用域：同一父作用域同一位置，key 相同则复用、key 变化则整体重建。
///
/// 用于「同一位置渲染不同分支/页面」时隔离状态：普通 `emit_scope` 只按位置复用，
/// 分支 A 的 `remember { mutable_state_of(3) }` 会被分支 B 的 `remember { mutable_state_of(0) }`
/// 原样继承（两者都是 `MutableState<usize>`，downcast 成功），使 B 读到越界值而 panic。
/// 键控后 key 变化即清空该作用域的 remember 槽与后代，等价于 Compose `key(idx) { ... }`。
pub fn emit_keyed_scope(key: u64, content: impl Fn() + 'static) -> ScopeId {
    emit_scope_impl(Vec::new(), None, Some(key), false, content)
}

/// 内容发射到指定容器节点（widget 容器实现用：Column/Row/box 的 content 作用域）。
pub(crate) fn emit_scope_into(
    node: crate::layout::NodeRef,
    content: impl Fn() + 'static,
) -> ScopeId {
    emit_scope_impl(Vec::new(), Some(node), None, false, content)
}

/// 创建独立子组合作用域（不进入父作用域的 `child_scopes` 位置槽）。
///
/// 浮层需要「父组合上下文 + 独立生命周期」：宿主重组不能按位置复用 / 销毁它，
/// 但它仍通过 `parent_scope` 继承 `CompositionLocal`。节点挂到 `parent_node` 下，
/// 因而继续参与普通布局、绘制与命中测试。
pub fn create_detached_scope(
    parent_node: crate::layout::NodeRef,
    parent_scope: ScopeId,
    key: u64,
    content: impl Fn() + 'static,
) -> ScopeId {
    let sid = alloc_scope();
    crate::runtime::with_rt(|rt| {
        rt.frames.push(CompositionFrame::Node { node: parent_node });
    });
    let node_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::layout::add_node(
            crate::layout::Policy::Box(crate::layout::Alignment::TopStart),
            // 浮层作用域的包装节点只是组合/生命周期锚点，没有绘制或点击语义。
            // 若它按孩子自然尺寸撑满宿主，就会成为覆盖页面控件的透明命中层：
            // 点击落到这个无 on_click 的节点上，兄弟子树再也收不到事件。
            // 空命中区让包装节点自身透明，孩子仍照常参与命中（hit_node 先测孩子）。
            crate::layout::Modifier::hit_area(-1.0, -1.0, 0.0, 0.0),
        )
    }));
    crate::runtime::with_rt(|rt| {
        rt.frames.pop();
    });
    let node = match node_result {
        Ok(node) => node,
        Err(payload) => std::panic::resume_unwind(payload),
    };
    crate::runtime::with_rt(|rt| {
        let s = rt.scopes[sid.0 as usize].as_mut().unwrap();
        s.node = Some(node.clone());
        s.group_path = Some(vec![GroupKey::Explicit(key)]);
        s.parent_scope = Some(parent_scope);
        s.content = Some(Box::new(content));
        rt.node_mut(node.clone()).borrow_mut().owner_scope = Some(sid);
    });
    sid
}

/// 立即运行刚创建的独立子组合（创建与运行分开，便于宿主先登记 z-order 再执行内容）。
pub fn run_detached_scope(sid: ScopeId) {
    run_scope(sid);
}

/// 更新独立子组合内容并调度重组；节点身份与 remember 槽保持不变。
pub fn update_detached_scope_content(sid: ScopeId, content: impl Fn() + 'static) {
    let scheduled = crate::runtime::with_rt(|rt| {
        let Some(Some(s)) = rt.scopes.get_mut(sid.0 as usize) else {
            return false;
        };
        if s.disposed {
            return false;
        }
        s.content = Some(Box::new(content));
        true
    });
    if scheduled {
        schedule_scope(sid);
    }
}

/// 独立子组合的锚节点（浮层定位 / 测试用）。
pub fn detached_scope_node(sid: ScopeId) -> Option<crate::layout::NodeRef> {
    crate::runtime::with_rt(|rt| {
        rt.scopes
            .get(sid.0 as usize)
            .and_then(|s| s.as_ref())
            .and_then(|s| s.node.clone())
            .map(|r| r.id())
    })
}

fn reset_composer_pass(scope: &mut ScopeData) {
    scope.composer.groups.clear();
    scope.composer.next_data = 0;
    scope.composer.next_group = 0;
    scope.composer.next_node = 0;
    scope.composer.touched_groups.clear();
    scope.composer.touched_slots.clear();
    scope.composer.touched_children.clear();
}

fn composer_group_keys(scope: &ScopeData) -> Vec<GroupKey> {
    scope
        .composer
        .groups
        .iter()
        .map(|group| group.key)
        .collect()
}

fn composer_group_path(scope: &ScopeData) -> Vec<ComposerPathPart> {
    scope
        .composer
        .groups
        .iter()
        .map(|group| ComposerPathPart::Group(group.key))
        .collect()
}

fn enter_composer_group(scope: &mut ScopeData, key: Option<u64>) -> Vec<GroupKey> {
    let ordinal = scope
        .composer
        .groups
        .last()
        .map_or(scope.composer.next_group, |group| group.next_group);
    if let Some(parent) = scope.composer.groups.last_mut() {
        parent.next_group += 1;
    } else {
        scope.composer.next_group += 1;
    }
    let key = key.map_or(GroupKey::Position(ordinal as u64), |value| {
        GroupKey::Explicit(value)
    });
    let mut path = composer_group_keys(scope);
    path.push(key);
    scope.composer.touched_groups.insert(path.clone());
    scope.composer.groups.push(ComposerGroup {
        key,
        next_data: 0,
        next_group: 0,
    });
    path
}

/// 显式 Composer group。条件分支应各自位于独立 group 中，才能保留组内 remember 身份。
pub fn composable_group(content: impl FnOnce()) {
    let sid = current_scope_id().expect("composable_group outside composition scope");
    with_rt(|rt| {
        enter_composer_group(rt.scopes[sid.0 as usize].as_mut().unwrap(), None);
    });
    content();
    with_rt(|rt| {
        rt.scopes[sid.0 as usize]
            .as_mut()
            .unwrap()
            .composer
            .groups
            .pop();
    });
}

/// `key(key) { content }` — 对齐 Jetpack Compose 的显式组合键。
pub fn key<T>(key: u64, content: impl FnOnce() -> T) -> T {
    let sid = current_scope_id().expect("key outside composition scope");
    with_rt(|rt| {
        enter_composer_group(rt.scopes[sid.0 as usize].as_mut().unwrap(), Some(key));
    });
    let result = content();
    with_rt(|rt| {
        rt.scopes[sid.0 as usize]
            .as_mut()
            .unwrap()
            .composer
            .groups
            .pop();
    });
    result
}

fn finish_composer_pass(scope: &mut ScopeData) -> (Vec<ScopeId>, Vec<Box<dyn FnMut()>>) {
    let mut unused = Vec::new();
    for (path, &index) in &scope.composer.slot_paths {
        let group_active = match path.split_last() {
            Some((ComposerPathPart::Data(_), groups))
                if groups
                    .iter()
                    .all(|part| matches!(part, ComposerPathPart::Group(_))) =>
            {
                let keys: Vec<GroupKey> = groups
                    .iter()
                    .filter_map(|part| match part {
                        ComposerPathPart::Group(key) => Some(*key),
                        ComposerPathPart::Data(_) => None,
                    })
                    .collect();
                keys.is_empty() || scope.composer.touched_groups.contains(&keys)
            }
            _ => false,
        };
        if !group_active || !scope.composer.touched_slots.contains(&index) {
            unused.push(index);
        }
    }
    unused.sort_unstable();
    unused.dedup();
    let cleanups = take_effect_cleanups(scope, true);
    let unused_set: HashSet<usize> = unused.iter().copied().collect();
    for index in unused.into_iter().rev() {
        scope.slots.remove_data(index);
    }
    scope
        .composer
        .slot_paths
        .retain(|_, index| !unused_set.contains(index));
    let children = std::mem::take(&mut scope.child_scopes);
    let mut stale = Vec::new();
    for child in children {
        if scope.composer.touched_children.contains(&child) {
            scope.child_scopes.push(child);
        } else {
            stale.push(child);
        }
    }
    (stale, cleanups)
}

fn emit_scope_impl(
    seed_locals: Vec<(TypeId, Box<dyn Any>)>,
    node_override: Option<crate::layout::NodeRef>,
    key: Option<u64>,
    reuse_when_touched: bool,
    content: impl Fn() + 'static,
) -> ScopeId {
    // 子作用域内的节点归子作用域自身管理；暂停父 restart group 的捕获。
    let _capture_pause = pause_group_capture();
    let parent = with_rt(|rt| rt.current_scope_id());

    let scope: ScopeId = match parent {
        Some(p) => {
            let group_path = with_rt(|rt| {
                let path = enter_composer_group(rt.scopes[p.0 as usize].as_mut().unwrap(), key);
                rt.scopes[p.0 as usize]
                    .as_mut()
                    .unwrap()
                    .composer
                    .groups
                    .pop();
                path
            });
            let reuse = with_rt(|rt| {
                let mut selected = None;
                for &child in &rt.scopes[p.0 as usize].as_ref().unwrap().child_scopes {
                    let matches = rt.scopes[child.0 as usize].as_ref().is_some_and(|scope| {
                        !scope.disposed
                            && scope.group_path.as_ref() == Some(&group_path)
                            && (reuse_when_touched
                                || !rt.scopes[p.0 as usize]
                                    .as_ref()
                                    .unwrap()
                                    .composer
                                    .touched_children
                                    .contains(&child))
                    });
                    if matches {
                        selected = Some(child);
                        break;
                    }
                }
                if let Some(child) = selected {
                    rt.scopes[p.0 as usize]
                        .as_mut()
                        .unwrap()
                        .composer
                        .touched_children
                        .insert(child);
                }
                selected
            });
            if let Some(scope) = reuse {
                with_rt(|rt| {
                    rt.scopes[scope.0 as usize].as_mut().unwrap().content = Some(Box::new(content));
                });
                scope
            } else {
                with_rt(|rt| {
                    let sid = ScopeId(rt.scopes.len() as u32);
                    rt.scopes.push(Some(ScopeData {
                        node: None,
                        slots: SlotTable::new(),
                        child_scopes: Vec::new(),
                        group_path: Some(group_path),
                        composer: ComposerState::default(),
                        content: Some(Box::new(content)),
                        parent_scope: Some(p),
                        locals: HashMap::new(),
                        disposed: false,
                    }));
                    let parent = rt.scopes[p.0 as usize].as_mut().unwrap();
                    parent.child_scopes.push(sid);
                    parent.composer.touched_children.insert(sid);
                    sid
                })
            }
        }
        None => {
            let sid = alloc_scope();
            with_rt(|rt| {
                rt.scopes[sid.0 as usize].as_mut().unwrap().content = Some(Box::new(content))
            });
            sid
        }
    };

    if !seed_locals.is_empty() {
        with_rt(|rt| {
            let locals = &mut rt.scopes[scope.0 as usize].as_mut().unwrap().locals;
            for (tid, v) in seed_locals {
                locals.insert(tid, v);
            }
        });
    }

    // 作用域容器节点：容器型 widget 传入既有节点；纯作用域（provides 等）
    // 自建透传 Box 组节点（对齐 Compose 的 Group 节点语义）。
    let node = match node_override {
        Some(n) => n,
        None => crate::layout::add_node(
            crate::layout::Policy::Box(crate::layout::Alignment::TopStart),
            crate::layout::Modifier::new(),
        ),
    };
    with_rt(|rt| {
        rt.scopes[scope.0 as usize].as_mut().unwrap().node = Some(node.clone());
        rt.node_mut(node.clone()).borrow_mut().owner_scope = Some(scope);
    });

    run_scope(scope);
    scope
}

/// （重）运行作用域：解除旧依赖 → 清子树 → 重置游标 → 跑内容 → GC 陈旧子作用域。
/// 节点 arena 可达性 GC：从组合根（及无父节点的独立根）出发标记存活节点，
/// 其余已脱离树的节点归还自由表。
///
/// 为什么不能「摘除即释放」：作用域树与节点树会错位 —— 某个活作用域的节点物理上挂在
/// 另一个作用域的节点下，祖先重组摘除子节点引用时它仍然有效。只有可达性判据同时对
/// 两类情况成立：真孤儿不可达被回收，活节点总能从根走到。
pub(crate) fn collect_node_garbage() {
    let pending = with_rt(|rt| std::mem::replace(&mut rt.node_gc_pending, false));
    if !pending {
        return;
    }
    crate::layout::sweep_nodes();
}

fn run_scope(sid: ScopeId) {
    // 准备：解订阅、摘子树、取内容（take-put 防重入）
    let (node, content) = with_rt(|rt| {
        let s = rt.scopes[sid.0 as usize].as_mut().unwrap();
        reset_composer_pass(s);
        unsubscribe_scope(rt, sid);
        let node = rt.scopes[sid.0 as usize].as_ref().unwrap().node.clone();
        if let Some(n) = node.clone() {
            // 仅摘除子节点引用，**不销毁后代作用域**：
            // 内容重跑会按位置复用子作用域（其 remember 槽随之存活）；
            // 本轮未触达的陈旧子作用域由末尾 GC 统一销毁。
            // 此前这里 dispose_subtree 会把后代 scope 置 disposed，
            // 导致位置复用永远失败、remember 状态随祖先重组整体丢失。
            // 节点身份不跨重组：旧子树只摘不立即回收 —— 作用域树与节点树可能错位
            // （某个活作用域的节点仍挂在别处），直接释放会误伤活节点。统一交给 GC：
            // 从根做可达性扫描，回收真正无人引用的节点（见 `collect_node_garbage`）。
            // 对齐 Compose Applier.clear：重组前摘除整个子树（旧节点交 GC）。
            crate::applier::apply(|ap, rt| ap.clear(rt, n.clone()), rt);
            rt.node_gc_pending = true;
            // 增量渲染：作用域重组 → 整个子树（含内联子节点，其 draw 闭包被重跑更新）
            // 标记脏；同时标记祖先，保证布局遍历不会因祖先被跳过而漏掉本子树。
            crate::layout::mark_dirty_subtree(rt, n.id());
            crate::layout::mark_dirty_path(rt, n.id());
        }
        (
            node,
            rt.scopes[sid.0 as usize].as_mut().unwrap().content.take(),
        )
    });
    drain_disposal_queue();

    let mut stale = Vec::new();
    if let Some(mut content) = content {
        // 祖先链缓冲跨调用复用：state 动画每帧都会定向重组作用域，逐个分配 `Vec` 没必要。
        let mut chain = SCOPE_CHAIN.with(|c| std::mem::take(&mut *c.borrow_mut()));
        let (extra_ancestors, scope_root, scope_root_key) = with_rt(|rt| {
            // 定向重组时祖先作用域不在栈上——从节点父链重建（CompositionLocal 沿祖先链查找）。
            // emit 路径中祖先已在栈上，跳过重复压入。
            let mut extra = 0usize;
            // 本作用域所属组合根（多窗口：同一 arena 内有多个互不相交的根）。
            let mut root = None;
            if let Some(n) = node.clone() {
                chain.clear();
                let mut cur = rt.scopes[sid.0 as usize]
                    .as_ref()
                    .and_then(|s| s.parent_scope);
                while let Some(parent_scope) = cur {
                    chain.push(parent_scope);
                    cur = rt.scopes[parent_scope.0 as usize]
                        .as_ref()
                        .and_then(|s| s.parent_scope);
                }
                let mut top = n.clone();
                let mut cur = rt.node(n.id()).parent_ref();
                while let Some(p) = cur {
                    if let Some(owner) = rt.node(p.id()).borrow().owner_scope {
                        chain.push(owner);
                    }
                    top = p.clone();
                    cur = rt.node(p.id()).parent_ref();
                }
                root = Some(top);
                // 收集顺序是 leaf→root，压栈需要 root→leaf。
                for s in chain.iter().rev() {
                    if !rt.has_scope_frame(*s) {
                        rt.frames.push(CompositionFrame::ScopeHint { sid: *s });
                        extra += 1;
                    }
                }
            }
            rt.frames.push(CompositionFrame::Scope {
                sid,
                node: node.clone(),
            });
            rt.read_stack.push(ReadCtx::Scope(sid));
            let root_key = root.as_ref().map(|r| crate::layout::root_scope(rt, r.id()));
            (extra, root, root_key)
        });
        // 组合期的“当前根”：`viewport_size` 据此取该窗口的视口（多窗口隔离）。
        let prev_root = crate::layout::current_root();
        // 定向重组（advance_frame 的全局帧）发生在任何 WindowCtx 之外，
        // CURRENT_WINDOW 为空；按本作用域的根恢复归属窗口 token，使浮层
        // (RegisterOverlay / menu_open_state) 注册到正确窗口，不会跑到别窗。
        let prev_win = current_window_token();
        let root_win = scope_root_key.and_then(|r| ROOT_WINDOW.with(|m| m.borrow().get(&r).copied()));
        if let Some(r) = scope_root.clone() {
            crate::layout::set_current_root(Some(r.id()));
        }
        if root_win.is_some() {
            let _ = set_current_window_token(root_win);
        }
        let content_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let content: &mut dyn Fn() = content.as_mut();
            content();
        }));
        if root_win.is_some() {
            let _ = set_current_window_token(prev_win);
        }
        if scope_root.is_some() {
            crate::layout::set_current_root(prev_root);
        }
        with_rt(|rt| {
            // 本轮压入：extra 个 ScopeHint + 1 个 Scope（node 可空，始终成对）。
            for _ in 0..extra_ancestors + 1 {
                rt.frames.pop();
            }
            rt.read_stack.pop();
            let s = rt.scopes[sid.0 as usize].as_mut().unwrap();
            if content_result.is_ok() {
                let (finished, forgotten) = finish_composer_pass(s);
                stale = finished;
                rt.disposal_queue.extend(forgotten);
            }
            s.content = Some(content);
        });
        SCOPE_CHAIN.with(|c| *c.borrow_mut() = chain);
        if let Err(payload) = content_result {
            std::panic::resume_unwind(payload);
        }
    }

    // 本轮未触达的 group / 子作用域已由 finish_composer_pass 标记，统一销毁并执行清理。
    for child in stale {
        with_rt(|rt| dispose_scope_rt(rt, child));
    }
    drain_disposal_queue();
}

/// 执行排队的清理器与已取消 Future 的析构（均在借用外）。
pub(crate) fn drain_disposal_queue() {
    let (queue, cancelled_futures) = with_rt(|rt| {
        (
            std::mem::take(&mut rt.disposal_queue),
            std::mem::take(&mut rt.cancelled_futures),
        )
    });
    for mut d in queue {
        d();
    }
    drop(cancelled_futures);
}

/// 释放作用域（纯函数：排队清理器，不执行；调用方负责 drain）。
pub(crate) fn dispose_scope_rt(rt: &mut RuntimeData, sid: ScopeId) {
    let s = match rt.scopes.get_mut(sid.0 as usize) {
        Some(Some(s)) => s,
        _ => return,
    };
    if s.disposed {
        return;
    }
    s.disposed = true;
    if rt.focused_scope == Some(sid) {
        rt.focused_scope = None;
    }
    let children = std::mem::take(&mut s.child_scopes);
    let effect_cleanups = take_effect_cleanups(s, false);
    // 作用域独占的节点子树随之回收（父作用域重跑时通常已摘除并回收，`alive` 兜底防重）；
    // 挂在本作用域节点上的帧驱动一并注销 —— 对齐 Compose「组合取消即取消 with_frame_nanos」。
    if let Some(n) = s.node.take() {
        if let Some(p) = rt.node(n.id()).parent_ref() {
            // 对齐 Compose Applier.remove：从父节点摘除（默认实现等价原 retain）。
            let pos = rt.node(p.id()).borrow().children.iter().position(|c| c.id() == n.id());
            if let Some(i) = pos {
                crate::applier::apply(|ap, rt| ap.remove(rt, p, i, 1), rt);
            }
        }
        rt.node_gc_pending = true;
    }
    rt.frame_drivers.retain(|_, d| d.owner != Some(sid));
    for slot in rt.semantic_actions.iter_mut() {
        if slot.as_ref().is_some_and(|s| s.owner == Some(sid)) {
            *slot = None;
        }
    }
    for (index, slot) in rt.observers.iter_mut().enumerate() {
        if slot
            .as_ref()
            .is_some_and(|observer| observer.owner == Some(sid))
        {
            *slot = None;
            rt.observer_reads.remove(&(index as u64));
        }
    }
    // 对齐 Compose：LaunchedEffect / remember_coroutine_scope 的协程随组合销毁取消。
    for t in rt.tasks.iter_mut().flatten() {
        if t.owner == Some(sid) {
            t.cancelled = true;
            if let Some(fut) = t.fut.take() {
                rt.cancelled_futures.push(fut);
            }
        }
    }
    // 未执行的 SideEffect 随作用域丢弃（对齐 Compose：取消的组合不执行副作用）。
    rt.post_recompose.retain(|(owner, _)| *owner != sid);
    unsubscribe_scope(rt, sid);
    rt.scopes[sid.0 as usize] = None;
    // ScopeId 是 arena 索引，销毁后会被后续组合复用：清掉该作用域的 restart group 状态。
    rt.restart_groups.retain(|id, _| id.scope != sid);
    rt.disposal_queue.extend(effect_cleanups);
    for ch in children {
        dispose_scope_rt(rt, ch);
    }
}

/// 作用域销毁（借用外入口）。
pub(crate) fn dispose_scope_pub(sid: ScopeId) {
    with_rt(|rt| dispose_scope_rt(rt, sid));
    drain_disposal_queue();
}

// ══════════════════════════════ remember ══════════════════════════════

/// `remember { init }` — 作用域内位置记忆（位置即身份，对齐 SlotTable 槽位语义）。
pub fn remember<T: Clone + 'static>(init: impl FnOnce() -> T) -> T {
    let sid = current_scope_id().expect("remember called outside composition scope");
    let cursor = alloc_slot(sid);
    // 短借查槽；init 在借用外执行（init 可能再入 runtime，如 mutable_state_of）
    let existing: Option<T> = with_rt(|rt| {
        let s = rt.scopes[sid.0 as usize].as_ref().unwrap();
        s.slots
            .get_data(cursor)
            .and_then(|b| b.downcast_ref::<T>().cloned())
    });
    match existing {
        Some(v) => v,
        None => {
            let v = init();
            with_rt(|rt| {
                let s = rt.scopes[sid.0 as usize].as_mut().unwrap();
                s.slots.set_data(cursor, Box::new(v.clone()));
            });
            v
        }
    }
}

/// `remember(key) { init }` — 键控记忆：key 变化时重新初始化。
pub fn keyed_remember<T: Clone + 'static>(key: u64, init: impl FnOnce() -> T) -> T {
    let sid = current_scope_id().expect("keyed_remember outside scope");
    let cursor = alloc_slot(sid);
    enum Slot<T> {
        Hit(T),
        Miss,
        KeyChange,
    }
    let probe: Slot<T> = with_rt(|rt| {
        let s = rt.scopes[sid.0 as usize].as_ref().unwrap();
        match s.slots.get_data(cursor) {
            Some(b) => {
                if let Some((k, v)) = b.downcast_ref::<(u64, T)>() {
                    if *k == key {
                        return Slot::Hit(v.clone());
                    }
                }
                Slot::KeyChange
            }
            None => Slot::Miss,
        }
    });
    match probe {
        Slot::Hit(v) => v,
        Slot::Miss | Slot::KeyChange => {
            let v = init();
            with_rt(|rt| {
                let s = rt.scopes[sid.0 as usize].as_mut().unwrap();
                s.slots.set_data(cursor, Box::new((key, v.clone())));
            });
            v
        }
    }
}

/// `remember(key1, key2, ...) { init }` — 多键记忆（Rust 无可变参数，传切片）。
///
/// 任一 key 变化即重新初始化；key 序列本身也参与槽位身份，长度变化同样视为失效。
pub fn remember_with_keys<T: Clone + 'static>(keys: &[u64], init: impl FnOnce() -> T) -> T {
    let sid = current_scope_id().expect("remember_with_keys outside scope");
    let cursor = alloc_slot(sid);
    let keys: Vec<u64> = keys.to_vec();
    enum Slot<T> {
        Hit(T),
        Miss,
        KeyChange,
    }
    let probe: Slot<T> = with_rt(|rt| {
        let s = rt.scopes[sid.0 as usize].as_ref().unwrap();
        match s.slots.get_data(cursor) {
            Some(b) => {
                if let Some((k, v)) = b.downcast_ref::<(Vec<u64>, T)>() {
                    if k == &keys {
                        return Slot::Hit(v.clone());
                    }
                }
                Slot::KeyChange
            }
            None => Slot::Miss,
        }
    });
    match probe {
        Slot::Hit(v) => v,
        Slot::Miss | Slot::KeyChange => {
            let v = init();
            with_rt(|rt| {
                let s = rt.scopes[sid.0 as usize].as_mut().unwrap();
                s.slots.set_data(cursor, Box::new((keys, v.clone())));
            });
            v
        }
    }
}

/// 分配当前 Composer 路径对应的 data 槽；路径而非本轮下标决定 remember 身份。
fn alloc_slot(sid: ScopeId) -> usize {
    let cursor = with_rt(|rt| {
        let s = rt.scopes[sid.0 as usize].as_mut().unwrap();
        let ordinal = s
            .composer
            .groups
            .last()
            .map_or(s.composer.next_data, |group| group.next_data);
        if let Some(group) = s.composer.groups.last_mut() {
            group.next_data += 1;
        } else {
            s.composer.next_data += 1;
        }
        let mut path = composer_group_path(s);
        path.push(ComposerPathPart::Data(ordinal as u64));
        if let Some(&cursor) = s.composer.slot_paths.get(&path) {
            s.composer.touched_slots.insert(cursor);
            cursor
        } else {
            let cursor = s.slots.data_len();
            s.composer.slot_paths.insert(path, cursor);
            s.composer.touched_slots.insert(cursor);
            cursor
        }
    });
    capture_slot(cursor);
    cursor
}

// ══════════════════════════════ Recomposer ══════════════════════════════

/// 重组调度器 — Compose `Recomposer`。
pub struct Recomposer;

/// 重组监听句柄（[`Recomposer::on_recompose`] 返回，关窗时注销）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecomposeListener(u64);

impl Recomposer {
    pub fn has_pending() -> bool {
        with_rt(|rt| !rt.pending.is_empty())
    }

    /// 指定组合根是否有待重组作用域。
    ///
    /// 多窗口宿主按窗口注册重组监听：只有受影响的窗口才需要请求重绘，
    /// 其余窗口保持休眠（与「静止即空闲」的性能约定一致）。
    pub fn pending_for_root(root: crate::layout::NodeRef) -> bool {
        with_rt(|rt| {
            rt.pending.iter().any(|&sid| {
                let node = rt
                    .scopes
                    .get(sid.0 as usize)
                    .and_then(|s| s.as_ref())
                    .and_then(|s| s.node.clone());
                let Some(node) = node else { return false };
                let mut cur = node;
                while let Some(p) = rt.node(cur.id()).parent_ref() {
                    cur = p;
                }
                cur == root.clone()
            })
        })
    }

    fn scope_depth_in(rt: &RuntimeData, sid: ScopeId) -> usize {
        let mut depth = 0usize;
        let mut current = sid;
        while let Some(parent) = rt.scopes[current.0 as usize]
            .as_ref()
            .and_then(|scope| scope.parent_scope)
        {
            depth = depth.saturating_add(1);
            current = parent;
        }
        depth
    }

    fn has_pending_positional_ancestor(
        rt: &RuntimeData,
        sid: ScopeId,
        batch: &HashSet<ScopeId>,
    ) -> bool {
        let mut child = sid;
        while let Some(parent) = rt.scopes[child.0 as usize]
            .as_ref()
            .and_then(|scope| scope.parent_scope)
        {
            if batch.contains(&parent)
                && rt.scopes[parent.0 as usize]
                    .as_ref()
                    .is_some_and(|scope| scope.child_scopes.contains(&child))
            {
                return true;
            }
            child = parent;
        }
        false
    }

    /// 运行全部待重组作用域（一帧的 composition pass）。
    ///
    /// 有轮数上限：若某作用域在重组中又把自己排回 pending（写了自己正在读的
    /// state），这里原本会无界循环 → 单帧卡死 + CPU 100% + 窗口空白。
    /// 超出上限则告警并退出，保证帧一定能走完。
    pub fn recompose_pending() {
        let mut rounds = 0usize;
        loop {
            // 批次缓冲跨轮/跨帧复用：`mem::take` 出去处理完再还回去。
            // 旧实现在每轮结束时丢弃缓冲，动画期间每帧都要为新调度的作用域重新分配一次。
            let mut batch: Vec<ScopeId> = with_rt(|rt| {
                let b = std::mem::take(&mut rt.pending);
                rt.pending_set.clear();
                b
            });
            if batch.is_empty() {
                with_rt(|rt| rt.pending = batch);
                collect_node_garbage();
                return;
            }
            rounds += 1;
            if rounds > MAX_RECOMPOSE_ROUNDS {
                if !RECOMPOSE_WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    warn_unconverged("Recomposer::recompose_pending", MAX_RECOMPOSE_ROUNDS);
                }
                return;
            }
            let batch_set: HashSet<ScopeId> = batch.iter().copied().collect();
            let mut ordered: Vec<(ScopeId, usize)> = with_rt(|rt| {
                batch
                    .iter()
                    .copied()
                    .map(|sid| (sid, Self::scope_depth_in(rt, sid)))
                    .collect()
            });
            ordered.sort_by_key(|(_, depth)| *depth);
            for &(sid, _) in &ordered {
                let skip = with_rt(|rt| Self::has_pending_positional_ancestor(rt, sid, &batch_set));
                if skip {
                    continue;
                }
                let alive = with_rt(|rt| {
                    rt.scopes
                        .get(sid.0 as usize)
                        .and_then(|s| s.as_ref())
                        .map(|s| !s.disposed)
                        .unwrap_or(false)
                });
                if alive {
                    run_scope(sid);
                }
            }
            // Compose `SideEffect`：本批所有作用域成功重组后执行副作用（借用外）。
            drain_post_recompose();
            // 本轮重组中新调度的作用域接回同一块缓冲，下一轮（下一帧）继续复用其容量。
            with_rt(|rt| {
                let fresh = std::mem::take(&mut rt.pending);
                batch.clear();
                batch.extend(fresh);
                rt.pending = batch;
            });
        }
    }

    /// 注册重组监听（状态变化 → 请求重绘/帧调度）。返回句柄，关窗时用
    /// [`Recomposer::off_recompose`] 注销（否则多窗口反复开关会累积监听）。
    pub fn on_recompose(listener: impl FnMut() + 'static) -> RecomposeListener {
        let id = with_rt(|rt| {
            let id = rt.listener_seq;
            rt.listener_seq += 1;
            rt.recompose_listeners.insert(id, Box::new(listener));
            id
        });
        RecomposeListener(id)
    }

    /// 注销重组监听。
    pub fn off_recompose(handle: RecomposeListener) {
        with_rt(|rt| {
            rt.recompose_listeners.remove(&handle.0);
        });
    }
}

// ══════════════════════════════ 帧时钟 ══════════════════════════════

/// 平台帧推进：每帧调用（渲染循环 / 测试手动 tick）。
/// 依次：注入帧时长 → 消费重组 → 动画帧时钟 + 帧驱动（调度重组）→ 再消费重组 → 推进协程。
pub fn advance_frame(delta: f32) {
    with_rt(|rt| {
        rt.frame_delta = delta;
        rt.frame += 1;
        // 帧时钟只前进不倒退（delta 为负/异常时保持单调）
        rt.frame_time_nanos += (delta.max(0.0) as f64) * 1_000_000_000.0;
    });
    Recomposer::recompose_pending();
    // 活跃动画集合驱动（对齐 Recomposer：只调度在跑的那些作用域）
    crate::animation::tick_animations();
    // 按压波纹推进（生长/淡出/剪枝）——与动画同处，不进组合。
    crate::layout::tick_press_state();
    run_frame_drivers();
    Recomposer::recompose_pending();
    drain_tasks();
    collect_node_garbage();
}

fn run_frame_drivers() {
    let mut ids = DRIVER_IDS.with(|c| std::mem::take(&mut *c.borrow_mut()));
    with_rt(|rt| ids.extend(rt.frame_drivers.iter().map(|(&id, d)| (id, d.owner))));
    for &(id, owner) in &ids {
        // take-put 防重入：回调里可能注销自身、销毁作用域或注册新驱动
        // 归属作用域随快照带入：注册后不变，省掉逐驱动一次 `get` 哈希查找。
        let taken = with_rt(|rt| {
            if let Some(owner) = owner {
                if !owner_alive_in(rt, owner) {
                    rt.frame_drivers.remove(&id);
                    return None;
                }
            }
            rt.frame_drivers.get_mut(&id)?.run.take().map(|f| (id, f))
        });
        if let Some((id, mut f)) = taken {
            f();
            with_rt(|rt| {
                if let Some(d) = rt.frame_drivers.get_mut(&id) {
                    d.run = Some(f);
                }
            });
        }
    }
    ids.clear();
    DRIVER_IDS.with(|c| *c.borrow_mut() = ids);
}

/// 帧驱动记录 —— 组合期注册的驱动归属当前作用域：作用域销毁即自动注销
/// （对齐 Compose 协程随 composition 取消），修掉「驱动只增不减 → 静止页仍 60fps」。
///
/// 以 id 为键存在 `HashMap` 里：每帧都要按 id take-put，线性 `Vec` 在驱动多时是 O(N²)。
pub(crate) struct FrameDriver {
    pub(crate) owner: Option<ScopeId>,
    /// 运行期被取出（take-put），空表示正在执行或已注销。
    pub(crate) run: Option<Box<dyn FnMut()>>,
}

/// 帧驱动句柄 —— 由 `add_frame_driver` 返回，用于 `remove_frame_driver` 注销。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameDriverHandle(pub(crate) u64);

/// 注册帧驱动（动画：每帧调度其作用域重组）。返回句柄以便作用域销毁时注销。
pub fn add_frame_driver(f: impl FnMut() + 'static) -> FrameDriverHandle {
    let owner = current_scope_id();
    with_rt(|rt| {
        let id = rt.frame_driver_seq;
        rt.frame_driver_seq += 1;
        rt.frame_drivers.insert(
            id,
            FrameDriver {
                owner,
                run: Some(Box::new(f)),
            },
        );
        FrameDriverHandle(id)
    })
}

/// 注销帧驱动（作用域销毁时调用，避免驱动随作用域消失后继续驻留）。
pub fn remove_frame_driver(handle: FrameDriverHandle) {
    with_rt(|rt| {
        rt.frame_drivers.remove(&handle.0);
    });
}

pub fn current_frame() -> u64 {
    with_rt(|rt| rt.frame)
}

/// 在册帧驱动数量（诊断 / 回归用：控件注销后应回落，不随重组增长）。
pub fn frame_driver_count() -> usize {
    with_rt(|rt| rt.frame_drivers.len())
}

/// 单调帧时钟（纳秒）— Compose `MonotonicFrameClock` 的 `with_frame_nanos` 时间戳。
pub fn frame_time_nanos() -> f64 {
    with_rt(|rt| rt.frame_time_nanos)
}

/// 帧时钟 + 当前组合作用域一次读出（动画采样每帧都要两者，合并省一次借用）。
pub(crate) fn frame_time_and_scope() -> (f64, Option<ScopeId>) {
    with_rt(|rt| (rt.frame_time_nanos, rt.current_scope_id()))
}

/// 上一帧的帧间隔（秒）。
pub fn frame_delta() -> f32 {
    with_rt(|rt| rt.frame_delta)
}

/// 作用域是否仍存活（动画注册表剪枝用：宿主作用域销毁后其动画不再续帧）。
pub fn scope_alive(sid: ScopeId) -> bool {
    with_rt(|rt| owner_alive_in(rt, sid))
}

/// 作用域所属的组合根（多窗口：动画注册表据此只给「有动画的窗口」续帧）。
pub fn scope_root(sid: ScopeId) -> Option<crate::layout::NodeRef> {
    with_rt(|rt| {
        let node = rt.scopes.get(sid.0 as usize)?.as_ref()?.node.clone()?;
        let mut cur = node;
        while let Some(p) = rt.node(cur.id()).parent_ref() {
            cur = p;
        }
        Some(cur.id())
    })
}

pub(crate) fn scope_window_token(sid: ScopeId) -> Option<u64> {
    let root = scope_root(sid)?;
    let key = with_rt(|rt| crate::layout::root_scope(rt, root));
    ROOT_WINDOW.with(|m| m.borrow().get(&key).copied())
}

fn owner_alive_in(rt: &RuntimeData, sid: ScopeId) -> bool {
    rt.scopes
        .get(sid.0 as usize)
        .and_then(|s| s.as_ref())
        .map(|s| !s.disposed)
        .unwrap_or(false)
}

/// `delay_frames(n)` — 挂起 n 帧（协程演示 / 动画等待用）。
pub async fn delay_frames(n: u64) {
    let start = current_frame();
    std::future::poll_fn(move |_| {
        if current_frame() >= start + n {
            std::task::Poll::Ready(())
        } else {
            // pending Future 不会自行唤醒；每次 poll 都需续帧，否则宿主进入 Wait 后停表。
            crate::animation::request_anim_frames();
            std::task::Poll::Pending
        }
    })
    .await;
}

// ══════════════════════════════ 协程执行器 ══════════════════════════════

/// 协程作用域标记 — 对齐 `CoroutineScope` 的 effect block 接收者。
#[derive(Clone, Copy, Debug)]
pub struct CoroutineScope;

impl CoroutineScope {
    /// 在作用域内启动协程（对齐 `CoroutineScope.launch`）。
    pub fn launch(self, future: impl std::future::Future<Output = ()> + 'static) -> TaskId {
        spawn_task(future)
    }
}

/// `remember_coroutine_scope()` — 返回绑定到当前组合作用域的协程作用域句柄。
///
/// 对齐 Compose：`remember { CoroutineScope(current_scope) }`；作用域销毁时任务自动取消。
pub fn remember_coroutine_scope() -> CoroutineScope {
    // 作用域身份由当前 Composer 承载，句柄本身零大小；任务取消由 spawn_task 的 owner 绑定。
    let _ = current_scope_id();
    CoroutineScope
}

/// 生成协程任务，返回句柄（可取消）。
pub fn spawn_task(future: impl std::future::Future<Output = ()> + 'static) -> TaskId {
    let owner = current_scope_id(); // 借用外取，避免与下面 with_rt 嵌套借用
    with_rt(|rt| {
        let id = TaskId(rt.tasks.len() as u32);
        rt.tasks.push(Some(TaskSlot {
            fut: Some(Box::pin(future)),
            owner,
            cancelled: false,
        }));
        id
    })
}

pub fn cancel_task(task: TaskId) {
    let future = with_rt(|rt| {
        let Some(slot) = rt.tasks.get_mut(task.0 as usize).and_then(|s| s.as_mut()) else {
            return None;
        };
        slot.cancelled = true;
        slot.fut.take()
    });
    drop(future);
}

fn task_is_active_in(rt: &RuntimeData, id: TaskId, owner: Option<ScopeId>) -> bool {
    let Some(slot) = rt.tasks.get(id.0 as usize).and_then(|s| s.as_ref()) else {
        return false;
    };
    !slot.cancelled && owner.is_none_or(|scope| owner_alive_in(rt, scope))
}

/// 单帧内任务推进的最大轮数（防止原地空转）。
const MAX_DRAIN_ROUNDS: usize = 8;

/// 推进全部就绪任务（每帧调用；await 点挂起的任务下帧再 poll）。
///
/// 不能无界 `loop`：Pending 任务会被放回 `rt.tasks`，下一轮又被取出来 poll，
/// 只要存在任一挂起任务就永不退出 —— 表现为单帧死循环、CPU 100%、首帧不呈现、
/// 事件循环被堵死（窗口空白且无响应）。
/// 这里改为「有进展才继续」的有限轮：本轮全是 Pending 就直接返回，下帧再 poll。
pub fn drain_tasks() {
    for _ in 0..MAX_DRAIN_ROUNDS {
        // take-put：poll 期间任务内部可能再 spawn / 读写状态
        let mut batch: Vec<(
            TaskId,
            std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>,
            Option<ScopeId>,
        )> = with_rt(|rt| {
            let mut out = Vec::new();
            for (i, slot) in rt.tasks.iter_mut().enumerate() {
                if let Some(s) = slot {
                    if !s.cancelled {
                        if let Some(f) = s.fut.take() {
                            out.push((TaskId(i as u32), f, s.owner));
                        }
                    }
                }
            }
            out
        });
        if batch.is_empty() {
            return;
        }
        let waker = main_waker();
        let mut cx = std::task::Context::from_waker(&waker);
        let mut leftovers = Vec::new();
        let mut progressed = false;
        for (id, mut f, owner) in batch.drain(..) {
            if !with_rt(|rt| task_is_active_in(rt, id, owner)) {
                drop(f);
                continue;
            }
            match std::future::Future::poll(f.as_mut(), &mut cx) {
                std::task::Poll::Ready(()) => {
                    with_rt(|rt| rt.tasks[id.0 as usize] = None);
                    progressed = true;
                }
                std::task::Poll::Pending => {
                    leftovers.push((id, f, owner));
                }
            }
        }
        for (id, f, owner) in leftovers {
            let keep = with_rt(|rt| task_is_active_in(rt, id, owner));
            if keep {
                with_rt(|rt| {
                    if let Some(slot) = rt.tasks.get_mut(id.0 as usize).and_then(|s| s.as_mut()) {
                        slot.fut = Some(f);
                    }
                });
            } else {
                // 取消可能发生在另一项任务的 poll 期间；此时 Future 已在本轮快照里。
                drop(f);
            }
        }
        if !progressed {
            return;
        }
    }
}

/// 任务 waker：外部执行器线程（tokio / async-std / 自管线程）唤醒 Future 时，
/// 经跨线程投递通道把「需要续帧」投回主线程，宿主随后 poll 任务。
///
/// 仅 Waker 本身用 `Arc`（标准库 `Wake` 要求）——节点/状态/作用域仍全部 arena 化，
/// 不共享；这里不引入任何 unsafe（替代原 noop waker 的 RawWaker 写法）。
struct MainWake;

impl std::task::Wake for MainWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        post_to_main(|| crate::animation::request_anim_frames());
    }
}

fn main_waker() -> std::task::Waker {
    std::task::Waker::from(Arc::new(MainWake))
}

// ══════════════════════════════ CompositionLocal ══════════════════════════════

/// 组合内隐式环境 — Compose `CompositionLocal<T>`。
pub struct CompositionLocal<T: 'static> {
    /// 默认值工厂（`composition_local_of`）；`None` 表示必须显式 provide。
    default_factory: Option<fn() -> T>,
}

/// `composition_local_of { default }` — 未 provide 时回退到默认值。
pub const fn composition_local_of<T: 'static + Clone>(default: fn() -> T) -> CompositionLocal<T> {
    CompositionLocal {
        default_factory: Some(default),
    }
}

/// `static_composition_local_of<T>()` — 必须显式 provide，否则 `current()` panic。
pub const fn static_composition_local_of<T: 'static + Clone>() -> CompositionLocal<T> {
    CompositionLocal::new()
}

impl<T: 'static> Default for CompositionLocal<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: 'static> CompositionLocal<T> {
    pub const fn new() -> Self {
        Self {
            default_factory: None,
        }
    }
}

impl<T: Clone + 'static> CompositionLocal<T> {
    /// 提供值并组合内容（Compose `LocalX provides value { .. }`）。
    pub fn provides(&self, value: T, content: impl Fn() + 'static) {
        emit_scope_impl(
            vec![(TypeId::of::<T>(), Box::new(value))],
            None,
            None,
            false,
            content,
        );
    }

    /// 同 [`Self::provides`]，但内容作用域直接挂到既有容器节点（省掉透传组节点）。
    ///
    /// 控件容器（按钮、卡片…）用它把前景色下发给 `content`，而不必再套一层作用域。
    pub fn provides_in(&self, node: crate::layout::NodeRef, value: T, content: impl Fn() + 'static) {
        emit_scope_impl(
            vec![(TypeId::of::<T>(), Box::new(value))],
            Some(node),
            None,
            false,
            content,
        );
    }

    /// 读取当前值（Compose `LocalX.current`）。
    pub fn current(&self) -> T {
        self.try_current()
            .or_else(|| self.default_factory.map(|f| f()))
            .unwrap_or_else(|| panic!("CompositionLocal not provided"))
    }

    /// 沿作用域栈查找；未提供时返回 `None`（用于有合理默认值的本地，如内容色）。
    pub fn try_current(&self) -> Option<T> {
        let tid = TypeId::of::<T>();
        with_rt(|rt| {
            for sid in rt.scope_frames_rev() {
                if let Some(s) = rt.scopes[sid.0 as usize].as_ref() {
                    if let Some(v) = s.locals.get(&tid) {
                        return Some(v.downcast_ref::<T>().unwrap().clone());
                    }
                }
            }
            None
        })
    }
}

/// 从指定作用域直接读取 CompositionLocal（布局期不在组合栈上时使用）。
pub(crate) fn scope_local<T: Clone + 'static>(sid: ScopeId) -> Option<T> {
    with_rt(|rt| scope_local_in(rt, sid))
}

/// 自定义 measure policy 执行期间可直接用 lease 版（park_runtime 已把真实 rt 放回）。
pub(crate) fn scope_local_leased<T: Clone + 'static>(sid: ScopeId) -> Option<T> {
    with_rt_lease(|rt| scope_local_in(rt, sid))
}

fn scope_local_in<T: Clone + 'static>(rt: &RuntimeData, sid: ScopeId) -> Option<T> {
    let tid = TypeId::of::<T>();
    let mut current = Some(sid);
    while let Some(id) = current {
        let scope = rt.scopes.get(id.0 as usize)?.as_ref()?;
        if let Some(value) = scope.locals.get(&tid) {
            return value.downcast_ref::<T>().cloned();
        }
        current = scope.parent_scope;
    }
    None
}

/// `CompositionLocalProvider` 的 provide 条目集合（对齐 Kotlin 的可变参数条目）。
///
/// Rust 无可变参数，改用链式 builder：
/// `CompositionLocalProvider(CompositionLocalEntries::new().provide(&LocalA, a).provide(&LocalB, b), || { .. })`。
pub struct CompositionLocalEntries {
    entries: Vec<(TypeId, Box<dyn Any>)>,
}

impl Default for CompositionLocalEntries {
    fn default() -> Self {
        Self::new()
    }
}

impl CompositionLocalEntries {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// 对齐 `local provides value`。
    pub fn provide<T: Clone + 'static>(mut self, local: &CompositionLocal<T>, value: T) -> Self {
        let _ = local;
        self.entries
            .push((TypeId::of::<T>(), Box::new(value) as Box<dyn Any>));
        self
    }
}

/// `CompositionLocalProvider(entries) { content }` — 在一个作用域中提供多组 local。
///
/// 与逐个 `provides` 相比，多组值落在同一个作用域：更贴近 Compose 的组语义，
/// 且所有值的生命周期/失效都由该作用域统一管理。
pub fn CompositionLocalProvider(entries: CompositionLocalEntries, content: impl Fn() + 'static) {
    emit_scope_impl(entries.entries, None, None, false, content);
}

// ══════════════════════════════ Effects ══════════════════════════════

/// `SideEffect { block }` — 组合期间立即执行（保留兼容旧调用）。
pub fn side_effect(_c: &mut Composer, block: impl FnOnce()) {
    block();
}

/// `SideEffect { ... }` — Jetpack Compose 语义：每次**成功重组后**执行副作用。
///
/// 与旧 `side_effect` 不同：block 在 content() 完成、作用域栈复原之后才执行，
/// 由 `Recomposer::recompose_pending` 在每轮 run_scope 之后 drain；未执行的副作用
/// 随作用域销毁丢弃（组合取消不执行副作用）。
pub fn SideEffect(block: impl FnOnce() + 'static) {
    let sid = current_scope_id().expect("SideEffect outside composition scope");
    with_rt(|rt| rt.post_recompose.push((sid, Box::new(block))));
}

/// drain 本轮所有 post-recompose 副作用（借用外执行，允许回调重入 runtime）。
pub(crate) fn drain_post_recompose() {
    let effects: Vec<(ScopeId, Box<dyn FnOnce()>)> =
        with_rt(|rt| std::mem::take(&mut rt.post_recompose));
    for (owner, f) in effects {
        // 双重保险：执行前再确认作用域仍存活（drain 期间可能被前一个 effect 销毁）。
        let alive = with_rt(|rt| {
            rt.scopes
                .get(owner.0 as usize)
                .and_then(|o| o.as_ref())
                .map(|s| !s.disposed)
                .unwrap_or(false)
        });
        if alive {
            f();
        }
    }
}

struct FlowCalculator<T> {
    calc: Box<dyn FnMut() -> T>,
}

impl<T> PartialEq for FlowCalculator<T> {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

struct FlowCalculatorGuard<T: 'static> {
    latest: MutableState<FlowCalculator<T>>,
    calc: Option<Box<dyn FnMut() -> T>>,
}

impl<T: 'static> Drop for FlowCalculatorGuard<T> {
    fn drop(&mut self) {
        if let Some(calc) = self.calc.take() {
            let key = self.latest.id.0 as usize;
            with_rt(|rt| {
                let value = rt.states[key]
                    .value
                    .downcast_mut::<FlowCalculator<T>>()
                    .unwrap();
                value.calc = calc;
            });
        }
    }
}

fn evaluate_flow<T: 'static>(latest: MutableState<FlowCalculator<T>>) -> T {
    let key = latest.id.0 as usize;
    let calc = with_rt(|rt| {
        let value = rt.states[key]
            .value
            .downcast_mut::<FlowCalculator<T>>()
            .unwrap();
        std::mem::replace(&mut value.calc, Box::new(|| unreachable!()))
    });
    let mut guard = FlowCalculatorGuard {
        latest,
        calc: Some(calc),
    };
    (guard.calc.as_mut().unwrap())()
}

/// `snapshot_flow { calc }` — 对齐 Compose `snapshot_flow`：把快照中读取的状态
/// 转换为「值变化才发射」的派生值。本工程无 Kotlin Flow，返回承载最新值的 `State<T>`，
/// 读取它即可获得流的最新发射（eq 去重由 `derived_state_of` 保证）。
pub fn snapshot_flow<T: Clone + PartialEq + 'static>(
    calc: impl FnMut() -> T + 'static,
) -> MutableState<T> {
    // 首次 init 消费新计算器；后续重组 init 不执行，改为原位更新同一 remembered 槽。
    let pending = RefCell::new(Some(calc));
    let latest = remember(|| {
        mutable_state_of(FlowCalculator {
            calc: Box::new(pending.borrow_mut().take().unwrap()),
        })
    });
    if let Some(calc) = pending.into_inner() {
        latest.peek_mut(|slot| slot.calc = Box::new(calc));
    }
    remember(move || derived_state_of(move || evaluate_flow(latest)))
}

/// `produced_state(initial) { producer }` — 对齐 Compose `produce_state`：
/// 在组合作用域内启动协程，协程向返回的 State 写入结果；key 变化时取消旧生产者。
pub fn produced_state<T, F>(
    initial: T,
    key: u64,
    producer: impl Fn(MutableState<T>) -> F + 'static,
) -> MutableState<T>
where
    T: Clone + PartialEq + 'static,
    F: std::future::Future<Output = ()> + 'static,
{
    let state = remember(|| mutable_state_of(initial));
    launched_effect(key, move |_| producer(state));
    state
}

/// `remember_updated_state(value)` — 记住最新值但不建立依赖（对齐 Compose）。
/// 常用于 LaunchedEffect 中读取最新 lambda/值而不重启协程。
pub fn remember_updated_state<T: Clone + PartialEq + 'static>(value: T) -> MutableState<T> {
    let state = remember(|| mutable_state_of(value.clone()));
    state.set(value);
    state
}

/// `LaunchedEffect(key) { block }` — key 变化时取消旧协程、启动新协程。
///
/// block 是工厂而不是已构造的 Future：相同 key 的重组不会调用它，避免无关的
/// Future 构造副作用；这与 Compose 在 effect 启动时才进入协程体的时机一致。
pub fn launched_effect<F>(key: u64, block: impl FnOnce(CoroutineScope) -> F + 'static)
where
    F: std::future::Future<Output = ()> + 'static,
{
    let sid = current_scope_id().expect("launched_effect outside scope");
    let cursor = alloc_slot(sid);
    let existing: Option<(u64, TaskId)> = with_rt(|rt| {
        rt.scopes[sid.0 as usize]
            .as_ref()
            .unwrap()
            .slots
            .get_data(cursor)
            .and_then(|b| b.downcast_ref::<(u64, TaskId)>())
            .copied()
    });
    if existing.is_some_and(|(k, _)| k == key) {
        return;
    }
    if let Some((_, old)) = existing {
        let old_future = with_rt(|rt| {
            let slot = rt.tasks.get_mut(old.0 as usize).and_then(|t| t.as_mut())?;
            slot.cancelled = true;
            slot.fut.take()
        });
        // 旧 Future 的 Drop 可能读写状态，必须在 RuntimeData 借用外执行。
        drop(old_future);
    }
    if !scope_alive(sid) {
        return;
    }
    // 工厂与 Future 构造都可能再入 runtime；此处不能持有运行时借用。
    let future = Box::pin(block(CoroutineScope));
    if !scope_alive(sid) {
        drop(future);
        return;
    }
    with_rt(|rt| {
        let task_id = TaskId(rt.tasks.len() as u32);
        rt.tasks.push(Some(TaskSlot {
            fut: Some(future),
            owner: Some(sid),
            cancelled: false,
        }));
        rt.scopes[sid.0 as usize]
            .as_mut()
            .unwrap()
            .slots
            .set_data(cursor, Box::new((key, task_id)));
    });
}

/// `LaunchedEffect(key) { block }` — Compose 风格入口，语义同 [`launched_effect`]。
pub fn LaunchedEffect<F>(key: u64, block: impl FnOnce(CoroutineScope) -> F + 'static)
where
    F: std::future::Future<Output = ()> + 'static,
{
    launched_effect(key, block);
}

struct DisposableEffectSlot {
    key: u64,
    active: bool,
    cleanup: Option<Box<dyn FnMut()>>,
}

fn take_effect_cleanups(scope: &mut ScopeData, forgotten_only: bool) -> Vec<Box<dyn FnMut()>> {
    let mut cleanups = Vec::new();
    for index in 0..scope.slots.data_len() {
        if forgotten_only && scope.composer.touched_slots.contains(&index) {
            continue;
        }
        let Some(slot) = scope
            .slots
            .get_data_mut(index)
            .and_then(|value| value.downcast_mut::<DisposableEffectSlot>())
        else {
            continue;
        };
        if slot.active {
            slot.active = false;
            if let Some(cleanup) = slot.cleanup.take() {
                cleanups.push(cleanup);
            }
        }
    }
    cleanups
}

/// `DisposableEffect(key)` — 返回守卫，`guard.on_dispose(f)` 注册清理函数；
/// key 变化 / 作用域销毁时执行。
pub fn disposable_effect(key: u64) -> DisposableEffectGuard {
    let sid = current_scope_id().expect("disposable_effect outside scope");
    let cursor = alloc_slot(sid);
    with_rt(|rt| {
        let reuse = rt.scopes[sid.0 as usize]
            .as_ref()
            .unwrap()
            .slots
            .get_data(cursor)
            .and_then(|value| value.downcast_ref::<DisposableEffectSlot>())
            .is_some_and(|slot| slot.active && slot.key == key);
        if reuse {return DisposableEffectGuard {
                sid, cursor, fresh: false};
        }
        let s = rt.scopes[sid.0 as usize].as_mut().unwrap();
        let old_cleanup = s
            .slots
            .get_data_mut(cursor)
            .and_then(|value| value.downcast_mut::<DisposableEffectSlot>())
            .and_then(|slot| {
                if slot.active {
                    slot.active = false;
                    slot.cleanup.take()
                } else {
                    None
                }
            });
        if let Some(cleanup) = old_cleanup {
            rt.disposal_queue.push(cleanup);
        }
        s.slots.set_data(
            cursor,
            Box::new(DisposableEffectSlot {
                key,
                active: true,
                cleanup: None,
            }),
        );
        DisposableEffectGuard {
            sid,
            cursor,
            fresh: true,
        }
    })
}

/// DisposableEffect 守卫。
pub struct DisposableEffectGuard {
    sid: ScopeId,
    cursor: usize,
    fresh: bool,
}

impl DisposableEffectGuard {
    /// 本次重组是否「新建」了该 effect（key 变化 / 首次）。
    ///
    /// 需要「只在 key 变化时做一次」的副作用（如开一个模态窗口）用此判据：
    /// key 未变时 `on_dispose` 是 no-op，副作用若照常执行就会重复登记资源。
    pub fn is_fresh(&self) -> bool {
        self.fresh
    }

    pub fn on_dispose(&self, cleanup: impl FnMut() + 'static) {
        if !self.fresh {
            return;
        }
        with_rt(|rt| {
            if let Some(slot) = rt.scopes[self.sid.0 as usize]
                .as_mut()
                .unwrap()
                .slots
                .get_data_mut(self.cursor)
                .and_then(|value| value.downcast_mut::<DisposableEffectSlot>())
            {
                slot.cleanup = Some(Box::new(cleanup));
            }
        });
    }
}

/// `DisposableEffect(key) { guard -> .. }` — Compose 风格入口，语义同 [`disposable_effect`]。
///
/// Compose 的 effect 闭包直接返回 cleanup；这里通过守卫的 `on_dispose` 注册，
/// 以便 cleanup 在 key 变化与作用域销毁时都能由运行时统一执行。
pub fn DisposableEffect(key: u64, effect: impl FnOnce(&DisposableEffectGuard)) {
    let guard = disposable_effect(key);
    effect(&guard);
}

// ══════════════════════════════ Composition ══════════════════════════════

/// 组合 — 内容函数 → 节点树的运行容器。
pub struct Composition {
    root_scope: ScopeId,
    root_node: NodeRef,
}

impl Composition {
    /// 创建组合，内容发射到 `root_node`。
    pub fn new(root_node: NodeRef) -> Self {
        let root_scope = with_rt(|rt| {
            let sid = ScopeId(rt.scopes.len() as u32);
            rt.scopes.push(Some(ScopeData {
                node: Some(root_node.clone()),
                slots: SlotTable::new(),
                child_scopes: Vec::new(),
                group_path: None,
                composer: ComposerState::default(),
                content: None,
                parent_scope: None,
                // 根作用域默认 provide Density（对齐 Compose Android 根注入 LocalDensity）。
                locals: {
                    let mut m = HashMap::new();
                    m.insert(
                        std::any::TypeId::of::<crate::foundation::Density>(),
                        Box::new(crate::foundation::Density::default()) as Box<dyn std::any::Any>,
                    );
                    m.insert(
                        std::any::TypeId::of::<crate::foundation::LayoutDirection>(),
                        Box::new(crate::foundation::LayoutDirection::Ltr) as Box<dyn std::any::Any>,
                    );
                    m.insert(
                        std::any::TypeId::of::<crate::foundation::WindowInsets>(),
                        Box::new(crate::foundation::WindowInsets::none()) as Box<dyn std::any::Any>,
                    );
                    m
                },
                disposed: false,
            }));
            rt.node_mut(root_node.clone()).borrow_mut().owner_scope = Some(sid);
            crate::layout::adopt_viewport_key(root_node.clone(), sid);
            if !rt.root_nodes.contains(&root_node.clone()) {
                rt.root_nodes.push(root_node.clone());
            }
            sid
        });
        Self {
            root_scope,
            root_node: root_node.clone(),
        }
    }

    /// 在首次组合前给根作用域注入 CompositionLocal 值（多窗口宿主注入 WindowInsets 用）。
    pub fn provide_root_local<T: Clone + 'static>(&self, value: T) {
        with_rt(|rt| {
            rt.scopes[self.root_scope.0 as usize]
                .as_mut()
                .unwrap()
                .locals
                .insert(TypeId::of::<T>(), Box::new(value));
        });
    }

    /// `set_content { content }` — 首次组合。
    pub fn set_content(&self, content: impl Fn() + 'static) {
        with_rt(|rt| {
            rt.scopes[self.root_scope.0 as usize]
                .as_mut()
                .unwrap()
                .content = Some(Box::new(content));
        });
        run_scope(self.root_scope);
        Recomposer::recompose_pending();
        // 首次组合也可能注册 SideEffect（recompose_pending 无 pending 时不会 drain）。
        drain_post_recompose();
    }

    pub fn root_node(&self) -> NodeRef {
        self.root_node.clone()
    }

    /// 销毁组合（关闭窗口时调用）：回收根作用域及其后代、释放根节点、清掉该根的
    /// 视口与布局约束记录，并做一次节点 GC。
    ///
    /// 不做这一步的后果：根节点仍被 `root_nodes` 保活、动画/帧驱动/协程继续挂在已关闭
    /// 窗口的作用域上（窗口关了还在跑），且下次 `add_node` 也无法复用这些槽位。
    pub fn dispose(&self) {
        let root = self.root_node.clone();
        with_rt(|rt| {
            dispose_scope_rt(rt, self.root_scope);
            rt.root_nodes.retain(|n| *n != root);
            rt.last_constraints.remove(&self.root_scope);
            // 根节点无父节点 ⇒ 可达性 GC 会把它当「独立根」永远保活，必须显式释放。
            crate::layout::release_node(rt, root.clone());
            rt.node_gc_pending = true;
        });
        drain_disposal_queue();
        crate::layout::clear_viewport(root.clone());
        collect_node_garbage();
    }
}

/// derived_state_of — 派生状态：任一来源变化时重算并失效下游读者。
pub fn derived_state_of<T: Clone + PartialEq + 'static>(
    mut calc: impl FnMut() -> T + 'static,
) -> MutableState<T> {
    let owner = current_scope_id();
    let oid = with_rt(|rt| {
        let oid = rt.observers.len() as u64;
        rt.observers.push(None);
        oid
    });
    // 首算：读注册到 Observer 上下文（建立依赖）
    with_rt(|rt| rt.read_stack.push(ReadCtx::Observer(oid)));
    let first = (&mut calc)();
    with_rt(|rt| rt.read_stack.pop());
    let out = mutable_state_of(first);
    // 注册持久观察者（借用外运行，内部可再入 runtime）
    with_rt(|rt| {
        rt.observers[oid as usize] = Some(ObserverSlot {
            f: Box::new(move || {
                let v = calc();
                out.set(v);
            }),
            owner,
        });
    });
    out
}

/// `derived_state_from(source) { value -> .. }` — 从单个只读状态构造派生状态。
///
/// 是 [`derived_state_of`] 的便捷形式：源状态的读取由本函数完成并注册依赖，
/// `calculate` 只负责纯变换，避免调用方手写捕获。
pub fn derived_state_from<S, T, R>(
    source: S,
    calculate: impl Fn(T) -> R + 'static,
) -> MutableState<R>
where
    S: StateRead<T> + 'static,
    T: 'static,
    R: Clone + PartialEq + 'static,
{
    derived_state_of(move || {
        let value = source.read_state();
        calculate(value)
    })
}

// ══════════════════════════════ Snapshot 门面 ══════════════════════════════

/// `Snapshot` — Compose `Snapshot` 全局门面，句柄即 snapshot.rs 的 `SnapshotId`。
pub type Snapshot = crate::snapshot::SnapshotId;

impl Snapshot {
    /// `Snapshot {}` — 创建只读快照。
    pub fn create() -> Self {
        crate::snapshot::take_snapshot()
    }
    /// `MutableSnapshot()` — 创建可写快照。
    pub fn create_mutable() -> Self {
        crate::snapshot::mutable_snapshot()
    }
    /// 在快照中执行闭包（只读）。
    pub fn run<R>(f: impl FnOnce() -> R) -> (Self, R) {
        crate::snapshot::snapshot(f)
    }
    /// 在可写快照中执行闭包。
    pub fn run_mutable<R>(f: impl FnOnce() -> R) -> (Self, R) {
        crate::snapshot::with_mutable_snapshot(f)
    }
    /// 提交快照写入（Compose `MutableSnapshot.apply()`）。
    /// 回调接收 `(StateId, 新值)`，由调用方决定如何写回运行时状态。
    pub fn apply<F>(self, commit: F)
    where
        F: FnMut(u32, Box<dyn std::any::Any>),
    {
        crate::snapshot::apply_with(self, commit)
    }
    /// 丢弃快照（Compose `Snapshot.dispose()`）。
    pub fn dispose(self) {
        crate::snapshot::discard(self)
    }
    /// 进入快照上下文执行闭包。
    pub fn enter<R>(self, f: impl FnOnce() -> R) -> R {
        crate::snapshot::enter_snapshot(self, f)
    }
}
