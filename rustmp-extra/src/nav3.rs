//! Navigation 3 —— 状态驱动的导航栈（移植 `compose-material/src/nav3.rs`）。
//!
//! 与 Jetpack Compose / 参考实现一致：导航栈是**普通可观察状态**，界面由
//! 「栈 → `NavEntry` 列表 → `Scene` → 组合内容」的纯函数推导而来。没有
//! `NavController` 式的命令对象；返回/前进就是对栈做 list 操作，组合随状态自动跟进。
//!
//! 分层：
//! * **纯状态层**（[`NavKey`] / [`NavBackStack`] / [`NavEntry`] / [`Scene`] /
//!   [`SceneStrategy`] / [`SceneState`] / [`calculate_scene_state`]）：无副作用、可在
//!   `ComposeContext::new()` 之后直接单测。
//! * **返回分发**（[`dispatch_back`] / [`register_back`]）：进程级返回栈挂 runtime
//!   扩展槽（对齐「除组合函数外不要全局函数与 thread_local」约束），[`dispatch_back`] 是
//!   读扩展槽的自由函数（对齐视频 `videoBackendCatalog` 先例）。
//! * **渲染层**（[`NavDisplay`] / [`NavDisplay::show`]）：`NavDisplay` 接收显式
//!   `(x, y, w, h)`（rustmp 无布局树，参照 `DockArea` / 视频控件先例），转场经
//!   `rustmp-runtime` 的绘制变换栈（[`Composer::withTransform`]）施加 fade + slide +
//!   scale；对话框场景走行内叠层（遮罩 + 居中面板 + 点击遮罩 dismiss），交互经 [`NavUi`]
//!   会话对象（对齐 `DockState` / `VideoUi`）。
//!
//! 与上游的结构差异：
//! - `NavDisplay` 用构建器表达默认参数（Rust 无默认实参）；
//! - **无布局树 / viewport**：转场 pivot 取 `(x, y, w, h)` 矩形中心，滑动位移 = 矩形宽高 ×
//!   `distance`；
//! - **无平台 Dialog**：对话框场景在 `NavDisplay` 矩形内叠层渲染，[`DialogProperties`]
//!   仅作 dismiss 行为开关（点击遮罩 / 返回键）；
//! - **`DrawCmd::Image` 不参与淡出**（见 `DrawTransform` 文档）：含位图的场景转场仅
//!   平移 / 缩放不淡出；
//! - 转场进度用「场景代际」计数器翻转 target 驱动 `animateFloatAsStateWith` 出 0→1，
//!   不构造底层 `Animatable`。

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::fmt::Debug;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::rc::Rc;

use rustmp_animation::prelude::{animateFloatAsStateWith, tween, FAST_OUT_SLOW_IN_EASING};
use rustmp_foundation::{PointerButton, PointerEvent, PointerRegion, PointerRouter};
use rustmp_runtime::prelude::*;
use rustmp_runtime::runtime::{Composer, DrawTransform};
use rustmp_ui::window::DialogProperties;

// ══════════════════════════ NavKey ══════════════════════════

/// 导航键标记 —— Compose `NavKey`。
///
/// 要求 `Eq + Hash`：栈内容既用于 `remember` 位置身份哈希，也会在空栈 / 重复键等
/// 边界上比较。`Debug` 用于默认 content_key（`"<type>:<value>"`）。
pub trait NavKey: Clone + PartialEq + Eq + Hash + Debug + 'static {}

impl<T> NavKey for T where T: Clone + PartialEq + Eq + Hash + Debug + 'static {}

/// `NavEntry` 的默认 content_key —— Compose `default_content_key`。
pub fn default_content_key<K: NavKey>(key: &K) -> String {
    format!("{}:{:?}", std::any::type_name_of_val(key), key)
}

// ══════════════════════════ 元数据 ══════════════════════════

/// 类型化元数据键：`metadata.get(&TRANSITION_KEY)` 直接得到 `NavTransition`，无需 `as?`。
pub struct NavMetadataKey<T> {
    name: &'static str,
    _marker: PhantomData<fn() -> T>,
}

impl<T> NavMetadataKey<T> {
    pub const fn new(name: &'static str) -> Self {
        Self { name, _marker: PhantomData }
    }
}

impl<T> Clone for NavMetadataKey<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for NavMetadataKey<T> {}

/// `NavEntry.metadata` —— 键值对集合（转场规格 / 对话框属性）。
#[derive(Clone, Default)]
pub struct NavMetadata {
    entries: Vec<(&'static str, Rc<dyn Any>)>,
}

impl NavMetadata {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 写入（同名键覆盖）。链式：`NavMetadata::new().with(&DIALOG_KEY, props)`。
    pub fn with<T: Clone + 'static>(mut self, key: &NavMetadataKey<T>, value: T) -> Self {
        let value: Rc<dyn Any> = Rc::new(value);
        match self.entries.iter_mut().find(|(name, _)| *name == key.name) {
            Some(slot) => slot.1 = value,
            None => self.entries.push((key.name, value)),
        }
        self
    }

    pub fn get<T: Clone + 'static>(&self, key: &NavMetadataKey<T>) -> Option<T> {
        self.entries
            .iter()
            .find(|(name, _)| *name == key.name)
            .and_then(|(_, value)| value.downcast_ref::<T>().cloned())
    }
}

impl Debug for NavMetadata {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.entries.iter().map(|(name, _)| name)).finish()
    }
}

/// 转场规格（Scene 元数据）。
pub const TRANSITION_KEY: NavMetadataKey<NavTransition> =
    NavMetadataKey::new("navigation3.transition");
/// 返回转场规格（Scene 元数据）。
pub const POP_TRANSITION_KEY: NavMetadataKey<NavTransition> =
    NavMetadataKey::new("navigation3.pop_transition");
/// 对话框属性（`DialogSceneStrategy` 的触发键）。
pub const DIALOG_KEY: NavMetadataKey<DialogProperties> = NavMetadataKey::new("navigation3.dialog");

/// `transition_spec(...)` —— 把转场规格包成 entry 元数据。
pub fn transition_metadata(t: NavTransition) -> NavMetadata {
    NavMetadata::new().with(&TRANSITION_KEY, t)
}

