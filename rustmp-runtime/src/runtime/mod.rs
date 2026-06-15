//! 宏层运行时 ABI：Composer / Changed / 调用点身份 / restart group / 定向重组。
//!
//! 当前唯一 thread_local 是基础设施 `RUNTIME`，承载组合上下文与各扩展槽；
//! 组合函数的所有调用方都不再传递 `composer` 参数，宏自动注入。
//! 多窗口状态仍按 WindowId 隔离。

use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;

pub mod applier;
pub mod clipboard_bridge;
pub mod coroutines;
pub mod collections;
pub mod derived;
pub mod extensions;
pub mod interaction;
#[cfg(feature = "macros")]
pub mod keys;
pub mod image_cache;
pub mod produce_state;
pub mod text_metrics;
pub mod slot_table;
pub mod snapshots;

pub use extensions::{extension, extension_with};
pub use image_cache::{dropImage, nextImageId, submitDecoded, takeChanges, DecodedBitmap};
pub use interaction::{
    beginWindow as beginInteractionWindow, containsHit, dispatchHover, dispatchKey as dispatchInteractionKey,
    dispatchPointer, dispatchWheel, hasPointerCapture, hitTest as hitInteraction,
    registerHit as registerInteractionHit, registerKey as registerInteractionKey, HitRegion,
    InteractionKey, KeyHandler, PointerInputEvent, PointerPhase, PointerRegion, WheelRegion,
};

/// RGBA 颜色，分量范围 0.0..=1.0。
pub type Color = [f32; 4];

/// 平台无关的绘制命令；desktop 渲染层把它翻译成 valo DisplayList。
#[derive(Clone, Debug, PartialEq)]
pub enum DrawCmd {
    Rect { x: f32, y: f32, width: f32, height: f32, color: Color },
    RRect { x: f32, y: f32, width: f32, height: f32, radius: f32, color: Color },
    /// 折线 / 填充路径：`points` 为折线顶点，`closed` 时首尾相连。
    /// `fill` 与 `stroke` 可同时给出（先填充再描边）。
    Path {
        points: Vec<(f32, f32)>,
        closed: bool,
        fill: Option<Color>,
        stroke: Option<Color>,
        strokeWidth: f32,
    },
    Text { x: f32, y: f32, text: String, size: f32, color: Color },
    /// 位图帧：`image_id` 由 [`image_cache::nextImageId`] 分配，desktop 渲染层据此查纹理表绘制。
    Image { x: f32, y: f32, width: f32, height: f32, image_id: u64 },
    /// 裁剪矩形：其后命令限制在该区域内，直到配对的 `RestoreClip`。
    ClipRect { x: f32, y: f32, width: f32, height: f32 },
    /// 结束最近一层 `ClipRect`。
    RestoreClip,
    /// 液态玻璃面板：圆角裁剪 + backdrop blur + tint/双层高光/轮廓。
    GlassPanel {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        tint: Color,
        blur: f32,
        highlight: Color,
        outline: Color,
        line: f32,
    },
}

/// 绘制变换：施加到 [`DrawCmd`] 的透明度 + 平移 + 缩放（对齐参考 `graphics_layer` 的转场几何）。
///
/// 点 `(x, y)` 以 `(cx, cy)` 为缩放基准点（pivot），先缩放再平移：
/// `x' = (x - cx) * scale + cx + tx`，`y` 同理。`alpha` 乘到颜色分量 `color[3]`。
/// 默认构造为恒等（`alpha=1 / scale=1 / tx=ty=0`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawTransform {
    /// 透明度乘子（0.0..=1.0），乘到绘制颜色的 alpha 分量。
    pub alpha: f32,
    /// 平移 X。
    pub tx: f32,
    /// 平移 Y。
    pub ty: f32,
    /// 缩放因子（围绕 `cx/cy`）。
    pub scale: f32,
    /// 缩放基准点 X（绝对坐标）。
    pub cx: f32,
    /// 缩放基准点 Y（绝对坐标）。
    pub cy: f32,
}

impl Default for DrawTransform {
    fn default() -> Self {
        Self { alpha: 1.0, tx: 0.0, ty: 0.0, scale: 1.0, cx: 0.0, cy: 0.0 }
    }
}

impl DrawTransform {
    /// 恒等变换。
    pub const IDENTITY: Self =
        Self { alpha: 1.0, tx: 0.0, ty: 0.0, scale: 1.0, cx: 0.0, cy: 0.0 };

    /// 由转场四要素 + pivot 构造。
    pub fn new(alpha: f32, tx: f32, ty: f32, scale: f32, cx: f32, cy: f32) -> Self {
        Self { alpha, tx, ty, scale, cx, cy }
    }

    /// 是否为恒等（`cx/cy` 在恒等下无影响）。
    pub fn is_identity(&self) -> bool {
        self.alpha == 1.0 && self.scale == 1.0 && self.tx == 0.0 && self.ty == 0.0
    }

    /// 与父级变换合成，得到「先施加本变换、再施加父级」的等效单变换。
    ///
    /// 合成后保留本变换（内层）的 pivot，折算出等效缩放 `S = self.scale * parent.scale`
    /// 与等效平移 `T`，使 `apply(composed, p) == apply(parent, apply(self, p))`；
    /// alpha 相乘。栈空时父级取恒等，返回自身。
    pub fn composed(&self, parent: &DrawTransform) -> DrawTransform {
        if parent.is_identity() {
            return *self;
        }
        if self.is_identity() {
            return *parent;
        }
        let scale = self.scale * parent.scale;
        let tx = (self.cx + self.tx - parent.cx) * parent.scale + parent.cx + parent.tx - self.cx;
        let ty = (self.cy + self.ty - parent.cy) * parent.scale + parent.cy + parent.ty - self.cy;
        DrawTransform {
            alpha: self.alpha * parent.alpha,
            tx,
            ty,
            scale,
            cx: self.cx,
            cy: self.cy,
        }
    }
}

/// 线性布局主轴方向（Column 为 Vertical，Row 为 Horizontal）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutAxis {
    Vertical,
    Horizontal,
}

/// 线性布局游标：记录当前主轴已用偏移与子项间隔，供声明式 `Column`/`Row` 依次摆放子项。
///
/// 两种工作模式：
/// - 顺序模式（`new`）：`layoutPlace` 按 `main += size + gap` 依次推进，适合固定尺寸子项。
/// - 预求解模式（`with_placements`）：容器先用 `Arrangement`/`weight` 求出每个子项的
///   `(主轴起点, 主轴尺寸)`，`layoutPlace` 按声明顺序逐个领取，支持 Center/End/SpaceBetween
///   等整行排列与弹性权重分配。
#[derive(Clone, Debug)]
pub struct LayoutCursor {
    pub axis: LayoutAxis,
    /// 主轴上下一个子项的起始偏移（相对容器左上）。
    pub main: f32,
    /// 子项之间的间隔。
    pub gap: f32,
    /// 预求解的 `(主轴起点, 主轴尺寸)` 列表；非空时 `layoutPlace` 按索引领取。
    pub placements: Vec<(f32, f32)>,
    /// 下一次 `layoutPlace` 在 `placements` 中的索引。
    pub index: usize,
}

impl LayoutCursor {
    pub fn new(axis: LayoutAxis, gap: f32) -> Self {
        Self { axis, main: 0.0, gap, placements: Vec::new(), index: 0 }
    }

    pub fn with_placements(axis: LayoutAxis, placements: Vec<(f32, f32)>) -> Self {
        Self { axis, main: 0.0, gap: 0.0, placements, index: 0 }
    }
}