/// `pop_transition_spec(...)` —— 把返回转场规格包成 entry 元数据。
pub fn pop_transition_metadata(t: NavTransition) -> NavMetadata {
    NavMetadata::new().with(&POP_TRANSITION_KEY, t)
}

/// `dialog(properties)` —— 把对话框属性包成 entry 元数据（触发 `DialogSceneStrategy`）。
pub fn dialog_metadata(properties: DialogProperties) -> NavMetadata {
    NavMetadata::new().with(&DIALOG_KEY, properties)
}

// ══════════════════════════ NavEntry ══════════════════════════

/// 栈上的一项 —— Compose `NavEntry`。内容闭包接收 `&K`（详情页按 id 渲染）。
pub struct NavEntry<K: NavKey> {
    /// 栈身份（导航参数）。
    pub key: K,
    /// 组合身份（`remember` / 转场按它匹配；同 key 可配不同 content_key）。
    pub content_key: String,
    /// 类型化元数据（转场 / 对话框）。
    pub metadata: NavMetadata,
    content: Rc<dyn Fn(&K)>,
}

impl<K: NavKey> Clone for NavEntry<K> {
    fn clone(&self) -> Self {
        Self {
            key: self.key.clone(),
            content_key: self.content_key.clone(),
            metadata: self.metadata.clone(),
            content: self.content.clone(),
        }
    }
}

impl<K: NavKey> NavEntry<K> {
    /// 默认 content_key（`"<type>:<Debug>"`）。
    pub fn new(key: K, content: impl Fn(&K) + 'static) -> Self {
        let content_key = default_content_key(&key);
        Self { key, content_key, metadata: NavMetadata::new(), content: Rc::new(content) }
    }

    /// 显式 content_key（同 key 值的多个视图身份）与元数据。
    pub fn with(
        key: K,
        content_key: impl Into<String>,
        metadata: NavMetadata,
        content: impl Fn(&K) + 'static,
    ) -> Self {
        Self { key, content_key: content_key.into(), metadata, content: Rc::new(content) }
    }

    pub fn metadata(mut self, metadata: NavMetadata) -> Self {
        self.metadata = metadata;
        self
    }

    pub fn content_key(mut self, content_key: impl Into<String>) -> Self {
        self.content_key = content_key.into();
        self
    }

    /// 组合内容 —— Compose `NavEntry.Content()`。
    pub fn Content(&self) {
        (self.content)(&self.key);
    }
}

// ══════════════════════════ 回退栈 ══════════════════════════

/// 导航回退栈 —— Compose `NavBackStack<T>`：`MutableState<Vec<K>>` 的 Copy 句柄。
pub struct NavBackStack<K: NavKey> {
    state: MutableState<Vec<K>>,
}

impl<K: NavKey> Copy for NavBackStack<K> {}
impl<K: NavKey> Clone for NavBackStack<K> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K: NavKey> NavBackStack<K> {
    /// 组合外创建（测试 / 应用级建模）；组合内优先 [`remember_nav_back_stack`]。
    /// 注意：`MutableState` 必须在 `ComposeContext::new()` 之后创建。
    pub fn new(initial: Vec<K>) -> Self {
        Self { state: mutableStateOf(initial) }
    }

    /// 从已有状态句柄构造。
    pub fn fromState(state: MutableState<Vec<K>>) -> Self {
        Self { state }
    }

    /// 底层状态句柄（供 NavDisplay 之外按需登记依赖）。
    pub fn state(&self) -> MutableState<Vec<K>> {
        self.state
    }

    /// 响应式读：当前栈快照（注册组合依赖 —— 栈变即重组）。
    pub fn entries(&self) -> Vec<K> {
        self.state.get()
    }

    /// 非响应式读（回调 / 清理器里判断当前状态用）。
    pub fn entries_unregistered(&self) -> Vec<K> {
        self.state.peek()
    }

    pub fn len(&self) -> usize {
        self.entries().len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries().is_empty()
    }

    pub fn last(&self) -> Option<K> {
        self.entries().last().cloned()
    }

    pub fn contains(&self, key: &K) -> bool {
        self.entries().iter().any(|k| k == key)
    }

    /// 入栈（对齐 `MutableList.add`）。
    pub fn push(&self, key: K) {
        self.state.update(|stack| stack.push(key));
    }

    /// 弹栈（对齐 `remove_last_or_null`）。
    pub fn pop(&self) -> Option<K> {
        let mut popped = None;
        self.state.update(|stack| popped = stack.pop());
        popped
    }

    /// 移除指定键（对齐 `MutableList.remove`），返回是否移除。
    pub fn remove(&self, key: &K) -> bool {
        let mut removed = false;
        self.state.update(|stack| {
            if let Some(at) = stack.iter().position(|k| k == key) {
                stack.remove(at);
                removed = true;
            }
        });
        removed
    }

    /// 整体替换栈内容（深链 / 恢复状态用）。
    pub fn set(&self, entries: Vec<K>) {
        self.state.set(entries);
    }

    pub fn clear(&self) {
        self.state.set(Vec::new());
    }
}

/// 组合内创建并记住回退栈 —— Compose `remember_nav_back_stack`。
pub fn remember_nav_back_stack<K: NavKey>(initial: Vec<K>) -> NavBackStack<K> {
    let state = remember(move || mutableStateOf(initial));
    NavBackStack { state }
}

// ══════════════════════════ 提供器 ══════════════════════════

/// 键 → entry 的提供器 —— Compose `entry_provider { ... }` 的返回值（Rust 惯用 `match`）。
#[derive(Clone)]
pub struct EntryProvider<K: NavKey> {
    provide: Rc<dyn Fn(&K) -> NavEntry<K>>,
}

impl<K: NavKey> EntryProvider<K> {
    pub fn new(provide: impl Fn(&K) -> NavEntry<K> + 'static) -> Self {
        Self { provide: Rc::new(provide) }
    }

    pub fn provide(&self, key: &K) -> NavEntry<K> {
        (self.provide)(key)
    }
}

/// `entry_provider(...)` —— 由闭包构造提供器。
pub fn entry_provider<K: NavKey>(
    provide: impl Fn(&K) -> NavEntry<K> + 'static,
) -> EntryProvider<K> {
    EntryProvider::new(provide)
}

// ══════════════════════════ 装饰器 ══════════════════════════