/// 全局玻璃策略：开启时把「面板类」矩形统一升级为 [`DrawCmd::GlassPanel`]。
///
/// 对齐 compose-rs 的 `GlassOrBg`：所有控件共享一个入口，宿主只需切换
/// [`liquidGlassState`] 即可让停靠区、外壳、Ribbon、图表面板等一起变玻璃。
/// 细线、状态点、阴影、壁纸光斑与透明叠层保持原样，避免误伤。
fn glassify(command: DrawCmd) -> DrawCmd {
    let (x, y, width, height, radius, color) = match command {
        DrawCmd::Rect { x, y, width, height, color } => (x, y, width, height, 0.0, color),
        DrawCmd::RRect { x, y, width, height, radius, color } => (x, y, width, height, radius, color),
        other => return other,
    };
    // 背景铺底与细装饰不走玻璃：否则会把整窗背景也卷进 backdrop。
    let background = x <= 0.0 && y <= 0.0 && width >= 600.0 && height >= 400.0;
    let surface = width >= 8.0 && height >= 8.0 && width * height >= 160.0 && color[3] > 0.85;
    if background || !surface {
        return if radius > 0.0 {
            DrawCmd::RRect { x, y, width, height, radius, color }
        } else {
            DrawCmd::Rect { x, y, width, height, color }
        };
    }
    let luminance = 0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2];
    let dark = luminance < 0.5;
    DrawCmd::GlassPanel {
        x,
        y,
        width,
        height,
        radius: radius.clamp(0.0, 18.0),
        // 暗色下 tint 必须足够不透明：半透明暗玻璃叠在亮色 backdrop 上会整体泛白，
        // 让"暗色控件"看起来仍是浅色。0.85 兼顾毛玻璃质感与暗色一致性。
        tint: [color[0], color[1], color[2], if dark { 0.85 } else { 0.34 }],
        blur: 16.0,
        highlight: [1.0, 1.0, 1.0, if dark { 0.16 } else { 0.90 }],
        outline: [1.0, 1.0, 1.0, if dark { 0.14 } else { 0.75 }],
        line: 1.2,
    }
}