/// entry 装饰器 —— Compose `NavEntryDecorator`。
///
/// `decorate` 包裹一个 entry 的完整组合内容（须在内部调用 `inner()`）；列表首个最外层。
/// `on_pop` 在该 entry 的 content_key 从栈消失、且其组合内容退出时触发。
#[derive(Clone)]
pub struct NavEntryDecorator<K: NavKey> {
    on_pop: Rc<dyn Fn(&K)>,
    decorate: Rc<dyn Fn(&NavEntry<K>, Rc<dyn Fn()>)>,
}

impl<K: NavKey> NavEntryDecorator<K> {
    pub fn new(decorate: impl Fn(&NavEntry<K>, Rc<dyn Fn()>) + 'static) -> Self {
        Self { on_pop: Rc::new(|_| {}), decorate: Rc::new(decorate) }
    }

    pub fn on_pop(mut self, on_pop: impl Fn(&K) + 'static) -> Self {
        self.on_pop = Rc::new(on_pop);
        self
    }
}

/// 把装饰器链套到 entry 上：首个装饰器最外层，最内层是 entry 自身内容 + `on_pop` 清理。
fn decorate_entry<K: NavKey>(
    entry: &NavEntry<K>,
    decorators: &[NavEntryDecorator<K>],
    stack: NavBackStack<K>,
) -> NavEntry<K> {
    let mut content: Rc<dyn Fn(&K)> = entry.content.clone();
    if !decorators.is_empty() {
        // 最内层先补 on_pop 清理：内容退出组合时，若该 key 已不在栈中（真被弹出）逐个回调。
        let pop_key = entry.key.clone();
        let pop_decorators = decorators.to_vec();
        let effect_key = hash_str(&entry.content_key);
        let raw = content.clone();
        content = Rc::new(move |k: &K| {
            let st = stack;
            let live_key = pop_key.clone();
            let ds = pop_decorators.clone();
            disposableEffectUnit(&[effect_key], move || {
                if !st.entries_unregistered().iter().any(|kk| kk == &live_key) {
                    for d in &ds {
                        (d.on_pop)(&live_key);
                    }
                }
            });
            (raw)(k);
        });
        // 由内向外逐层包裹：装饰器顺序 [d0, d1] ⇒ d0 最外层。
        for d in decorators.iter().rev() {
            let decorator = d.clone();
            let previous = content.clone();
            let display = NavEntry {
                key: entry.key.clone(),
                content_key: entry.content_key.clone(),
                metadata: entry.metadata.clone(),
                content: previous.clone(),
            };
            content = Rc::new(move |k: &K| {
                let key = k.clone();
                let prev = previous.clone();
                let inner: Rc<dyn Fn()> = Rc::new(move || (prev)(&key));
                (decorator.decorate)(&display, inner);
            });
        }
    }
    NavEntry {
        key: entry.key.clone(),
        content_key: entry.content_key.clone(),
        metadata: entry.metadata.clone(),
        content,
    }
}

// ══════════════════════════ 转场 ══════════════════════════

/// 内置转场样式。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NavTransitionKind {
    /// 淡入淡出（默认）。
    Fade,
    /// 新页面从 End（右）滑入 —— 前进。
    SlideFromEnd,
    /// 新页面从 Start（左）滑入 —— 返回。
    SlideFromStart,
    /// 新页面从底部升起（底部弹层语义）。
    SlideFromBottom,
    /// 缩放 + 淡入。
    Scale,
}

/// 场景转场规格 —— `enter` / `exit` 描述新旧场景在进度 `p ∈ [0,1]` 时的
/// `(alpha, scale, tx, ty)`；几何量按视口比例（`distance`）给。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavTransition {
    pub kind: NavTransitionKind,
    pub duration_secs: f32,
    /// 位移距离占视口的比例（仅滑动类使用）。
    pub distance: f32,
}

impl Default for NavTransition {
    fn default() -> Self {
        Self::fade()
    }
}

impl NavTransition {
    pub fn fade() -> Self {
        Self { kind: NavTransitionKind::Fade, duration_secs: 0.25, distance: 0.25 }
    }

    pub fn slide_from_end() -> Self {
        Self { kind: NavTransitionKind::SlideFromEnd, ..Self::fade() }
    }

    pub fn slide_from_start() -> Self {
        Self { kind: NavTransitionKind::SlideFromStart, ..Self::fade() }
    }

    pub fn slide_from_bottom() -> Self {
        Self { kind: NavTransitionKind::SlideFromBottom, ..Self::fade() }
    }

    pub fn scale() -> Self {
        Self { kind: NavTransitionKind::Scale, ..Self::fade() }
    }

    pub fn duration(mut self, secs: f32) -> Self {
        self.duration_secs = secs.max(0.0);
        self
    }

    pub fn distance(mut self, fraction: f32) -> Self {
        self.distance = fraction.clamp(0.0, 1.0);
        self
    }

    /// 新场景视觉参数：(alpha, scale, tx, ty)。`vw/vh` 为视口（NavDisplay 矩形）宽高。
    pub fn enter(&self, p: f32, vw: f32, vh: f32) -> (f32, f32, f32, f32) {
        let p = p.clamp(0.0, 1.0);
        let dx = vw * self.distance;
        let dy = vh * self.distance;
        match self.kind {
            NavTransitionKind::Fade => (p, 1.0, 0.0, 0.0),
            NavTransitionKind::SlideFromEnd => (1.0, 1.0, dx * (1.0 - p), 0.0),
            NavTransitionKind::SlideFromStart => (1.0, 1.0, -dx * (1.0 - p), 0.0),
            NavTransitionKind::SlideFromBottom => (1.0, 1.0, 0.0, dy * (1.0 - p)),
            NavTransitionKind::Scale => (p, 0.92 + 0.08 * p, 0.0, 0.0),
        }
    }

    /// 旧场景视觉参数：(alpha, scale, tx, ty)。
    pub fn exit(&self, p: f32, vw: f32, vh: f32) -> (f32, f32, f32, f32) {
        let p = p.clamp(0.0, 1.0);
        let dx = vw * self.distance;
        let dy = vh * self.distance;
        match self.kind {
            NavTransitionKind::Fade => (1.0 - p, 1.0, 0.0, 0.0),
            NavTransitionKind::SlideFromEnd => (1.0, 1.0, -dx * 0.3 * p, 0.0),
            NavTransitionKind::SlideFromStart => (1.0, 1.0, dx * 0.3 * p, 0.0),
            NavTransitionKind::SlideFromBottom => (1.0, 1.0, 0.0, dy * 0.3 * p),
            NavTransitionKind::Scale => (1.0 - p, 1.0 - 0.04 * p, 0.0, 0.0),
        }
    }
}

// ══════════════════════════ Scene ══════════════════════════

/// 一次「当前可见内容」的描述 —— Compose `Scene` + `OverlayScene`。
#[derive(Clone)]
pub struct Scene<K: NavKey> {
    /// 场景身份（entry 内容指纹）：`remember` 作用域 / 转场都按它匹配。
    pub key: u64,
    /// 场景元数据，默认取最后一个 entry 的元数据。
    pub metadata: NavMetadata,
    entries: Rc<Vec<NavEntry<K>>>,
    content: Rc<dyn Fn()>,
    overlaid: Option<Rc<Vec<NavEntry<K>>>>,
    dialog: Option<DialogProperties>,
    dismiss: Option<Rc<dyn Fn()>>,
}

impl<K: NavKey> Scene<K> {
    /// 由 entry 列表 + 组合内容构造场景（自定义 `SceneStrategy` 用）。
    pub fn new(entries: Vec<NavEntry<K>>, content: impl Fn() + 'static) -> Self {
        let key = scene_fingerprint(&entries);
        let metadata = entries.last().map(|entry| entry.metadata.clone()).unwrap_or_default();
        Self {
            key,
            metadata,
            entries: Rc::new(entries),
            content: Rc::new(content),
            overlaid: None,
            dialog: None,
            dismiss: None,
        }
    }

    pub fn with_metadata(mut self, metadata: NavMetadata) -> Self {
        self.metadata = metadata;
        self
    }

    /// 标记为覆盖层：`overlaid` 是它下面继续计算的 entry 列表（不能为空）。
    pub fn as_overlay(mut self, overlaid: Vec<NavEntry<K>>) -> Self {
        self.overlaid = Some(Rc::new(overlaid));
        self
    }

    /// 标记为对话框场景（配合 `.as_overlay`）。
    pub fn with_dialog(mut self, properties: DialogProperties, dismiss: impl Fn() + 'static) -> Self {
        self.dialog = Some(properties);
        self.dismiss = Some(Rc::new(dismiss));
        self
    }

    pub fn entries(&self) -> &[NavEntry<K>] {
        &self.entries
    }

    /// 覆盖层下方仍需计算的 entry；`None` 表示普通场景。
    pub fn overlaid_entries(&self) -> Option<&[NavEntry<K>]> {
        self.overlaid.as_ref().map(|entries| entries.as_slice())
    }

    pub fn is_overlay(&self) -> bool {
        self.overlaid.is_some()
    }

    pub fn is_dialog(&self) -> bool {
        self.dialog.is_some()
    }

    pub fn dialog_properties(&self) -> Option<DialogProperties> {
        self.dialog
    }

    /// 对话框被请求关闭时的回调（点击遮罩 / 返回键）。
    pub(crate) fn dismiss_callback(&self) -> Option<Rc<dyn Fn()>> {
        self.dismiss.clone()
    }

    /// 组合场景内容 —— Compose `Scene.content()`。
    pub fn content(&self) {
        (self.content)();
    }
}

impl<K: NavKey> Debug for Scene<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scene")
            .field("key", &self.key)
            .field("entries", &self.entries.len())
            .field("overlay", &self.is_overlay())
            .field("dialog", &self.dialog.is_some())
            .finish()
    }
}

fn scene_fingerprint<K: NavKey>(entries: &[NavEntry<K>]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for entry in entries {
        entry.content_key.hash(&mut hasher);
        format!("{:?}", entry.key).hash(&mut hasher);
    }
    hasher.finish() | 1 // 0 留给「无场景」
}

// ══════════════════════════ 场景策略 ══════════════════════════

/// 策略作用域 —— Compose `SceneStrategyScope`（暴露 `on_back` 与上一轮 entry）。
#[derive(Clone)]
pub struct SceneStrategyScope<K: NavKey> {
    pub on_back: Rc<dyn Fn()>,
    pub previous_entries: Rc<Vec<NavEntry<K>>>,
}

impl<K: NavKey> SceneStrategyScope<K> {
    pub fn on_back(&self) {
        (self.on_back)();
    }
}

/// entry 列表 → 场景 —— Compose `SceneStrategy`。返回 `None` 交给下一个策略。
#[derive(Clone)]
pub struct SceneStrategy<K: NavKey> {
    calculate: Rc<dyn Fn(&[NavEntry<K>], &SceneStrategyScope<K>) -> Option<Scene<K>>>,
}

impl<K: NavKey> SceneStrategy<K> {
    pub fn new(
        calculate: impl Fn(&[NavEntry<K>], &SceneStrategyScope<K>) -> Option<Scene<K>> + 'static,
    ) -> Self {
        Self { calculate: Rc::new(calculate) }
    }

    pub fn calculate_scene(
        &self,
        entries: &[NavEntry<K>],
        scope: &SceneStrategyScope<K>,
    ) -> Option<Scene<K>> {
        (self.calculate)(entries, scope)
    }
}

/// 单窗格策略 —— 整组 entry 一个场景，内容只组合最后一个 entry。
pub fn SinglePaneSceneStrategy<K: NavKey>() -> SceneStrategy<K> {
    SceneStrategy::new(|entries, _scope| {
        let last = entries.last()?.clone();
        let content_entry = last.clone();
        let all = entries.to_vec();
        Some(Scene::new(all, move || content_entry.Content()))
    })
}

/// 对话框策略 —— 栈顶 entry 带 [`DIALOG_KEY`] 且 len ≥ 2 时产生对话框覆盖层。
pub fn DialogSceneStrategy<K: NavKey>() -> SceneStrategy<K> {
    SceneStrategy::new(|entries, scope| {
        let last = entries.last()?;
        let properties = last.metadata.get(&DIALOG_KEY)?;
        if entries.len() < 2 {
            // 只剩对话框自己：没有可覆盖的场景，按普通单页渲染更符合直觉。
            return None;
        }
        let overlaid = entries[..entries.len() - 1].to_vec();
        let top = last.clone();
        let content_entry = top.clone();
        let dismiss = scope.on_back.clone();
        Some(
            Scene::new(vec![top], move || content_entry.Content())
                .as_overlay(overlaid)
                .with_dialog(properties, move || dismiss()),
        )
    })
}