/// 把一个 [`DrawTransform`] 施加到 [`DrawCmd`]（恒等则原样返回）。
///
/// 已知限制：`Image` 变体只做平移/缩放、不乘 `alpha`——`DrawCmd::Image` 无 alpha 字段，
/// 贸然加字段会波及视频渲染层，故含位图的场景转场仅平移/缩放不淡出。
fn apply_transform(command: DrawCmd, t: &DrawTransform) -> DrawCmd {
    if t.is_identity() {
        return command;
    }
    let map_x = |x: f32| (x - t.cx) * t.scale + t.cx + t.tx;
    let map_y = |y: f32| (y - t.cy) * t.scale + t.cy + t.ty;
    match command {
        DrawCmd::Rect { x, y, width, height, mut color } => {
            color[3] *= t.alpha;
            DrawCmd::Rect {
                x: map_x(x),
                y: map_y(y),
                width: width * t.scale,
                height: height * t.scale,
                color,
            }
        }
        DrawCmd::RRect { x, y, width, height, radius, mut color } => {
            color[3] *= t.alpha;
            DrawCmd::RRect {
                x: map_x(x),
                y: map_y(y),
                width: width * t.scale,
                height: height * t.scale,
                radius: radius * t.scale,
                color,
            }
        }
        DrawCmd::Path { points, closed, fill, stroke, strokeWidth } => DrawCmd::Path {
            points: points.into_iter().map(|(x, y)| (map_x(x), map_y(y))).collect(),
            closed,
            fill: fill.map(|mut c| { c[3] *= t.alpha; c }),
            stroke: stroke.map(|mut c| { c[3] *= t.alpha; c }),
            strokeWidth: strokeWidth * t.scale,
        },
        DrawCmd::Text { x, y, text, size, mut color } => {
            color[3] *= t.alpha;
            DrawCmd::Text { x: map_x(x), y: map_y(y), text, size: size * t.scale, color }
        }
        DrawCmd::Image { x, y, width, height, image_id } => DrawCmd::Image {
            x: map_x(x),
            y: map_y(y),
            width: width * t.scale,
            height: height * t.scale,
            image_id,
        },
        DrawCmd::ClipRect { x, y, width, height } => DrawCmd::ClipRect {
            x: map_x(x),
            y: map_y(y),
            width: width * t.scale,
            height: height * t.scale,
        },
        DrawCmd::RestoreClip => DrawCmd::RestoreClip,
        DrawCmd::GlassPanel { x, y, width, height, radius, mut tint, blur, mut highlight, mut outline, line } => {
            tint[3] *= t.alpha;
            highlight[3] *= t.alpha;
            outline[3] *= t.alpha;
            DrawCmd::GlassPanel {
                x: map_x(x),
                y: map_y(y),
                width: width * t.scale,
                height: height * t.scale,
                radius: radius * t.scale,
                tint,
                blur: blur * t.scale,
                highlight,
                outline,
                line: line * t.scale,
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changed(pub u32);

impl Changed {
    pub const NONE: Self = Changed(0);
    pub const UNKNOWN: Self = Changed(u32::MAX);
    pub fn of<T>(_args: T) -> Self { Self::UNKNOWN }
    pub fn fromBits(bits: u32) -> Self { Self(bits) }
    pub fn bits(self) -> u32 { self.0 }
    pub fn isChanged(self) -> bool { self.0 != 0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RestartGroupId {
    window: WindowId,
    scope: u32,
    key: u64,
}

impl RestartGroupId {
    pub fn window(&self) -> WindowId { self.window }
    pub fn scope(&self) -> u32 { self.scope }
    pub fn key(&self) -> u64 { self.key }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(u32);

impl NodeId {
    pub fn raw(self) -> u32 { self.0 }
}

/// 任务句柄：对应 Kotlin 的 coroutine Job，用于 `LaunchedEffect` 的取消语义。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TaskId(pub u32);

impl TaskId {
    pub fn raw(self) -> u32 { self.0 }
}

#[derive(Debug, PartialEq, Eq, Hash)]
pub struct MutableState<T> {
    pub(crate) raw: u32,
    marker: PhantomData<T>,
}

impl<T> Clone for MutableState<T> { fn clone(&self) -> Self { *self } }
impl<T> Copy for MutableState<T> {}

impl<T> MutableState<T> {
    pub(crate) fn from_raw(raw: u32) -> Self { Self { raw, marker: PhantomData } }
    pub fn raw(self) -> u32 { self.raw }
}

#[derive(Debug, PartialEq, Eq, Hash)]
pub struct CompositionLocal<T> {
    raw: u32,
    marker: PhantomData<T>,
}

impl<T> Clone for CompositionLocal<T> { fn clone(&self) -> Self { *self } }
impl<T> Copy for CompositionLocal<T> {}

impl<T> CompositionLocal<T> {
    fn from_raw(raw: u32) -> Self { Self { raw, marker: PhantomData } }
    pub fn raw(self) -> u32 { self.raw }
}

pub trait Stable: Clone + PartialEq + 'static {}
impl Stable for bool {}
impl Stable for char {}
impl Stable for i8 {}
impl Stable for i16 {}
impl Stable for i32 {}
impl Stable for i64 {}
impl Stable for i128 {}
impl Stable for isize {}
impl Stable for u8 {}
impl Stable for u16 {}
impl Stable for u32 {}
impl Stable for u64 {}
impl Stable for u128 {}
impl Stable for usize {}
impl Stable for f32 {}
impl Stable for f64 {}
impl Stable for &'static str {}
impl Stable for String {}

pub(crate) struct SlotValue {
    value: Box<dyn Any>,
    clone_fn: fn(&dyn Any) -> Box<dyn Any>,
}

impl SlotValue {
    fn new<T: Clone + 'static>(value: T) -> Self {
        Self {
            value: Box::new(value),
            clone_fn: |any| Box::new(any.downcast_ref::<T>().expect("slot type").clone()),
        }
    }
    fn get<T: 'static>(&self) -> Option<&T> { self.value.downcast_ref::<T>() }
    fn cloned(&self) -> Self {
        Self { value: (self.clone_fn)(&*self.value), clone_fn: self.clone_fn }
    }
}

impl Clone for SlotValue {
    fn clone(&self) -> Self { self.cloned() }
}

#[derive(Clone, Default)]
pub(crate) struct GroupCapture {
    nodes: Vec<NodeId>,
    draws: Vec<std::rc::Rc<DrawCmd>>,
    slots: Vec<(usize, SlotValue)>,
    pub(crate) reads: Vec<u32>,
    /// 控件自登记的交互（命中区 / 键盘处理器 / 指针拖动区）：随组重放，被跳过的组仍保留交互。
    hits: Vec<interaction::HitRegion>,
    keys: Vec<interaction::KeyHandler>,
    pointers: Vec<interaction::PointerRegion>,
    wheels: Vec<interaction::WheelRegion>,
}

#[derive(Clone, Default)]
pub(crate) struct GroupState {
    executed: bool,
    invalid: bool,
    parent: Option<RestartGroupId>,
    capture: Option<GroupCapture>,
}

#[derive(Clone)]
pub(crate) struct SlotEntry {
    value: SlotValue,
    keys: Option<u64>,
}

#[derive(Default)]
pub(crate)   struct WindowState {
    next_scope: u32,
    root_nodes: Vec<NodeId>,
    /// 绘制命令缓冲：Rc 共享，组合 / 捕获 / 重放零深拷贝（90fps 动画页的关键优化）。
    draw_commands: Vec<std::rc::Rc<DrawCmd>>,
    /// 绘制变换栈：`Composer::withTransform` 进出栈，`draw()` 按栈顶施加。
    /// 栈空视为恒等；进栈时已与父级合成为绝对变换。
    transform_stack: Vec<DrawTransform>,
    /// 声明式布局的累积偏移：`Column`/`Row` 等通过 `withLayoutOffset` 进出栈，
    /// 同时作用于 `draw()` 与所有 `register*`（命中区与绘制保持同位）。
    layout_offset: (f32, f32),
    layout_offset_stack: Vec<(f32, f32)>,
    next_node: u32,
    node_labels: HashMap<NodeId, &'static str>,
    slots: HashMap<u32, Vec<SlotEntry>>,
    slot_cursors: HashMap<u32, usize>,
    arg_snapshots: HashMap<(u32, u64, usize), Box<dyn Any>>,
    restart_groups: HashMap<RestartGroupId, GroupState>,
    /// 每个 provider 调用点 `(window, local.raw, site)` 最近一次被 provide 的值。
    /// 必须带窗口：多个窗口会复用同一 Provider 调用点，缺 window 会跨窗覆盖主题等值。
    provided_locals: HashMap<(WindowId, u32, u64), SlotValue>,
}

impl WindowState {
    fn fresh() -> Self { Self { next_scope: 1, ..Self::default() } }
}

#[derive(Default)]
pub(crate) struct RuntimeData {
    pub(crate) windows: HashMap<WindowId, WindowState>,
    pub(crate) next_window: u32,
    pub(crate) next_state: u32,
    pub(crate) states: Vec<Box<dyn Any>>,
    pub(crate) state_versions: HashMap<u32, u64>,
    pub(crate) state_readers: HashMap<u32, HashSet<RestartGroupId>>,
    pub(crate) next_local: u32,
    pub(crate) local_defaults: Vec<SlotValue>,
    /// 静态 CompositionLocal（`staticcompositionLocalOf`）：值不可被局部覆盖。
    pub(crate) local_static: Vec<bool>,
    /// 读取过 CompositionLocal 的 restart group（动态 local 的依赖登记）。
    pub(crate) local_readers: HashMap<u32, HashSet<RestartGroupId>>,
    pub(crate) composer_stack: Vec<Composer>,
    pub(crate) frame_values: HashMap<u32, HashMap<u32, SlotValue>>,
    pub(crate) next_frame: u32,
    pub(crate) restart_group_stack: Vec<RestartGroupId>,
    pub(crate) group_executed: Vec<bool>,
    pub(crate) group_captures: Vec<GroupCapture>,
    /// 有失效组的窗口：需要重组。
    pub(crate) dirty_windows: HashSet<WindowId>,
    /// 待宿主请求重绘的窗口（失效时登记，`takeRedrawRequests` 读取即清除）。
    pub(crate) redraw_requests: HashSet<WindowId>,
    /// effect 条目：按 (窗口, 作用域, 调用点, 序号) 定位。
    pub(crate) effects: HashMap<(WindowId, u32, u64, usize), EffectEntry>,
    /// 每轮组合内 effect 的序号游标。
    pub(crate) effect_cursors: HashMap<(WindowId, u32, u64), usize>,
    /// 本轮组合已访问的 effect。
    pub(crate) effect_visited: HashSet<(WindowId, u32, u64, usize)>,
    /// 本轮被跳过（未重跑）的 restart group：其 effect 仍然存活。
    pub(crate) skipped_groups: HashSet<(WindowId, u32, u64)>,
    /// 子槽位作用域的父链：`(窗口, 子作用域, 子调用点) -> (父作用域, 父调用点)`。
    /// 由 [`Composer::childScope`] 登记，供 effect 清理时沿父链判断宿主组是否被跳过。
    pub(crate) scope_owners: HashMap<(WindowId, u32, u64), (u32, u64)>,
    /// 任务取消标记（同步 LaunchedEffect 兼容层）。
    pub(crate) tasks: HashMap<u32, bool>,
    /// 可 poll 的异步任务表（对齐 compose-rs TaskSlot）。
    pub(crate) async_tasks: HashMap<u32, coroutines::AsyncTaskEntry>,
    /// 下一帧最早的 sleep 唤醒时间。
    pub(crate) task_wake: Option<std::time::Instant>,
    /// 跨线程回投到主线程的闭包。
    pub(crate) main_tasks: Vec<Box<dyn FnOnce()>>,
    pub(crate) next_task: u32,
    /// 本轮重组结束后执行的副作用（SideEffect）。
    pub(crate) side_effects: Vec<Box<dyn FnMut()>>,
    /// 全局液态玻璃开关（对齐 compose-rs `RuntimeData.liquidGlass`）。
    pub(crate) liquidGlass: Option<MutableState<bool>>,
    /// 全局界面语言（Story 的简中 / 繁中 / 韩文切换）。
    pub(crate) locale: Option<MutableState<Locale>>,
    /// 声明式布局游标栈：`Column`/`Row` 进入时压栈，子项通过 `layoutPlace` 取位置并推进。
    pub(crate) layout_cursors: Vec<LayoutCursor>,
    /// 类型键扩展表：上层 crate 的宿主服务/缓存状态挂这里，不再各自声明 thread_local。
    pub(crate) extensions: extensions::ExtensionSlots,
}

/// 界面语言：简体中文 / 繁体中文 / 韩文 / 英文。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locale {
    ZhCn,
    ZhTw,
    Ko,
    En,
}

impl Locale {
    /// 按固定顺序轮换（标题栏一键切换用）。
    pub fn next(self) -> Self {
        match self {
            Locale::ZhCn => Locale::ZhTw,
            Locale::ZhTw => Locale::Ko,
            Locale::Ko => Locale::En,
            Locale::En => Locale::ZhCn,
        }
    }
}

/// effect 条目：按 (调用点, 序号) 定位。
pub(crate) enum EffectKind {
    /// 清理回调：keys 变化或作用域销毁时执行。
    Disposable(Box<dyn FnOnce()>),
    /// 同步任务：keys 变化或作用域销毁时取消。
    Launched(TaskId),
    /// 异步任务：keys 变化或作用域销毁时取消可 poll 的 Future。
    LaunchedAsync(TaskId),
}

pub(crate) struct EffectEntry {
    pub(crate) keys: Option<u64>,
    pub(crate) kind: EffectKind,
}

thread_local! {
    pub(crate) static RUNTIME: RefCell<RuntimeData> = RefCell::new(RuntimeData::default());
}

pub(crate) fn with_rt<R>(f: impl FnOnce(&mut RuntimeData) -> R) -> R {
    RUNTIME.with(|rt| f(&mut rt.borrow_mut()))
}

/// 全局液态玻璃开关状态；读取 `get()` 会登记重组依赖。
pub fn liquidGlassState() -> MutableState<bool> {
    if let Some(state) = with_rt(|rt| rt.liquidGlass) {
        return state;
    }
    let state = crate::state::mutableStateOf(false);
    with_rt(|rt| {
        if let Some(existing) = rt.liquidGlass {
            existing
        } else {
            rt.liquidGlass = Some(state);
            state
        }
    })
}

/// 切换液态玻璃，返回切换后的状态。
pub fn toggleLiquidGlass() -> bool {
    let state = liquidGlassState();
    let next = !state.peek();
    state.set(next);
    next
}

/// 直接设置液态玻璃开关。
pub fn setLiquidGlass(on: bool) {
    liquidGlassState().set(on);
}

/// 不登记依赖地读取液态玻璃开关（事件/绘制路径用）。
pub fn liquidGlassEnabled() -> bool {
    liquidGlassState().peek()
}

/// 全局语言状态；组合内调用 `.get()` 会登记重组依赖。
pub fn localeState() -> MutableState<Locale> {
    if let Some(state) = with_rt(|rt| rt.locale) {
        return state;
    }
    let state = crate::state::mutableStateOf(Locale::ZhCn);
    with_rt(|rt| {
        if let Some(existing) = rt.locale { existing } else { rt.locale = Some(state); state }
    })
}

/// 不登记依赖地读取当前语言（事件/绘制路径用）。
pub fn currentLocale() -> Locale {
    localeState().peek()
}

/// 直接设置界面语言。
pub fn setLocale(locale: Locale) {
    localeState().set(locale);
}

/// 轮换到下一个界面语言，返回切换后的值。
pub fn nextLocale() -> Locale {
    let next = currentLocale().next();
    setLocale(next);
    next
}

/// 返回状态当前版本号（每次写入自增），供派生状态缓存使用。
pub(crate) fn state_version(raw: u32) -> u64 {
    RUNTIME.with(|rt| {
        rt.try_borrow()
            .ok()
            .and_then(|rt| rt.state_versions.get(&raw).copied())
            .unwrap_or(0)
    })
}

/// 状态写入时自增版本，由 `state::write_state` 调用。
pub(crate) fn bump_state_version(raw: u32) {
    with_rt(|rt| {
        let version = rt.state_versions.entry(raw).or_insert(0);
        *version = version.wrapping_add(1);
    });
}

/// 失效一个 restart group，并沿父链向上传播（祖先必须重跑才能再次抵达子组）。
/// 强制整窗重组：主题 / 语言等全局外观切换时，未显式读取对应状态的绘制组也要重跑。
pub(crate) fn invalidate_all_groups(rt: &mut RuntimeData, window: WindowId) {
    if let Some(state) = rt.windows.get_mut(&window) {
        for group in state.restart_groups.values_mut() {
            group.invalid = true;
        }
    }
    mark_dirty(rt, window);
}

/// 统一登记窗口失效：首次变脏时同时登记一次宿主重绘请求（失效驱动，不轮询）。
pub(crate) fn mark_dirty(rt: &mut RuntimeData, window: WindowId) {
    if rt.dirty_windows.insert(window) {
        rt.redraw_requests.insert(window);
    }
}

/// 宿主唯一消费点：读取并清除待重绘窗口（对齐 compose-rs 帧请求的「读取即清除」）。
pub fn takeRedrawRequests() -> Vec<WindowId> {
    with_rt(|rt| std::mem::take(&mut rt.redraw_requests).into_iter().collect())
}

pub(crate) fn invalidate_group_tree(rt: &mut RuntimeData, id: RestartGroupId) {
    let mut current = Some(id);
    let mut visited = std::collections::HashSet::new();
    while let Some(group_id) = current {
        // 父链可能因嵌套调用点复用而回环；访问过即停止，避免标脏死循环。
        if !visited.insert(group_id) {
            break;
        }
        let Some(state) = rt.windows.get_mut(&group_id.window) else { break };
        let Some(group) = state.restart_groups.get_mut(&group_id) else { break };
        group.invalid = true;
        current = group.parent;
    }
    mark_dirty(rt, id.window);
}

/// 分配一个 CompositionLocal。
pub(crate) fn alloc_local<T: Clone + 'static>(default: T, is_static: bool) -> CompositionLocal<T> {
    with_rt(|rt| {
        let raw = rt.next_local;
        rt.next_local = rt.next_local.wrapping_add(1);
        rt.local_defaults.push(SlotValue::new(default));
        rt.local_static.push(is_static);
        CompositionLocal::from_raw(raw)
    })
}

/// 判断 CompositionLocal 是否为静态（静态 local 的读取不登记依赖）。
pub(crate) fn is_static_local(raw: u32) -> bool {
    RUNTIME.with(|rt| {
        rt.try_borrow()
            .ok()
            .and_then(|rt| rt.local_static.get(raw as usize).copied())
            .unwrap_or(false)
    })
}

/// 当前生效的 restart group（状态读取的登记目标）。
pub(crate) fn current_group_id() -> Option<RestartGroupId> {
    RUNTIME.with(|rt| rt.try_borrow().ok()?.restart_group_stack.last().copied())
}

/// ComposeContext 是 thread_local mod 的句柄；调用方持有它即可管理窗口与状态。
#[derive(Clone, Copy, Debug, Default)]
pub struct ComposeContext;

impl ComposeContext {
    pub fn new() -> Self {
        with_rt(|rt| {
            // CompositionLocal 的注册是“类型定义”而非组合状态：跨 context 保留，
            // 避免上层模块用静态句柄保存的 local id 在重置后失效。
            let next_local = rt.next_local;
            let local_defaults = std::mem::take(&mut rt.local_defaults);
            let local_static = std::mem::take(&mut rt.local_static);
            let extensions = std::mem::take(&mut rt.extensions);
            *rt = RuntimeData::default();
            rt.next_local = next_local;
            rt.local_defaults = local_defaults;
            rt.local_static = local_static;
            rt.extensions = extensions;
        });
        Self
    }

    pub fn createWindow(self) -> WindowId {
        with_rt(|rt| {
            let id = WindowId(rt.next_window);
            rt.next_window = rt.next_window.wrapping_add(1);
            rt.windows.insert(id, WindowState::fresh());
            id
        })
    }

    pub fn destroyWindow(self, window: WindowId) -> bool {
        crate::effects::dispose_window(window);
        with_rt(|rt| rt.windows.remove(&window).is_some())
    }

    pub fn windowCount(self) -> usize {
        RUNTIME.with(|rt| rt.try_borrow().map(|rt| rt.windows.len()).unwrap_or(0))
    }

    pub fn createState<T: 'static>(self, value: T) -> MutableState<T> {
        with_rt(|rt| {
            let raw = rt.next_state;
            rt.next_state = rt.next_state.wrapping_add(1);
            rt.states.push(Box::new(value));
            MutableState::from_raw(raw)
        })
    }

    pub fn getState<T: Clone + 'static>(self, state: MutableState<T>) -> T {
        RUNTIME.with(|rt| {
            rt.try_borrow()
                .expect("mod borrowed")
                .states
                .get(state.raw as usize)
                .and_then(|slot| slot.downcast_ref::<T>())
                .expect("state id out of range or wrong type")
                .clone()
        })
    }

    pub fn setState<T: Clone + 'static>(self, state: MutableState<T>, value: T) {
        crate::state::write_state(state.raw, value);
    }

    pub fn createLocal<T: Clone + 'static>(self, default: T) -> CompositionLocal<T> {
        alloc_local(default, false)
    }

    /// 创建静态 CompositionLocal（`staticcompositionLocalOf` 语义）。
    pub fn createStaticLocal<T: Clone + 'static>(self, default: T) -> CompositionLocal<T> {
        alloc_local(default, true)
    }

    pub fn rootComposer(self, window: WindowId) -> Option<Composer> {
        with_rt(|rt| {
            let state = rt.windows.get_mut(&window)?;
            state.next_scope = state.next_scope.max(1);
            let frame = alloc_frame(rt, &HashMap::new());
            Some(Composer {
                window,
                scope: Some(0),
                site: 0,
                source: "root",
                changed: Changed::UNKNOWN,
                frame,
            })
        })
    }

    pub fn recompose<F>(self, window: WindowId, content: F)
    where
        F: FnOnce(&mut Composer),
    {
        crate::effects::begin_pass(window);
        interaction::beginWindow(window);
        with_rt(|rt| {
            let state = rt.windows.get_mut(&window).expect("window must exist");
            state.root_nodes.clear();
            // labels 表每帧复位：NodeId 单调递增（跨帧稳定语义），但表内只保留
            // 本帧条目，否则 90fps 重组页每帧累积新 id → node_labels 无限增长。
            state.node_labels.clear();
            state.draw_commands.clear();
            state.slot_cursors.clear();
            // 上轮若 panic 未弹栈，此处兼平；正常路径下进出栈已配平。
            state.transform_stack.clear();
            state.layout_offset = (0.0, 0.0);
            state.layout_offset_stack.clear();
        });
        with_rt(|rt| rt.layout_cursors.clear());
        let composer = self.rootComposer(window).expect("window must exist");
        let mut composer = composer;
        let guard = enterComposer(composer);
        content(&mut composer);
        drop(guard);
        crate::effects::end_pass(window);
        crate::effects::drain_side_effects();
    }

    pub fn rootNodes(self, window: WindowId) -> Vec<NodeId> {
        RUNTIME.with(|rt| {
            rt.try_borrow()
                .map(|rt| rt.windows.get(&window).map(|s| s.root_nodes.clone()).unwrap_or_default())
                .unwrap_or_default()
        })
    }

    pub fn nodeLabel(self, window: WindowId, node: NodeId) -> Option<&'static str> {
        RUNTIME.with(|rt| {
            rt.try_borrow().ok()?
                .windows.get(&window)?
                .node_labels.get(&node)
                .copied()
        })
    }

    /// 取走本帧绘制命令（O(1) 转移，无全量 clone）；渲染完由 `putDrawCommands` 归还缓冲。
    pub fn takeDrawCommands(self, window: WindowId) -> Vec<std::rc::Rc<DrawCmd>> {
        with_rt(|rt| {
            rt.windows
                .get_mut(&window)
                .map(|state| std::mem::take(&mut state.draw_commands))
                .unwrap_or_default()
        })
    }

    /// 归还绘制命令缓冲（保留容量，供下一趟组合 clear 后复用）。
    pub fn putDrawCommands(self, window: WindowId, cmds: Vec<std::rc::Rc<DrawCmd>>) {
        with_rt(|rt| {
            if let Some(state) = rt.windows.get_mut(&window) {
                state.draw_commands = cmds;
            }
        });
    }

    pub fn drawCommands(self, window: WindowId) -> Vec<DrawCmd> {
        RUNTIME.with(|rt| {
            rt.try_borrow()
                .map(|rt| {
                    rt.windows
                        .get(&window)
                        .map(|s| s.draw_commands.iter().map(|c| (**c).clone()).collect())
                        .unwrap_or_default()
                })
                .unwrap_or_default()
        })
    }
}