// ══════════════════════════ SceneState ══════════════════════════

/// 由栈 + 策略计算的场景集合 —— Compose `SceneState`。
#[derive(Clone)]
pub struct SceneState<K: NavKey> {
    /// 本轮参与计算的 entry（已套装饰器）。
    pub entries: Vec<NavEntry<K>>,
    /// 覆盖在当前场景之上的场景（含对话框覆盖层），按「自顶向下」的发现顺序排列。
    pub overlay_scenes: Vec<Scene<K>>,
    /// 覆盖链最底层的基础场景（自 `entries` 反复下钻到无覆盖层得到，主层渲染基准）。
    pub current_scene: Scene<K>,
    /// 上一轮仍在显示、本轮不再需要的场景（转场退出用）。
    pub previous_scenes: Vec<Scene<K>>,
}

/// 计算场景状态：反复对「覆盖层以下的 entry」应用策略，直到得到非覆盖场景。
pub fn calculate_scene_state<K: NavKey>(
    entries: Vec<NavEntry<K>>,
    strategies: &[SceneStrategy<K>],
    previous: Option<&SceneState<K>>,
    scope: &SceneStrategyScope<K>,
) -> SceneState<K> {
    let mut all_scenes = vec![provide_scene(strategies, &entries, scope)];
    loop {
        let Some(overlaid) =
            all_scenes.last().and_then(|scene| scene.overlaid_entries())
        else {
            break;
        };
        if overlaid.is_empty() {
            break;
        }
        let overlaid = overlaid.to_vec();
        all_scenes.push(provide_scene(strategies, &overlaid, scope));
    }
    let current_scene = all_scenes.pop().expect("calculate_scene_state: 至少一个场景");

    let mut previous_scenes = Vec::new();
    if let Some(prev) = previous {
        let mut candidates = prev.previous_scenes.clone();
        candidates.push(prev.current_scene.clone());
        for scene in candidates {
            let still_covered = scene.entries().iter().all(|entry| {
                current_scene
                    .entries()
                    .iter()
                    .any(|current| current.content_key == entry.content_key)
            });
            if !still_covered && scene.key != current_scene.key {
                previous_scenes.push(scene);
            }
        }
    }

    SceneState { entries, overlay_scenes: all_scenes, current_scene, previous_scenes }
}

fn provide_scene<K: NavKey>(
    strategies: &[SceneStrategy<K>],
    entries: &[NavEntry<K>],
    scope: &SceneStrategyScope<K>,
) -> Scene<K> {
    for strategy in strategies {
        if let Some(scene) = strategy.calculate_scene(entries, scope) {
            return scene;
        }
    }
    // 兜底单窗格。
    if let Some(scene) = SinglePaneSceneStrategy().calculate_scene(entries, scope) {
        return scene;
    }
    panic!("NavDisplay: 没有任何场景策略能处理当前 entry 列表（栈空？）");
}

// ══════════════════════════ 返回分发 ══════════════════════════

/// 一个已登记的返回处理项。`alive` 让失效条目在下次派发前被清理，无需显式反注册。
#[derive(Clone)]
struct BackEntry {
    token: u64,
    callback: Rc<dyn Fn()>,
    alive: Rc<Cell<bool>>,
}

fn back_stack() -> std::rc::Rc<std::cell::RefCell<Vec<BackEntry>>> {
    extension::<Vec<BackEntry>>()
}

/// 返回键（Escape / 系统返回）派发到最上层导航显示：取 `token` 最大的存活条目回调。
///
/// 返回 `true` 表示已消费。对话框打开时其 dismiss（也走 `on_back`）的 token 通常最大，
/// 故返回键先关对话框。
pub fn dispatch_back() -> bool {
    let callback = {
        let handle = back_stack();
        let mut stack = handle.borrow_mut();
        stack.retain(|entry| entry.alive.get());
        stack.iter().max_by_key(|entry| entry.token).map(|entry| entry.callback.clone())
    };
    match callback {
        Some(callback) => {
            callback();
            true
        }
        None => false,
    }
}

/// 登记一个返回处理项（同一 token 只刷新回调，保持多 NavDisplay 的层级顺序稳定）。
fn register_back(token: u64, callback: Rc<dyn Fn()>, alive: Rc<Cell<bool>>) {
    let handle = back_stack();
    let mut stack = handle.borrow_mut();
    stack.retain(|entry| entry.alive.get());
    if let Some(existing) = stack.iter_mut().find(|entry| entry.token == token) {
        existing.callback = callback;
        existing.alive = alive;
        return;
    }
    stack.push(BackEntry { token, callback, alive });
}

/// 反注册（作用域销毁时调用）。
fn unregister_back(token: u64) {
    back_stack().borrow_mut().retain(|entry| entry.token != token);
}

// ══════════════════════════ NavUi 会话 ══════════════════════════

// region 编码：id = kind << 32 | payload（对齐 DockState / VideoUi）。
const RG_SCRIM: u64 = 1; // 对话框遮罩：点击（面板外）触发 dismiss
const RG_PANEL: u64 = 2; // 对话框面板：吞掉点击，避免误 dismiss

#[inline]
fn rg(kind: u64, payload: u64) -> u64 {
    (kind << 32) | (payload & 0xFFFF_FFFF)
}
#[inline]
fn rg_kind(region: u64) -> u64 {
    region >> 32
}

/// `NavUi` 会话的内部共享状态。
struct NavUiInner {
    router: RefCell<PointerRouter>,
    pending: RefCell<Vec<PointerRegion>>,
    /// 当前对话框场景的 dismiss 回调（组合期写入，遮罩点击时触发）。
    dismiss: RefCell<Option<Rc<dyn Fn()>>>,
    /// NavDisplay 舞台矩形（组合期写，内容闭包经 `stage()` 读取以定位）。
    stage: Cell<(f32, f32, f32, f32)>,
    /// 对话框面板矩形（组合期写，对话框内容闭包经 `panelRect()` 读取以居中）。
    panel: Cell<(f32, f32, f32, f32)>,
}

/// 导航 UI 会话：宿主创建并持有，[`Clone`] 共享内部状态（对齐 `DockState` / `VideoUi`）。
///
/// * 组合期：[`NavDisplay::show`] 调用 `beginFrame` → 渲染并 `pushRegion` → `commitFrame`；
///   同时把舞台 / 面板矩形与当前 dismiss 写入，供内容闭包读取；
/// * 事件期：宿主把窗口指针事件转发进 `pointerDown` / `pointerUp`（`NavDisplay` 页可见才转发）；
///   遮罩点击触发当前场景 dismiss。
#[derive(Clone)]
pub struct NavUi {
    inner: Rc<NavUiInner>,
}

impl NavUi {
    /// 创建导航 UI 会话（组合外安全：不创建 `MutableState`）。
    pub fn new() -> Self {
        NavUi {
            inner: Rc::new(NavUiInner {
                router: RefCell::new(PointerRouter::new()),
                pending: RefCell::new(Vec::new()),
                dismiss: RefCell::new(None),
                stage: Cell::new((0.0, 0.0, 0.0, 0.0)),
                panel: Cell::new((0.0, 0.0, 0.0, 0.0)),
            }),
        }
    }

    // ── 组合期：区域表三段式 ──

    fn beginFrame(&self) {
        self.inner.pending.borrow_mut().clear();
        *self.inner.dismiss.borrow_mut() = None;
    }

    fn pushRegion(&self, region: PointerRegion) {
        self.inner.pending.borrow_mut().push(region);
    }

    fn commitFrame(&self) {
        let regions = std::mem::take(&mut *self.inner.pending.borrow_mut());
        self.inner.router.borrow_mut().setRegions(regions);
    }

    /// 组合期记录舞台矩形（内容闭包经 [`stage`](Self::stage) 读取）。
    fn setStage(&self, rect: (f32, f32, f32, f32)) {
        self.inner.stage.set(rect);
    }

    /// 内容闭包读取舞台矩形 `(x, y, w, h)`。
    pub fn stage(&self) -> (f32, f32, f32, f32) {
        self.inner.stage.get()
    }

    /// 组合期记录对话框面板矩形（对话框内容经 [`panelRect`](Self::panelRect) 居中）。
    fn setPanel(&self, rect: (f32, f32, f32, f32)) {
        self.inner.panel.set(rect);
    }

    /// 对话框内容读取面板矩形 `(x, y, w, h)`。
    pub fn panelRect(&self) -> (f32, f32, f32, f32) {
        self.inner.panel.get()
    }

    fn setDismiss(&self, dismiss: Rc<dyn Fn()>) {
        *self.inner.dismiss.borrow_mut() = Some(dismiss);
    }

    // ── 事件入口（宿主转发 WindowEvent）──

    /// 按下。
    pub fn pointerDown(&self, button: PointerButton, x: f32, y: f32) {
        let events = self.inner.router.borrow_mut().pointerDown(button, x, y);
        self.dispatch(&events);
    }

    /// 移动（nav3 无悬停语义，仅透传给路由器维护 hover 状态）。
    pub fn pointerMove(&self, x: f32, y: f32) {
        let events = self.inner.router.borrow_mut().pointerMove(x, y);
        self.dispatch(&events);
    }

    /// 抬起（单击判定：命中遮罩触发 dismiss）。
    pub fn pointerUp(&self, button: PointerButton, x: f32, y: f32) {
        let events = self.inner.router.borrow_mut().pointerUp(button, x, y);
        self.dispatch(&events);
    }

    /// 命中测试（供宿主查询；z 序最大者优先）。
    pub fn hitTest(&self, x: f32, y: f32) -> Option<u64> {
        self.inner.router.borrow().hitTest(x, y)
    }

    /// 强制复位（窗口失焦）。
    pub fn cancelPointer(&self) {
        let events = self.inner.router.borrow_mut().cancelAll();
        self.dispatch(&events);
    }

    fn dispatch(&self, events: &[PointerEvent]) {
        for ev in events {
            if let PointerEvent::Click { region, .. } = *ev {
                if rg_kind(region) == RG_SCRIM {
                    if let Some(dismiss) = self.inner.dismiss.borrow().clone() {
                        dismiss();
                    }
                }
            }
        }
    }
}

impl Default for NavUi {
    fn default() -> Self {
        Self::new()
    }
}

// ══════════════════════════ NavDisplay ══════════════════════════

/// 主层转场追踪（非响应式容器：只在场景身份变化时改写，随后驱动动画）。
struct NavMotion<K: NavKey> {
    main_key: Option<u64>,
    main_scene: Option<Scene<K>>,
    outgoing: Option<Scene<K>>,
    spec: NavTransition,
    stack_len: usize,
    initialized: bool,
    /// 场景代际：每次主层场景身份变化 +1，翻转 `animateFloatAsStateWith` target 驱动 0→1。
    generation: u32,
}

impl<K: NavKey> NavMotion<K> {
    fn new() -> Self {
        Self {
            main_key: None,
            main_scene: None,
            outgoing: None,
            spec: NavTransition::fade(),
            stack_len: 0,
            initialized: false,
            generation: 0,
        }
    }
}