fn alloc_frame(rt: &mut RuntimeData, locals: &HashMap<u32, SlotValue>) -> u32 {
    let frame = rt.next_frame;
    rt.next_frame = rt.next_frame.wrapping_add(1);
    rt.frame_values.insert(frame, locals.clone());
    frame
}

/// 把父 scope 与子项 key 混合成稳定的新 scope 标识；置高避位以免与根 scope（0）碰撞。
fn mixScope(parent: u32, key: u64) -> u32 {
    let mut value = (parent as u64)
        .wrapping_mul(0x2545_f491_4f6c_dd1d)
        ^ key
        ^ 0x9e37_79b9_7f4a_7c15;
    value ^= value >> 33;
    value = value.wrapping_mul(0xff51_afd7_ed55_8ccd);
    value ^= value >> 33;
    value = value.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    value ^= value >> 33;
    (value as u32) | 0x8000_0000
}

/// 一次组合调用的轻量句柄；不再持有 ComposeContext 引用。
#[derive(Clone, Copy, Debug)]
pub struct Composer {
    window: WindowId,
    scope: Option<u32>,
    site: u64,
    source: &'static str,
    changed: Changed,
    frame: u32,
}

impl Composer {
    /// 为指定窗口构造一个独立 Composer（供库层桥接事件 Modifier 与单测使用；
    /// 组合函数内部应始终用 `currentComposer()`）。
    #[doc(hidden)]
    pub fn forWindow(window: WindowId) -> Self {
        Self {
            window,
            scope: Some(0),
            site: 0,
            source: "event_modifier",
            changed: Changed::UNKNOWN,
            frame: 0,
        }
    }

    pub fn changed(&self) -> Changed { self.changed }
    pub fn window(&self) -> WindowId { self.window }
    pub fn scope(&self) -> Option<u32> { self.scope }
    pub fn callSite(&self) -> u64 { self.site }
    pub fn sourceInfo(&self) -> &'static str { self.source }

    pub fn child(&self, site: u64, source: &'static str, changed: Changed) -> Composer {
        let frame = with_rt(|rt| {
            let locals = rt.frame_values.get(&self.frame).cloned().unwrap_or_default();
            alloc_frame(rt, &locals)
        });
        Composer {
            window: self.window,
            scope: self.scope,
            site,
            source,
            changed,
            frame,
        }
    }

    /// 派生一个拥有独立槽位空间的子上下文。
    ///
    /// [`Composer::child`] 只换调用点：`remember` 槽按 scope 顺序分配，同一个调用点承载
    /// 数量可变的子项（列表 / 多条目动画）时会互相挤位。Kotlin 里每个 composable 组都有
    /// 独立的 gap buffer，这里用 `key` 混入 scope 还原该语义；effect 槽按
    /// `(窗口, scope, 调用点)` 计数，随之一起隔离。
    pub fn childScope(&self, key: u64, source: &'static str, changed: Changed) -> Composer {
        let mut composer = self.child(key, source, changed);
        let scope = mixScope(self.scope.unwrap_or(0), key);
        composer.scope = Some(scope);
        let parent = (self.scope.unwrap_or(u32::MAX), self.site);
        with_rt(|rt| {
            rt.scope_owners.insert((self.window, scope, key), parent);
        });
        composer
    }