/// `NavDisplay(stack, x, y, w, h)` —— 构建器入口（缺失参数用默认值）。
pub fn NavDisplay<K: NavKey>(
    stack: NavBackStack<K>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> NavDisplayBuilder<K> {
    NavDisplayBuilder {
        stack,
        x,
        y,
        w,
        h,
        provider: None,
        decorators: Vec::new(),
        strategies: vec![SinglePaneSceneStrategy()],
        transition: NavTransition::fade(),
        pop_transition: NavTransition::fade(),
        on_back: None,
        ui: None,
    }
}

/// `NavDisplay` 构建器（Rust 无默认实参，链式表达可选项）。
pub struct NavDisplayBuilder<K: NavKey> {
    stack: NavBackStack<K>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    provider: Option<Rc<dyn Fn(&K) -> NavEntry<K>>>,
    decorators: Vec<NavEntryDecorator<K>>,
    strategies: Vec<SceneStrategy<K>>,
    transition: NavTransition,
    pop_transition: NavTransition,
    on_back: Option<Rc<dyn Fn()>>,
    ui: Option<NavUi>,
}

impl<K: NavKey> NavDisplayBuilder<K> {
    /// 键 → entry（必需）。
    pub fn entry_provider(mut self, provide: impl Fn(&K) -> NavEntry<K> + 'static) -> Self {
        self.provider = Some(Rc::new(provide));
        self
    }

    /// 装饰器链（首个最外层）；默认空 = 直接组合 entry 内容。
    pub fn decorators(mut self, decorators: Vec<NavEntryDecorator<K>>) -> Self {
        self.decorators = decorators;
        self
    }

    /// 场景策略（自左向右尝试；默认 `[SinglePaneSceneStrategy]`）。
    pub fn scene_strategies(mut self, strategies: Vec<SceneStrategy<K>>) -> Self {
        self.strategies = strategies;
        self
    }

    /// 前进转场（未在 entry 元数据里覆盖时使用）。
    pub fn transition(mut self, transition: NavTransition) -> Self {
        self.transition = transition;
        self
    }

    /// 返回转场（未在 entry 元数据里覆盖时使用）。
    pub fn pop_transition(mut self, transition: NavTransition) -> Self {
        self.pop_transition = transition;
        self
    }

    /// 返回键处理；默认「栈深 > 1 时弹栈」。
    pub fn on_back(mut self, on_back: impl Fn() + 'static) -> Self {
        self.on_back = Some(Rc::new(on_back));
        self
    }

    /// 指针会话（承载遮罩命中 / 舞台与面板矩形）；缺省自建（无事件接线时仅布局）。
    pub fn ui(mut self, ui: NavUi) -> Self {
        self.ui = Some(ui);
        self
    }

    /// 组合显示。
    pub fn show(self) {
        let Self { stack, x, y, w, h, provider, decorators, strategies, transition, pop_transition, on_back, ui } = self;
        let provider = provider.expect("NavDisplay: 必须调用 .entry_provider(...)");
        let ui = ui.unwrap_or_else(NavUi::new);
        let composer = currentComposer();

        let stack_keys = stack.entries();
        assert!(
            !stack_keys.is_empty(),
            "NavDisplay: 回退栈不能为空（导航栈至少保留一个起始目的地）"
        );

        let on_back: Rc<dyn Fn()> = on_back.unwrap_or_else(|| {
            let s = stack;
            Rc::new(move || {
                if s.len() > 1 {
                    s.pop();
                }
            })
        });

        // ── entry + 装饰器 ──
        let entries: Vec<NavEntry<K>> = stack_keys.iter().map(|key| provider(key)).collect();
        let previous_entries: Rc<Vec<NavEntry<K>>> = Rc::new(entries.clone());
        let decorated: Vec<NavEntry<K>> =
            entries.iter().map(|entry| decorate_entry(entry, &decorators, stack)).collect();

        // ── 场景状态（上一轮留在 remember 里，用于 previous_scenes / 转场退出）──
        let previous_state = remember(move || Rc::new(RefCell::new(None::<SceneState<K>>)));
        let scope = SceneStrategyScope { on_back: on_back.clone(), previous_entries };
        let prev_snapshot = previous_state.borrow().clone();
        let state = calculate_scene_state(decorated, &strategies, prev_snapshot.as_ref(), &scope);
        *previous_state.borrow_mut() = Some(state.clone());

        // ── 场景分层：非对话框场景自底向上，最后一个是主层 ──
        let all_scenes: Vec<Scene<K>> = state
            .overlay_scenes
            .iter()
            .cloned()
            .chain(std::iter::once(state.current_scene.clone()))
            .collect();
        let inline_scenes: Vec<Scene<K>> =
            all_scenes.iter().filter(|scene| !scene.is_dialog()).cloned().collect();
        let dialogs: Vec<Scene<K>> =
            all_scenes.iter().filter(|scene| scene.is_dialog()).cloned().collect();
        let main_scene = inline_scenes.last().cloned();
        let below_scenes: Vec<Scene<K>> = inline_scenes
            .get(..inline_scenes.len().saturating_sub(1))
            .map(<[Scene<K>]>::to_vec)
            .unwrap_or_default();

        // ── 转场：主层场景身份变化即重播（首帧不动画）──
        let motion = remember(move || Rc::new(RefCell::new(NavMotion::<K>::new())));
        let spec = {
            let mut m = motion.borrow_mut();
            let new_key = main_scene.as_ref().map(|scene| scene.key);
            if new_key != m.main_key {
                if m.initialized {
                    if let Some(previous) = m.main_scene.clone() {
                        m.outgoing = Some(previous);
                        let is_pop = stack_keys.len() < m.stack_len;
                        let spec = if let Some(scene) = main_scene.as_ref() {
                            scene
                                .metadata
                                .get(if is_pop { &POP_TRANSITION_KEY } else { &TRANSITION_KEY })
                                .unwrap_or(if is_pop { pop_transition } else { transition })
                        } else if is_pop {
                            pop_transition
                        } else {
                            transition
                        };
                        m.spec = spec;
                        m.generation = m.generation.wrapping_add(1);
                    } else {
                        m.outgoing = None;
                    }
                }
                m.main_scene = main_scene.clone();
                m.main_key = new_key;
                m.initialized = true;
            }
            m.stack_len = stack_keys.len();
            m.spec
        };

        // animateFloatAsStateWith(gen) 逐帧从 gen-1 爬向 gen：progress = anim - (gen-1)。
        let gen_f = motion.borrow().generation as f32;
        let anim = animateFloatAsStateWith(
            gen_f,
            tween((spec.duration_secs * 1000.0).round() as i32, 0, FAST_OUT_SLOW_IN_EASING),
            None,
            "nav_transition",
            None,
        )
        .value();
        let progress = (anim - (gen_f - 1.0)).clamp(0.0, 1.0);
        // 动画结束：清掉 outgoing，避免持续渲染已离场场景。
        if progress >= 1.0 {
            let mut m = motion.borrow_mut();
            if m.outgoing.is_some() {
                m.outgoing = None;
            }
        }
        let outgoing = motion.borrow().outgoing.clone();
        // enter / exit 复用同一 spec（pop 时 spec 即 pop_transition）。
        let (enter_alpha, enter_scale, enter_tx, enter_ty) = spec.enter(progress, w, h);
        let (exit_alpha, exit_scale, exit_tx, exit_ty) =
            if outgoing.is_some() { spec.exit(progress, w, h) } else { (1.0, 1.0, 0.0, 0.0) };

        // ── 返回键登记（同一 token 每次组合只刷新回调）──
        let back_token = remember(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1)
                .max(1)
        });
        let alive = remember(|| Rc::new(Cell::new(true)));
        register_back(back_token, on_back.clone(), alive.clone());
        disposableEffectUnit(&[back_token], move || {
            alive.set(false);
            unregister_back(back_token);
        });

        // ── 渲染 ──
        let cx = x + w * 0.5;
        let cy = y + h * 0.5;
        ui.setStage((x, y, w, h));
        ui.beginFrame();

        // 场景图层：keyed 作用域隔离各场景的 remember/effect；withTransform 施加转场。
        let scene_layer = |scene: &Scene<K>, t: DrawTransform| {
            let scope_composer = composer.childScope(scene.key, "nav_scene", composer.changed());
            let content = scene.clone();
            scope_composer.withTransform(t, move || {
                let _guard = enterComposer(scope_composer);
                content.content();
            });
        };

        for scene in below_scenes.iter() {
            scene_layer(scene, DrawTransform::IDENTITY);
        }
        if let Some(outgoing) = outgoing.as_ref() {
            let t = DrawTransform::new(exit_alpha, exit_tx, exit_ty, exit_scale, cx, cy);
            scene_layer(outgoing, t);
        }
        if let Some(scene) = main_scene.as_ref() {
            let t = DrawTransform::new(enter_alpha, enter_tx, enter_ty, enter_scale, cx, cy);
            scene_layer(scene, t);
        }
        for scene in dialogs.iter() {
            dialog_layer(&ui, scene, x, y, w, h);
        }

        ui.commitFrame();
    }
}