    pub fn current<T: Clone + 'static>(&self, local: CompositionLocal<T>) -> T {
        let value = with_rt(|rt| {
            if let Some(value) = rt
                .frame_values
                .get(&self.frame)
                .and_then(|values| values.get(&local.raw))
                .and_then(|value| value.get::<T>())
            {
                return value.clone();
            }
            rt.local_defaults
                .get(local.raw as usize)
                .and_then(|value| value.get::<T>())
                .expect("CompositionLocal id out of range or wrong type")
                .clone()
        });
        // 动态 local：登记读取依赖，provide 的值变化时精确标脏。
        if !is_static_local(local.raw) {
            if let Some(group) = current_group_id() {
                with_rt(|rt| {
                    rt.local_readers.entry(local.raw).or_default().insert(group);
                });
            }
        }
        value
    }

    pub fn provide<T: Clone + PartialEq + 'static, R>(
        &self,
        local: CompositionLocal<T>,
        value: T,
        content: impl FnOnce() -> R,
    ) -> R {
        let child = self.child(self.site, self.source, self.changed);
        // 静态 local（staticcompositionLocalOf）不可被局部覆盖。
        if is_static_local(local.raw) {
            let _guard = enterComposer(child);
            return content();
        }
        let changed = with_rt(|rt| {
            let state = rt.windows.get_mut(&self.window).expect("composer window");
            let site = self.site;
            let key = (self.window, local.raw, site);
            let previous = state
                .provided_locals
                .get(&key)
                .and_then(|slot| slot.get::<T>())
                .cloned();
            let changed = previous.as_ref().map(|prev| prev != &value).unwrap_or(false);
            state.provided_locals.insert(key, SlotValue::new(value.clone()));
            changed
        });
        with_rt(|rt| {
            if let Some(values) = rt.frame_values.get_mut(&child.frame) {
                values.insert(local.raw, SlotValue::new(value));
            }
        });
        if changed {
            // 对齐 KMP GapComposer：provider scope 变化时 providersInvalid 禁止下游 skip。
            // 这里没有 composition scope 栈，统一标脏窗口内所有组，确保下游重新读取新值。
            with_rt(|rt| invalidate_all_groups(rt, self.window));
        }
        let _guard = enterComposer(child);
        content()
    }

    pub fn composeChangedBit<T: Clone + PartialEq + 'static>(
        &self,
        arg: &T,
        site: u64,
        index: usize,
    ) -> bool {
        with_rt(|rt| {
            let scope = self.scope.unwrap_or(u32::MAX);
            let key = (scope, site, index);
            let state = rt.windows.get_mut(&self.window).expect("composer window");
            let unchanged = state.arg_snapshots.get(&key)
                .and_then(|s| s.downcast_ref::<T>())
                .map(|prev| prev == arg)
                .unwrap_or(false);
            if unchanged { return false; }
            state.arg_snapshots.insert(key, Box::new(arg.clone()));
            true
        })
    }

    pub fn startRestartGroup(&self, site: u64, changed: Changed) -> RestartGroupGuard {
        let Some(scope) = self.scope else {
            with_rt(|rt| {
                rt.restart_group_stack.push(RestartGroupId { window: self.window, scope: 0, key: site });
                rt.group_executed.push(true);
                rt.group_captures.push(GroupCapture::default());
            });
            return RestartGroupGuard { id: None, execute: true };
        };
        let id = RestartGroupId { window: self.window, scope, key: site };
        let (execute, replay) = with_rt(|rt| {
            let parent = rt.restart_group_stack.last().copied();
            rt.restart_group_stack.push(id);
            let state = rt.windows.get_mut(&self.window).expect("composer window");
            match state.restart_groups.get_mut(&id) {
                Some(group) if changed == Changed::NONE && !group.invalid => {
                    let replay = group.capture.clone();
                    group.invalid = false;
                    group.parent = group.parent.or(parent);
                    // 被跳过的组仍然存活：其 effect 不应被销毁。
                    rt.skipped_groups.insert((self.window, scope, site));
                    (false, replay)
                }
                Some(group) => {
                    group.invalid = false;
                    group.executed = true;
                    group.capture = None;
                    group.parent = group.parent.or(parent);
                    (true, None)
                }
                None => {
                    state.restart_groups.insert(
                        id,
                        GroupState {
                            executed: true,
                            invalid: false,
                            parent,
                            capture: None,
                        },
                    );
                    (true, None)
                }
            }
        });
        if let Some(capture) = replay { replay_group(&capture); }
        with_rt(|rt| {
            rt.group_executed.push(execute);
            rt.group_captures.push(GroupCapture::default());
        });
        RestartGroupGuard { id: Some(id), execute }
    }

    pub fn endRestartGroup(&self) {
        with_rt(|rt| {
            let Some(id) = rt.restart_group_stack.pop() else { return };
            let executed = rt.group_executed.pop().unwrap_or(false);
            let capture = rt.group_captures.pop().unwrap_or_default();
            if executed {
                if let Some(state) = rt.windows.get_mut(&id.window) {
                    if let Some(group) = state.restart_groups.get_mut(&id) {
                        group.capture = Some(capture);
                    }
                }
            }
        });
    }

    pub fn invalidateGroup(&self, site: u64) -> bool {
        let Some(scope) = self.scope else { return false };
        let id = RestartGroupId { window: self.window, scope, key: site };
        with_rt(|rt| {
            if let Some(state) = rt.windows.get_mut(&self.window) {
                if let Some(group) = state.restart_groups.get_mut(&id) {
                    group.invalid = true;
                    return true;
                }
            }
            false
        })
    }

    pub fn restartGroupState(&self, site: u64) -> Option<(bool, bool)> {
        let scope = self.scope?;
        let id = RestartGroupId { window: self.window, scope, key: site };
        RUNTIME.with(|rt| {
            rt.try_borrow().ok()?
                .windows.get(&self.window)?
                .restart_groups.get(&id)
                .map(|g| (g.executed, g.invalid))
        })
    }

    pub fn read<T: Clone + 'static>(&self, state: MutableState<T>) -> T {
        crate::state::read_state(state.raw)
    }

    pub fn write<T: Clone + 'static>(&self, state: MutableState<T>, value: T) {
        crate::state::write_state(state.raw, value);
    }

    /// 在 remember 槽中保存或读取稳定值；同位置跨重组复用。
    pub fn remember<T: Clone + 'static>(&self, init: impl FnOnce() -> T) -> T {
        self.remember_inner(None, init)
    }

    /// 带 key 的 remember：keys 变化时重新初始化槽位。
    pub fn rememberWithKeys<T: Clone + 'static>(
        &self,
        keys: &[u64],
        init: impl FnOnce() -> T,
    ) -> T {
        self.remember_inner(Some(hash_keys(keys)), init)
    }

    fn remember_inner<T: Clone + 'static>(
        &self,
        keys: Option<u64>,
        init: impl FnOnce() -> T,
    ) -> T {
        let scope = self.scope.unwrap_or(u32::MAX);
        let (index, existing) = with_rt(|rt| {
            let state = rt.windows.get_mut(&self.window).expect("composer window");
            let cursor = state.slot_cursors.entry(scope).or_insert(0);
            let index = *cursor;
            *cursor += 1;
            let existing = state
                .slots
                .get(&scope)
                .and_then(|slots| slots.get(index))
                .filter(|entry| keys.is_none() || entry.keys == keys)
                .and_then(|entry| entry.value.get::<T>())
                .cloned();
            (index, existing)
        });
        if let Some(value) = existing {
            return value;
        }
        let value = init();
        with_rt(|rt| {
            let state = rt.windows.get_mut(&self.window).expect("composer window");
            let slots = state.slots.entry(scope).or_default();
            if slots.len() <= index {
                slots.resize_with(index + 1, || SlotEntry {
                    value: SlotValue::new(()),
                    keys: None,
                });
            }
            slots[index] = SlotEntry {
                value: SlotValue::new(value.clone()),
                keys,
            };
            for capture in &mut rt.group_captures {
                capture.slots.push((index, SlotValue::new(value.clone())));
            }
        });
        value
    }

    pub fn slotCount(&self) -> usize {
        let scope = self.scope.unwrap_or(u32::MAX);
        RUNTIME.with(|rt| match rt.try_borrow() {
            Ok(rt) => rt
                .windows
                .get(&self.window)
                .and_then(|state| state.slots.get(&scope))
                .map(|slots| slots.len())
                .unwrap_or(0),
            Err(_) => 0,
        })
    }

    pub fn readSlot<T: Clone + 'static>(&self, index: usize) -> Option<T> {
        let scope = self.scope.unwrap_or(u32::MAX);
        RUNTIME.with(|rt| {
            rt.try_borrow().ok()?
                .windows.get(&self.window)?
                .slots.get(&scope)?
                .get(index)?
                .value
                .get::<T>()
                .cloned()
        })
    }

    /// 发射液态玻璃面板（由 desktop 渲染层做 backdrop blur）。
    pub fn glassPanel(
        &self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        tint: Color,
        blur: f32,
        highlight: Color,
        outline: Color,
        line: f32,
    ) {
        self.draw(DrawCmd::GlassPanel {
            x,
            y,
            width,
            height,
            radius,
            tint,
            blur,
            highlight,
            outline,
            line,
        });
    }

    /// 限制后续绘制到矩形区域，直到 `restoreClip`。
    pub fn clipRect(&self, x: f32, y: f32, width: f32, height: f32) {
        self.draw(DrawCmd::ClipRect { x, y, width, height });
    }

    /// 结束最近一层 `clipRect`。
    pub fn restoreClip(&self) {
        self.draw(DrawCmd::RestoreClip);
    }

    pub fn draw(&self, command: DrawCmd) {
        // 全局液态玻璃：统一在命令入口升级面板类矩形，所有控件/停靠层/外壳共享一键开关。
        let command = if liquidGlassEnabled() { glassify(command) } else { command };
        // 取变换栈顶（无则恒等）对命令施加；变换在汇入前完成，capture 存的是已变换命令，
        // 与 replay 路径一致（转场组每帧读 progress 失效必重跑，不会回放旧变换）。
        let command = with_rt(|rt| {
            let state = rt.windows.get(&self.window);
            let offset = state.map(|s| s.layout_offset).unwrap_or((0.0, 0.0));
            let top = state.and_then(|state| state.transform_stack.last().copied());
            // 先施加声明式布局偏移，再施加转场变换（与父级合成后的绝对变换）。
            let command = if offset.0 != 0.0 || offset.1 != 0.0 {
                apply_transform(command, &DrawTransform {
                    tx: offset.0, ty: offset.1, ..DrawTransform::IDENTITY
                })
            } else {
                command
            };
            match top {
                Some(t) => apply_transform(command, &t),
                None => command,
            }
        });
        let command = std::rc::Rc::new(command);
        with_rt(|rt| {
            if let Some(state) = rt.windows.get_mut(&self.window) {
                state.draw_commands.push(command.clone());
            }
            for capture in &mut rt.group_captures {
                capture.draws.push(command.clone());
            }
        });
    }

    /// 当前声明式布局累积偏移（Colum/Row 的 `withLayoutOffset` 压栈值之和）。
    pub fn layout_offset(&self) -> (f32, f32) {
        with_rt(|rt| {
            rt.windows.get(&self.window)
                .map(|s| s.layout_offset)
                .unwrap_or((0.0, 0.0))
        })
    }

    /// 控件在组合期登记一个可点击矩形与行为闭包。
    /// 同时写入本帧 capture：restart group 被跳过时由重放回写全局交互表。
    /// 坐标先叠加声明式布局偏移，与 `draw()` 保持同位。
    pub fn registerHit(
        &self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        action: impl Fn() + 'static,
    ) {
        let (ox, oy) = self.layout_offset();
        let region = interaction::HitRegion::new(x + ox, y + oy, width, height, action);
        with_rt(|rt| {
            for capture in &mut rt.group_captures {
                capture.hits.push(region.clone());
            }
        });
        interaction::pushHit(self.window, region);
    }

    /// 控件在组合期登记一个键盘处理器（返回 true 表示消费该按键）。
    pub fn registerKey(&self, action: impl Fn(&interaction::InteractionKey) -> bool + 'static) {
        let handler = interaction::KeyHandler::new(action);
        with_rt(|rt| {
            for capture in &mut rt.group_captures {
                capture.keys.push(handler.clone());
            }
        });
        interaction::pushKey(self.window, handler);
    }

    /// 控件在组合期登记一个可拖动区域（返回 true 表示消费并捕获拖动）。
    pub fn registerPointer(
        &self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        action: impl Fn(&interaction::PointerInputEvent) -> bool + 'static,
    ) {
        let (ox, oy) = self.layout_offset();
        let region = interaction::PointerRegion::new(x + ox, y + oy, width, height, action);
        with_rt(|rt| {
            for capture in &mut rt.group_captures {
                capture.pointers.push(region.clone());
            }
        });
        interaction::pushPointer(self.window, region);
    }

    /// 控件在组合期登记一个纯悬停观察区：不参与 `Down` 捕获，只接收悬停移动。
    /// 用于 `Modifier.hoverable`，与同矩形可点击区共存而不抢点击。
    pub fn registerHover(
        &self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        action: impl Fn(&interaction::PointerInputEvent) -> bool + 'static,
    ) {
        let (ox, oy) = self.layout_offset();
        let region = interaction::PointerRegion::newHover(x + ox, y + oy, width, height, action);
        with_rt(|rt| {
            for capture in &mut rt.group_captures {
                capture.pointers.push(region.clone());
            }
        });
        interaction::pushPointer(self.window, region);
    }

    /// 控件在组合期登记一个滚轮响应区（返回 true 表示消费）。
    pub fn registerWheel(
        &self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        action: impl Fn(f32) -> bool + 'static,
    ) {
        let (ox, oy) = self.layout_offset();
        let region = interaction::WheelRegion::new(x + ox, y + oy, width, height, action);
        with_rt(|rt| {
            for capture in &mut rt.group_captures {
                capture.wheels.push(region.clone());
            }
        });
        interaction::pushWheel(self.window, region);
    }

    /// 在作用域内为所有 [`draw`](Self::draw) 施加一个绘制变换（与栈顶父级合成后入栈）。
    ///
    /// `content` 返回或 panic 时都会弹栈（RAII），支持嵌套与重入。nav3 转场用它对
    /// 一个场景内的 Rect/RRect/Text 施加 fade + slide + scale。
    pub fn withTransform<R>(&self, transform: DrawTransform, content: impl FnOnce() -> R) -> R {
        let _guard = TransformStackGuard { window: self.window };
        with_rt(|rt| {
            if let Some(state) = rt.windows.get_mut(&self.window) {
                let parent = state.transform_stack.last().copied().unwrap_or_default();
                state.transform_stack.push(transform.composed(&parent));
            }
        });
        content()
    }

    /// 在作用域内给所有 `draw()` 与 `register*` 叠加一个布局偏移 `(dx, dy)`（相对当前累积值）。
    /// 声明式 `Column`/`Row`/`Box` 用它把子项局部坐标平移到容器分配的位置，RAII 弹栈。
    pub fn withLayoutOffset<R>(&self, dx: f32, dy: f32, content: impl FnOnce() -> R) -> R {
        let _guard = LayoutOffsetGuard { window: self.window };
        with_rt(|rt| {
            if let Some(state) = rt.windows.get_mut(&self.window) {
                state.layout_offset_stack.push(state.layout_offset);
                state.layout_offset = (state.layout_offset.0 + dx, state.layout_offset.1 + dy);
            }
        });
        content()
    }

    /// 进入一个线性布局游标作用域：`Column`/`Row` 压入游标，子项用 `layoutPlace` 依次摆放。
    pub fn withLayoutCursor<R>(&self, axis: LayoutAxis, gap: f32, content: impl FnOnce() -> R) -> R {
        let _guard = LayoutCursorGuard;
        with_rt(|rt| rt.layout_cursors.push(LayoutCursor::new(axis, gap)));
        content()
    }

    /// 进入预求解布局游标作用域：容器先用 `Arrangement`/`weight` 求出每个子项的
    /// `(主轴起点, 主轴尺寸)`，子项用 `layoutPlace` 按顺序领取（忽略传入的尺寸）。
    pub fn withLayoutPlacements<R>(
        &self,
        axis: LayoutAxis,
        placements: Vec<(f32, f32)>,
        content: impl FnOnce() -> R,
    ) -> R {
        let _guard = LayoutCursorGuard;
        with_rt(|rt| rt.layout_cursors.push(LayoutCursor::with_placements(axis, placements)));
        content()
    }

    /// 取当前线性布局游标为子项分配的主轴起点，并把游标推进 `main_size + gap`。
    /// 预求解模式下按声明顺序领取 `(主轴起点, 主轴尺寸)`，忽略 `main_size`。
    /// 返回 `(dx, dy)`：相对容器左上角的偏移，配合 `withLayoutOffset` 使用。
    /// 无游标时返回 `(0, 0)`。
    pub fn layoutPlace(&self, main_size: f32) -> (f32, f32) {
        with_rt(|rt| {
            match rt.layout_cursors.last_mut() {
                Some(cursor) => {
                    let pos = if cursor.index < cursor.placements.len() {
                        let (pos, _) = cursor.placements[cursor.index];
                        cursor.index += 1;
                        pos
                    } else {
                        let pos = cursor.main;
                        cursor.main += main_size + cursor.gap;
                        pos
                    };
                    match cursor.axis {
                        LayoutAxis::Vertical => (0.0, pos),
                        LayoutAxis::Horizontal => (pos, 0.0),
                    }
                }
                None => (0.0, 0.0),
            }
        })
    }

    pub fn addNode(&self, label: &'static str) -> NodeId {
        with_rt(|rt| {
            let state = rt.windows.get_mut(&self.window).expect("composer window");
            let id = NodeId(state.next_node);
            state.next_node = state.next_node.wrapping_add(1);
            state.node_labels.insert(id, label);
            state.root_nodes.push(id);
            for capture in &mut rt.group_captures {
                capture.nodes.push(id);
            }
            id
        })
    }

    pub fn rootNodes(&self) -> Vec<NodeId> {
        RUNTIME.with(|rt| match rt.try_borrow() {
            Ok(rt) => rt
                .windows
                .get(&self.window)
                .map(|state| state.root_nodes.clone())
                .unwrap_or_default(),
            Err(_) => Vec::new(),
        })
    }
}