/// 对话框图层：矩形内半透明遮罩 + 居中面板 + 遮罩命中 dismiss（rustmp 无平台 Dialog）。
fn dialog_layer<K: NavKey>(ui: &NavUi, scene: &Scene<K>, x: f32, y: f32, w: f32, h: f32) {
    let parent = currentComposer();
    let scope = parent.childScope(scene.key, "nav_dialog", parent.changed());
    let _guard = enterComposer(scope);

    // 遮罩：铺满舞台，z=1（面板内容区域 z 更高，命中优先，不会误 dismiss）。
    fillRect(&scope, x, y, w, h, [0.0, 0.0, 0.0, 0.45]);
    ui.pushRegion(PointerRegion::new(rg(RG_SCRIM, 0), (x, y, w, h)).withZ(1));

    // 居中面板底板（宽度取 80% 上限 360，高度取 55% 上限 240）。
    let pw = (w * 0.8).min(360.0).max(160.0);
    let ph = (h * 0.55).min(240.0).max(120.0);
    let px = x + (w - pw) * 0.5;
    let py = y + (h - ph) * 0.5;
    fillRRect(&scope, px, py, pw, ph, 12.0, [0.16, 0.17, 0.22, 1.0]);
    ui.setPanel((px, py, pw, ph));
    // 面板吞点击区域：z=2（优先于遮罩），内容按钮 z 更高再覆盖。
    ui.pushRegion(PointerRegion::new(rg(RG_PANEL, 0), (px, py, pw, ph)).withZ(2));

    // dismiss 回调：DialogSceneStrategy 里即 scope.on_back（默认弹栈）。
    if let Some(dismiss) = scene.dismiss_callback() {
        ui.setDismiss(dismiss);
    }

    // 场景内容（用户闭包经 ui.panelRect() 居中绘制标题 / 按钮）。
    let content = scene.clone();
    scope.withTransform(DrawTransform::IDENTITY, move || content.content());
}

// ── 绘制原语（DrawCmd 只有 Rect/RRect/Text/Image；本地自由函数避免污染 prelude）──

fn fillRect(c: &Composer, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    c.draw(DrawCmd::Rect { x, y, width: w, height: h, color });
}

fn fillRRect(c: &Composer, x: f32, y: f32, w: f32, h: f32, radius: f32, color: [f32; 4]) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    c.draw(DrawCmd::RRect {
        x,
        y,
        width: w,
        height: h,
        radius: radius.min(w / 2.0).min(h / 2.0),
        color,
    });
}

fn hash_str(value: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

// ══════════════════════════ 单元测试（私有 API：返回分发）══════════════════════════

#[cfg(test)]
mod tests {
    use super::{back_stack, dispatch_back, register_back, unregister_back};
    use std::cell::RefCell;
    use std::rc::Rc;

    /// 返回分发：取 `token` 最大的存活项；同 token 只刷新；失效项派发前被清理。
    /// （单函数串行：多个 `#[test]` 并行共享 runtime 扩展槽中的返回栈会相互干扰。）
    #[test]
    fn dispatch_back_semantics() {
        back_stack().borrow_mut().clear();
        let fired = Rc::new(RefCell::new(Vec::new()));
        let low_alive = Rc::new(std::cell::Cell::new(true));
        let high_alive = Rc::new(std::cell::Cell::new(true));
        let dead_alive = Rc::new(std::cell::Cell::new(false));

        let f = fired.clone();
        register_back(10, Rc::new(move || f.borrow_mut().push(10u32)), low_alive.clone());
        let f = fired.clone();
        register_back(20, Rc::new(move || f.borrow_mut().push(20u32)), high_alive.clone());
        let f = fired.clone();
        // token 最大但已失效：应被 retain 清理，不参与派发。
        register_back(30, Rc::new(move || f.borrow_mut().push(30u32)), dead_alive.clone());

        assert!(dispatch_back());
        assert_eq!(*fired.borrow(), vec![20], "应派发 token 最大的存活项");

        // 关闭最高项后，派发次高。
        high_alive.set(false);
        assert!(dispatch_back());
        assert_eq!(*fired.borrow(), vec![20, 10]);

        // 同 token 重复登记只刷新回调，不新增层级（此时存活仅剩 token 10）。
        let f = fired.clone();
        register_back(10, Rc::new(move || f.borrow_mut().push(110u32)), low_alive.clone());
        assert_eq!(back_stack().borrow().len(), 1, "同 token 不应新增");
        assert!(dispatch_back());
        assert_eq!(*fired.borrow(), vec![20, 10, 110], "同 token 刷新后应派发最新回调");

        // 全部失效 → 未消费。
        low_alive.set(false);
        assert!(!dispatch_back());

        unregister_back(10);
        unregister_back(20);
        unregister_back(30);
    }
}