fn replay_group(capture: &GroupCapture) {
    with_rt(|rt| {
        let registry = extensions::extension_in::<interaction::InteractionRegistry>(rt);
        for c in &mut rt.group_captures {
            c.nodes.extend(capture.nodes.iter().copied());
            c.draws.extend(capture.draws.iter().cloned());
            c.slots.extend(capture.slots.iter().map(|(i, v)| (*i, v.cloned())));
            c.reads.extend(capture.reads.iter().copied());
            c.hits.extend(capture.hits.iter().cloned());
            c.keys.extend(capture.keys.iter().cloned());
            c.pointers.extend(capture.pointers.iter().cloned());
            c.wheels.extend(capture.wheels.iter().cloned());
        }
        if let Some(id) = rt.restart_group_stack.last().copied() {
            for region in &capture.hits {
                interaction::pushHitIn(&registry, id.window, region.clone());
            }
            for handler in &capture.keys {
                interaction::pushKeyIn(&registry, id.window, handler.clone());
            }
            for region in &capture.pointers {
                interaction::pushPointerIn(&registry, id.window, region.clone());
            }
            for region in &capture.wheels {
                interaction::pushWheelIn(&registry, id.window, region.clone());
            }
            if let Some(state) = rt.windows.get_mut(&id.window) {
                state.root_nodes.extend(capture.nodes.iter().copied());
                state.draw_commands.extend(capture.draws.iter().cloned());
                let slots = state.slots.entry(id.scope).or_default();
                for (index, value) in &capture.slots {
                    if slots.len() <= *index {
                        slots.resize_with(*index + 1, || SlotEntry {
                            value: SlotValue::new(()),
                            keys: None,
                        });
                    }
                    let keys = slots[*index].keys;
                    slots[*index] = SlotEntry {
                        value: value.cloned(),
                        keys,
                    };
                }
            }
            for raw in &capture.reads {
                rt.state_readers.entry(*raw).or_default().insert(id);
            }
        }
    });
}

/// 全局 `remember`：使用当前组合作用域的槽位保存值，跨重组复用。
///
/// 调用方无需持有 Composer：mod 位于 thread_local，宏在组合期间压入当前
/// Composer，因此组合函数体内可直接调用本函数。
pub fn remember<T: Clone + 'static>(init: impl FnOnce() -> T) -> T {
    currentComposer().remember(init)
}

/// 全局带 key 的 `remember`：keys 变化时重新初始化槽位。
pub fn rememberWithKeys<T: Clone + 'static>(
    keys: &[u64],
    init: impl FnOnce() -> T,
) -> T {
    currentComposer().rememberWithKeys(keys, init)
}

pub(crate) fn hash_keys(keys: &[u64]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for key in keys {
        hash ^= *key;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// 当前 Composer：宏生成代码从 thread_local 栈读取。
pub fn currentComposer() -> Composer {
    let outside = Composer {
        window: WindowId(0),
        scope: Some(0),
        site: 0,
        source: "outside",
        changed: Changed::UNKNOWN,
        frame: 0,
    };
    RUNTIME.with(|rt| match rt.try_borrow() {
        Ok(rt) => rt.composer_stack.last().copied().unwrap_or(outside),
        Err(_) => outside,
    })
}

#[doc(hidden)]
pub fn callSiteHash(site: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    site.hash(&mut hasher);
    hasher.finish()
}

/// [`Composer::withTransform`] 的弹栈守卫：离开作用域（含 panic）时弹出本次入栈的变换。
struct TransformStackGuard {
    window: WindowId,
}

impl Drop for TransformStackGuard {
    fn drop(&mut self) {
        let _ = with_rt(|rt| {
            if let Some(state) = rt.windows.get_mut(&self.window) {
                state.transform_stack.pop();
            }
        });
    }
}

struct LayoutOffsetGuard {
    window: WindowId,
}

impl Drop for LayoutOffsetGuard {
    fn drop(&mut self) {
        let _ = with_rt(|rt| {
            if let Some(state) = rt.windows.get_mut(&self.window) {
                if let Some(prev) = state.layout_offset_stack.pop() {
                    state.layout_offset = prev;
                }
            }
        });
    }
}

struct LayoutCursorGuard;

impl Drop for LayoutCursorGuard {
    fn drop(&mut self) {
        let _ = with_rt(|rt| { rt.layout_cursors.pop(); });
    }
}

pub struct ComposerGuard {
    /// 精确记录自身压入的项：Guard 析构顺序未必严格 LIFO（嵌套 provide 闭包、
    /// 带返回值的 composable 会交错）。按帧号 + 调用点移除自己那一项，避免误弹外层帧。
    /// `owns_frame` 表示压栈前该帧不在栈上：直接函数调用（未经 `rustmp_call!` 派生子帧）
    /// 会复用调用方 composer，此时假 guard 不能回收调用方的 frame_values，否则析构后
    /// `currentColorScheme()` 读到的 CompositionLocal 会退化回默认值（暗色串回浅色）。
    frame: u32,
    site: u64,
    owns_frame: bool,
}

impl Drop for ComposerGuard {
    fn drop(&mut self) {
        let _ = with_rt(|rt| {
            if let Some(pos) = rt
                .composer_stack
                .iter()
                .rposition(|c| c.frame == self.frame && c.site == self.site)
            {
                rt.composer_stack.remove(pos);
            }
            if self.owns_frame {
                rt.frame_values.remove(&self.frame);
            }
        });
    }
}

#[doc(hidden)]
pub fn enterComposer(composer: Composer) -> ComposerGuard {
    let owns_frame = with_rt(|rt| {
        let fresh = !rt.composer_stack.iter().any(|c| c.frame == composer.frame);
        rt.composer_stack.push(composer);
        fresh
    });
    ComposerGuard { frame: composer.frame, site: composer.site, owns_frame }
}

pub fn withComposer<R>(composer: Composer, f: impl FnOnce() -> R) -> R {
    let _guard = enterComposer(composer);
    f()
}

pub struct RestartGroupGuard {
    id: Option<RestartGroupId>,
    execute: bool,
}

impl RestartGroupGuard {
    pub fn id(&self) -> Option<RestartGroupId> { self.id }
}

#[doc(hidden)]
pub fn restartGroupShouldExecute(guard: &RestartGroupGuard) -> bool { guard.execute }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_cycles_through_english() {
        assert_eq!(Locale::ZhCn.next(), Locale::ZhTw);
        assert_eq!(Locale::ZhTw.next(), Locale::Ko);
        assert_eq!(Locale::Ko.next(), Locale::En);
        assert_eq!(Locale::En.next(), Locale::ZhCn);
    }

    #[test]
    fn path_transform_maps_points_stroke_and_alpha() {
        let transform = DrawTransform::new(0.5, 10.0, 20.0, 2.0, 0.0, 0.0);
        let command = DrawCmd::Path {
            points: vec![(1.0, 2.0), (3.0, 4.0)],
            closed: true,
            fill: Some([1.0, 0.0, 0.0, 1.0]),
            stroke: Some([0.0, 0.0, 1.0, 1.0]),
            strokeWidth: 3.0,
        };
        let DrawCmd::Path { points, closed, fill, stroke, strokeWidth } = apply_transform(command, &transform) else {
            panic!("路径命令变换后仍是路径");
        };
        assert!(closed);
        assert_eq!(points, vec![(12.0, 24.0), (16.0, 28.0)]);
        assert!((fill.unwrap()[3] - 0.5).abs() < 1e-6);
        assert!((stroke.unwrap()[3] - 0.5).abs() < 1e-6);
        assert!((strokeWidth - 6.0).abs() < 1e-6);
    }

    #[test]
    fn glass_toggle_upgrades_surface_rects_only() {
        fn draw_surface(composer: &mut Composer) {
            composer.draw(DrawCmd::RRect {
                x: 20.0, y: 20.0, width: 200.0, height: 80.0, radius: 12.0,
                color: [0.9, 0.9, 1.0, 1.0],
            });
            composer.draw(DrawCmd::Rect {
                x: 0.0, y: 0.0, width: 800.0, height: 600.0, color: [1.0, 1.0, 1.0, 1.0],
            });
            composer.draw(DrawCmd::Rect {
                x: 30.0, y: 120.0, width: 120.0, height: 2.0, color: [0.0, 0.0, 0.0, 1.0],
            });
        }

        let context = ComposeContext::new();
        let window = context.createWindow();
        setLiquidGlass(false);
        context.recompose(window, draw_surface);
        let plain = context.drawCommands(window);
        assert!(matches!(plain[0], DrawCmd::RRect { radius: 12.0, .. }));

        setLiquidGlass(true);
        context.recompose(window, draw_surface);
        let glass = context.drawCommands(window);
        match &glass[0] {
            DrawCmd::GlassPanel { radius, blur, tint, .. } => {
                assert!((*radius - 12.0).abs() < 0.01);
                assert!((*blur - 16.0).abs() < 0.01);
                assert!((tint[3] - 0.34).abs() < 0.01);
            }
            other => panic!("面板矩形应升级为玻璃：{other:?}"),
        }
        assert!(matches!(glass[1], DrawCmd::Rect { width: 800.0, .. }), "整窗背景不升级");
        assert!(matches!(glass[2], DrawCmd::Rect { height: 2.0, .. }), "细分隔线不升级");
        setLiquidGlass(false);
    }

    #[test]
    fn dark_surface_glass_is_opaque_enough() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        setLiquidGlass(true);
        context.recompose(window, |composer| {
            // 暗色 surface（亮度 < 0.5），与浅色测试样本相对。
            composer.draw(DrawCmd::RRect {
                x: 20.0, y: 20.0, width: 200.0, height: 80.0, radius: 12.0,
                color: [0.13, 0.12, 0.15, 1.0],
            });
        });
        let glass = context.drawCommands(window);
        match &glass[0] {
            DrawCmd::GlassPanel { tint, highlight, .. } => {
                assert!(tint[3] >= 0.8, "暗色玻璃 tint 需不透明，避免透出亮底泛白");
                assert!(highlight[3] <= 0.2, "暗色玻璃高光需收敛，避免白边");
            }
            other => panic!("暗色面板应升级为玻璃：{other:?}"),
        }
        setLiquidGlass(false);
    }
}
