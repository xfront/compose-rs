//! Navigation 3 —— 状态驱动的导航栈（对齐 `androidx.navigation3`）。
//!
//! 与 Jetpack Compose 的关系：导航栈是**普通可观察状态**，界面由
//! 「栈 → `NavEntry` 列表 → `Scene` → 组合内容」的纯函数推导而来。没有
//! `NavController` 式的命令对象，也没有路由字符串解析；返回/前进就是对栈做
//! list 操作，组合随状态自动跟进。
//!
//! | navigation3 | 本模块 |
//! |---|---|
//! | `NavKey`（标记接口） | [`NavKey`] trait（`Clone + Eq + Hash + Debug`，空实现兜底） |
//! | `NavBackStack<T>` / `remember_nav_back_stack` | [`NavBackStack`] / [`remember_nav_back_stack`]（`MutableState<Vec<K>>` 句柄，Copy） |
//! | `NavEntry<T>` | [`NavEntry`]（key / content_key / metadata / content） |
//! | `entry_provider { entry<T> { ... } }` | [`entry_provider`]（Rust 惯用 `match` 闭包，返回 `NavEntry`） |
//! | `NavEntryDecorator` + `remember_decorated_nav_entries` | [`NavEntryDecorator`]（在 `NavDisplay` 内按 entry 包裹） |
//! | `Scene` / `OverlayScene` | [`Scene`]（`as_overlay` / `with_dialog` 表示覆盖层） |
//! | `SceneStrategy` / `SinglePaneSceneStrategy` / `DialogSceneStrategy` | [`SceneStrategy`] / [`SinglePaneSceneStrategy`] / [`DialogSceneStrategy`] |
//! | `SceneState` | [`SceneState`]（entries / overlay_scenes / current_scene / previous_scenes） |
//! | `NavDisplay(back_stack, entry_decorator, scene_strategies, transition_spec, on_back)` | [`NavDisplay`] 构建器 + [`NavDisplayBuilder::show`] |
//!
//! 与上游的一处结构差异：`NavDisplay` 用构建器表达默认参数（Rust 无默认实参）：
//!
//! ```ignore
//! let stack = remember_nav_back_stack(vec![Route::Home]);
//! NavDisplay(stack)
//!     .entry_provider(|key| match key { /* -> NavEntry::new(...) */ })
//!     .scene_strategies(vec![DialogSceneStrategy(), SinglePaneSceneStrategy()])
//!     .transition(NavTransition::fade())
//!     .pop_transition(NavTransition::slide_from_start())
//!     .show();
//! ```
//!
//! 边界（相对上游）：
//! - **无 SaveableState 装饰器**：`SinglePane` 只组合当前场景，离开组合的 entry
//!   其 `remember` 状态即释放（上游默认装饰器用 `SaveableStateHolder` 保留）。
//! - `OverlayScene::on_remove`（suspend 退出动画）未实现：覆盖层从栈里消失后立即
//!   退出组合；对话框的关闭走平台 `Dialog` 的即时撤除。
//! - 预测性返回（predictive back）不适用桌面；`PopTransitionKey` 生效，
//!   `PredictivePopTransitionKey` 忽略。
//! - `NavDisplay` 需要外层存在 [`compose_material::OverlayHost`] 才能显示对话框场景。

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::fmt::Debug;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::rc::Rc;

use compose::animation::{Tween, remember_animatable};
use compose::layout::{Alignment, Box as LayoutBox, Modifier, NodeRef, viewport_size};
use compose::runtime::{
    MutableState, current_node, disposable_effect, emit_keyed_scope, mutable_state_of, remember,
    with_runtime,
};
use compose::ui::window::{Dialog as WindowDialog, DialogProperties};

// ══════════════════════════ NavKey ══════════════════════════

/// 导航键标记 —— Compose `NavKey`。
///
/// 要求 `Eq + Hash`：栈内容既用于 `remember` 位置身份哈希，也会在空栈 / 重复键
/// 等边界上比较。`Debug` 用于默认 content_key（`"<type>:<value>"`），因此派生
/// `Debug` 的键在跨帧必须稳定（普通数据类即如此）。
pub trait NavKey: Clone + PartialEq + Eq + Hash + Debug + 'static {}

impl<T> NavKey for T where T: Clone + PartialEq + Eq + Hash + Debug + 'static {}

/// `NavEntry` 的默认 content_key —— Compose `default_content_key`（`"$key:${key::class}"`）。
pub fn default_content_key<K: NavKey>(key: &K) -> String {
    format!("{}:{:?}", std::any::type_name_of_val(key), key)
}

// ══════════════════════════ 元数据 ══════════════════════════

/// 类型化元数据键 —— Compose 里用 `String` 常量 key 的 `metadata: Map<String, Any>`。
///
/// Rust 侧用带类型参数的键代替字符串查表 + 强转：`metadata.get(&TRANSITION_KEY)`
/// 直接得到 `NavTransition`，无需 `as?`。
pub struct NavMetadataKey<T> {
    name: &'static str,
    _marker: PhantomData<fn() -> T>,
}

impl<T> NavMetadataKey<T> {
    pub const fn new(name: &'static str) -> Self {
        Self {
            name,
            _marker: PhantomData,
        }
    }
}

impl<T> Clone for NavMetadataKey<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for NavMetadataKey<T> {}

/// `NavEntry.metadata` —— 键值对集合（覆盖场景：转场规格、对话框属性）。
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

    /// 写入（同名键覆盖）。链式构建：`NavMetadata::new().with(&DIALOG_KEY, props)`。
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
        f.debug_list()
            .entries(self.entries.iter().map(|(name, _)| name))
            .finish()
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

/// 栈上的一项 —— Compose `NavEntry`。
///
/// 内容闭包接收 `&K`（对齐 `@Composable (T) -> Unit`）：脚手架里常见
/// 「详情页按 id 查数据」，把具体键传回去避免全局查栈顶。
pub struct NavEntry<K: NavKey> {
    /// 栈身份（导航参数）。
    pub key: K,
    /// 组合身份（`remember`/转场按它匹配；同 key 可配不同 content_key）。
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
        Self {
            key,
            content_key,
            metadata: NavMetadata::new(),
            content: Rc::new(content),
        }
    }

    /// 显式 content_key（同 key 值的多个视图身份）与元数据。
    pub fn with(
        key: K,
        content_key: impl Into<String>,
        metadata: NavMetadata,
        content: impl Fn(&K) + 'static,
    ) -> Self {
        Self {
            key,
            content_key: content_key.into(),
            metadata,
            content: Rc::new(content),
        }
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

/// 导航回退栈 —— Compose `NavBackStack<T>`。
///
/// 本质是 `MutableState<Vec<K>>` 的 Copy 句柄：任何持有者（页面内容、按钮回调、
/// 转场逻辑）读写同一个状态，写栈即触发组合重组。作为 `NavDisplay` 输入时栈不能
/// 为空；`NavDisplay` 离开组合后句柄依然有效（底层状态由组合根回收）。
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
    pub fn new(initial: Vec<K>) -> Self {
        Self {
            state: mutable_state_of(initial),
        }
    }

    /// 响应式读：当前栈快照（注册组合依赖 —— 栈变即重组）。
    pub fn entries(&self) -> Vec<K> {
        self.state.read_clone()
    }

    /// 非响应式读（回调 / 清理器里判断当前状态用）。
    pub fn entries_unregistered(&self) -> Vec<K> {
        self.state.peek_mut(|stack| stack.clone())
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
///
/// 首次组合用 `initial` 播种；后续重组忽略 `initial`（与上游「配置变化恢复」不同，
/// 本库状态不跨进程保存）。
pub fn remember_nav_back_stack<K: NavKey>(initial: Vec<K>) -> NavBackStack<K> {
    let state = remember(|| mutable_state_of(initial));
    NavBackStack { state }
}

// ══════════════════════════ 提供器 ══════════════════════════

/// 键 → entry 的提供器 —— Compose `entry_provider { ... }` 的返回值。
///
/// Rust 没有注解式 DSL，惯用写法是 `match`：
///
/// ```ignore
/// let provider = entry_provider(|key: &Route| match key {
///     Route::Home => NavEntry::new(key.clone(), |_| HomeScreen()),
///     Route::Detail(id) => NavEntry::new(key.clone(), move |_| DetailScreen(*id)),
/// });
/// ```
///
/// 上游的 `fallback`（未知屏幕抛错）由调用方在 `match` 的默认分支自行决定。
#[derive(Clone)]
pub struct EntryProvider<K: NavKey> {
    provide: Rc<dyn Fn(&K) -> NavEntry<K>>,
}

impl<K: NavKey> EntryProvider<K> {
    pub fn new(provide: impl Fn(&K) -> NavEntry<K> + 'static) -> Self {
        Self {
            provide: Rc::new(provide),
        }
    }

    pub fn provide(&self, key: &K) -> NavEntry<K> {
        (self.provide)(key)
    }
}

/// `entry_provider(...)` —— 由闭包构造提供器。
pub fn entry_provider<K: NavKey>(provide: impl Fn(&K) -> NavEntry<K> + 'static) -> EntryProvider<K> {
    EntryProvider::new(provide)
}

// ══════════════════════════ 装饰器 ══════════════════════════

/// entry 装饰器 —— Compose `NavEntryDecorator`。
///
/// `decorate` 是「包裹一个 entry 的完整组合内容」：它必须在自身内容里调用
/// `inner()`（等价 `entry.Content()`），并可在前后叠加外框 / 状态保存器 / UI 套件
/// 作用域。列表首个装饰器最外层。
///
/// `on_pop` 在该 entry 的 content_key 从栈中消失、且其组合内容退出时触发（对齐上游
/// 「removed from the back stack and left composition」）。
#[derive(Clone)]
pub struct NavEntryDecorator<K: NavKey> {
    on_pop: Rc<dyn Fn(&K)>,
    decorate: Rc<dyn Fn(&NavEntry<K>, Rc<dyn Fn()>)>,
}

impl<K: NavKey> NavEntryDecorator<K> {
    pub fn new(decorate: impl Fn(&NavEntry<K>, Rc<dyn Fn()>) + 'static) -> Self {
        Self {
            on_pop: Rc::new(|_| {}),
            decorate: Rc::new(decorate),
        }
    }

    pub fn on_pop(mut self, on_pop: impl Fn(&K) + 'static) -> Self {
        self.on_pop = Rc::new(on_pop);
        self
    }
}

/// 把装饰器链套到 entry 上：首个装饰器最外层，最内层是 entry 自身内容。
///
/// 同一次返回同时挂 `on_pop` 清理：entry 内容退出组合时，若该 key 已不在栈中
/// （即真的被弹出，而不是暂时被上层场景盖住），逐个装饰器回调。
fn decorate_entry<K: NavKey>(
    entry: &NavEntry<K>,
    decorators: &[NavEntryDecorator<K>],
    stack: NavBackStack<K>,
) -> NavEntry<K> {
    let mut content: Rc<dyn Fn(&K)> = entry.content.clone();
    if !decorators.is_empty() {
        // 最内层先补 on_pop 清理（无论外层装饰器怎么包裹，只要内容被组合就会登记）。
        let pop_key = entry.key.clone();
        let pop_decorators = decorators.to_vec();
        let effect_key = hash_str(&entry.content_key);
        let raw = content.clone();
        content = Rc::new(move |k: &K| {
            let st = stack;
            let live_key = pop_key.clone();
            let ds = pop_decorators.clone();
            disposable_effect(effect_key).on_dispose(move || {
                if !st.entries_unregistered().iter().any(|k| k == &live_key) {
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

/// 场景转场规格 —— Compose `NavDisplay` 的 `transition_spec` / `pop_transition_spec`。
///
/// 几何量按**视口比例**给（`distance`），不写死像素；`enter`/`exit` 分别描述
/// 新场景与旧场景在进度 `p ∈ [0,1]` 时的 alpha / 位移 / 缩放。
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
        Self {
            kind: NavTransitionKind::Fade,
            duration_secs: 0.25,
            distance: 0.25,
        }
    }

    pub fn slide_from_end() -> Self {
        Self {
            kind: NavTransitionKind::SlideFromEnd,
            ..Self::fade()
        }
    }

    pub fn slide_from_start() -> Self {
        Self {
            kind: NavTransitionKind::SlideFromStart,
            ..Self::fade()
        }
    }

    pub fn slide_from_bottom() -> Self {
        Self {
            kind: NavTransitionKind::SlideFromBottom,
            ..Self::fade()
        }
    }

    pub fn scale() -> Self {
        Self {
            kind: NavTransitionKind::Scale,
            ..Self::fade()
        }
    }

    pub fn duration(mut self, secs: f32) -> Self {
        self.duration_secs = secs.max(0.0);
        self
    }

    pub fn distance(mut self, fraction: f32) -> Self {
        self.distance = fraction.clamp(0.0, 1.0);
        self
    }

    /// 新场景视觉参数：(alpha, scale, tx, ty)。
    fn enter(&self, p: f32, vw: f32, vh: f32) -> (f32, f32, f32, f32) {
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
    fn exit(&self, p: f32, vw: f32, vh: f32) -> (f32, f32, f32, f32) {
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
///
/// `content()` 是场景自己的组合内容；`overlaid_entries` 非空表示它是覆盖层
/// （对话框 / 弹层），被覆盖的 entry 继续往下计算下一个场景。`dialog` 属性
/// 让 `NavDisplay` 把该场景放进平台对话框而非行内图层。
#[derive(Clone)]
pub struct Scene<K: NavKey> {
    /// 场景身份（entry 内容指纹）：`remember` 作用域 / 转场都按它匹配。
    pub key: u64,
    /// 场景元数据，默认取最后一个 entry 的元数据（对齐上游）。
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
        let metadata = entries
            .last()
            .map(|entry| entry.metadata.clone())
            .unwrap_or_default();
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

    /// 标记为对话框场景（配合 `.as_overlay`）：由 `NavDisplay` 放进平台 `Dialog`。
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

    pub fn dialog_properties(&self) -> Option<DialogProperties> {
        self.dialog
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

/// entry 列表 → 场景 —— Compose `SceneStrategy`。
///
/// 返回 `None` 表示「本策略不认这组 entry」，由下一个策略接手。
#[derive(Clone)]
pub struct SceneStrategy<K: NavKey> {
    calculate: Rc<dyn Fn(&[NavEntry<K>], &SceneStrategyScope<K>) -> Option<Scene<K>>>,
}

impl<K: NavKey> SceneStrategy<K> {
    pub fn new(
        calculate: impl Fn(&[NavEntry<K>], &SceneStrategyScope<K>) -> Option<Scene<K>> + 'static,
    ) -> Self {
        Self {
            calculate: Rc::new(calculate),
        }
    }

    pub fn calculate_scene(
        &self,
        entries: &[NavEntry<K>],
        scope: &SceneStrategyScope<K>,
    ) -> Option<Scene<K>> {
        (self.calculate)(entries, scope)
    }
}

/// 单窗格策略 —— Compose `SinglePaneSceneStrategy`：整组 entry 一个场景，
/// 内容只组合最后一个 entry（历史 entry 留在栈里不参与组合）。
#[compose::composable]
pub fn SinglePaneSceneStrategy<K: NavKey>() -> SceneStrategy<K> {
    SceneStrategy::new(|entries, _scope| {
        let last = entries.last()?.clone();
        let content_entry = last.clone();
        let all = entries.to_vec();
        Some(Scene::new(all, move || content_entry.Content()))
    })
}

/// 对话框策略 —— Compose `DialogSceneStrategy`。
///
/// 栈顶 entry 的元数据带 [`DIALOG_KEY`] 时，产生一个对话框覆盖层：
/// 内容只组合栈顶 entry，其余 entry 交给后续策略继续当作被覆盖场景。
/// `on_dismiss_request`（背景点击 / 返回键）走 `SceneStrategyScope::on_back`。
#[compose::composable]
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
    /// 位于当前场景之下的场景（自底向上）。
    pub overlay_scenes: Vec<Scene<K>>,
    /// 当前场景（覆盖链最上层）。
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
        let Some(overlaid) = all_scenes
            .last()
            .and_then(|scene| scene.overlaid_entries())
        else {
            break;
        };
        if overlaid.is_empty() {
            break;
        }
        let overlaid = overlaid.to_vec();
        all_scenes.push(provide_scene(strategies, &overlaid, scope));
    }
    let current_scene = all_scenes
        .pop()
        .expect("calculate_scene_state: 至少一个场景");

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

    SceneState {
        entries,
        overlay_scenes: all_scenes,
        current_scene,
        previous_scenes,
    }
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
    // 兜底单窗格（对齐 `calculate_scene_with_single_pane_fallback`）。
    if let Some(scene) = SinglePaneSceneStrategy().calculate_scene(entries, scope) {
        return scene;
    }
    panic!("NavDisplay: 没有任何场景策略能处理当前 entry 列表（栈空？）");
}

// ══════════════════════════ 返回分发 ══════════════════════════

#[derive(Clone)]
struct BackEntry {
    token: u64,
    callback: Rc<dyn Fn()>,
    alive: Rc<Cell<bool>>,
}

compose::node_data! {
    /// 每个组合根各持一份返回栈；`dispatch_back` 从所有节点里找最上层条目。
    NAV_BACK_STACK: RefCell<Vec<BackEntry>>;
}

fn nav_root_node() -> NodeRef {
    let mut node = current_node().expect("NavDisplay 必须在组合上下文中调用");
    while let Some(parent) = node.parent_ref() {
        node = parent;
    }
    node
}

/// 返回键（Escape / 系统返回）派发到最上层导航显示 —— 由 `NavDisplay` 自动登记。
///
/// 平台 `Escape` 的既有链路是「先关最上层弹层（对话框/菜单），再走本函数」，
/// 因此对话框打开时返回键先关闭对话框（其 dismiss 回调本身也会弹栈）。
pub fn dispatch_back() -> bool {
    let callback = with_runtime(|rt| {
        let mut best: Option<BackEntry> = None;
        for node in rt.all_nodes() {
            let Some(cell) = node.data(&NAV_BACK_STACK) else { continue };
            let mut stack = cell.borrow_mut();
            stack.retain(|entry| entry.alive.get());
            for entry in stack.iter() {
                if best.as_ref().is_none_or(|b| entry.token > b.token) {
                    best = Some(entry.clone());
                }
            }
        }
        best.map(|entry| entry.callback)
    });
    match callback {
        Some(callback) => {
            callback();
            true
        }
        None => false,
    }
}

fn register_back(token: u64, callback: Rc<dyn Fn()>, alive: Rc<Cell<bool>>) {
    let root = nav_root_node();
    if root.data(&NAV_BACK_STACK).is_none() {
        root.put_data(&NAV_BACK_STACK, RefCell::new(Vec::new()));
    }
    let cell = root.data(&NAV_BACK_STACK).expect("nav root back stack");
    let mut stack = cell.borrow_mut();
    stack.retain(|entry| entry.alive.get());
    // 已有同 token 条目只刷新回调：重组频繁（动画每帧），若删后重推会让
    // 多个 NavDisplay 的层级顺序随重组翻转。
    if let Some(existing) = stack.iter_mut().find(|entry| entry.token == token) {
        existing.callback = callback;
        existing.alive = alive;
        return;
    }
    stack.push(BackEntry {
        token,
        callback,
        alive,
    });
}

fn unregister_back(token: u64) {
    with_runtime(|rt| {
        for node in rt.all_nodes() {
            if let Some(cell) = node.data(&NAV_BACK_STACK) {
                cell.borrow_mut().retain(|entry| entry.token != token);
            }
        }
    });
}

// ══════════════════════════ NavDisplay ══════════════════════════

/// `NavDisplay(back_stack)` —— 构建器入口（参数缺失时用默认值，对齐上游默认实参）。
#[compose::composable]
pub fn NavDisplay<K: NavKey>(stack: NavBackStack<K>) -> NavDisplayBuilder<K> {
    NavDisplayBuilder {
        stack,
        modifier: Modifier::new().fill_max_size(),
        provider: None,
        decorators: Vec::new(),
        strategies: vec![SinglePaneSceneStrategy()],
        transition: NavTransition::fade(),
        pop_transition: NavTransition::fade(),
        on_back: None,
    }
}

/// `NavDisplay` 构建器。
pub struct NavDisplayBuilder<K: NavKey> {
    stack: NavBackStack<K>,
    modifier: Modifier,
    provider: Option<Rc<dyn Fn(&K) -> NavEntry<K>>>,
    decorators: Vec<NavEntryDecorator<K>>,
    strategies: Vec<SceneStrategy<K>>,
    transition: NavTransition,
    pop_transition: NavTransition,
    on_back: Option<Rc<dyn Fn()>>,
}

impl<K: NavKey> NavDisplayBuilder<K> {
    pub fn modifier(mut self, modifier: Modifier) -> Self {
        self.modifier = modifier;
        self
    }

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

    /// 组合显示。
    pub fn show(self) {
        let Self {
            stack,
            modifier,
            provider,
            decorators,
            strategies,
            transition,
            pop_transition,
            on_back,
        } = self;
        let provider = provider.expect("NavDisplay: 必须调用 .entry_provider(...)");
        let stack_keys = stack.entries();
        assert!(
            !stack_keys.is_empty(),
            "NavDisplay: 回退栈不能为空（导航栈至少保留一个起始目的地）"
        );

        let on_back: Rc<dyn Fn()> = on_back.unwrap_or_else(|| {
            Rc::new(move || {
                if stack.len() > 1 {
                    stack.pop();
                }
            })
        });

        // ── entry + 装饰器 ────────────────────────────────────────────────
        let entries: Vec<NavEntry<K>> = stack_keys.iter().map(|key| provider(key)).collect();
        let previous_entries: Rc<Vec<NavEntry<K>>> = Rc::new(entries.clone());
        let decorated: Vec<NavEntry<K>> = entries
            .iter()
            .map(|entry| decorate_entry(entry, &decorators, stack))
            .collect();

        // ── 场景状态（上一轮留在 remember 里，用于 previous_scenes / 转场退出）──
        let previous_state = remember(|| Rc::new(RefCell::new(None::<SceneState<K>>)));
        let scope = SceneStrategyScope {
            on_back: on_back.clone(),
            previous_entries,
        };
        let prev_snapshot = previous_state.borrow().clone();
        let state = calculate_scene_state(decorated, &strategies, prev_snapshot.as_ref(), &scope);
        *previous_state.borrow_mut() = Some(state.clone());

        // ── 场景分层：非对话框场景按覆盖顺序自底向上，最后一个是主层 ──────
        let all_scenes: Vec<Scene<K>> = state
            .overlay_scenes
            .iter()
            .cloned()
            .chain(std::iter::once(state.current_scene.clone()))
            .collect();
        let inline_scenes: Vec<Scene<K>> = all_scenes
            .into_iter()
            .filter(|scene| scene.dialog_properties().is_none())
            .collect();
        let dialogs: Vec<Scene<K>> = state
            .overlay_scenes
            .iter()
            .cloned()
            .chain(std::iter::once(state.current_scene.clone()))
            .filter(|scene| scene.dialog_properties().is_some())
            .collect();
        let main_scene = inline_scenes.last().cloned();
        let below_scenes = inline_scenes[..inline_scenes.len().saturating_sub(1)].to_vec();

        // ── 转场：主层场景身份变化即重播（首帧不动画）────────────────────
        let motion = remember(|| Rc::new(RefCell::new(NavMotion::<K>::new())));
        let anim = remember_animatable(1.0f32);
        let (vw, vh) = viewport_size();
        let mut start_transition: Option<NavTransition> = None;
        {
            let mut motion = motion.borrow_mut();
            let new_key = main_scene.as_ref().map(|scene| scene.key);
            if new_key != motion.main_key {
                if motion.initialized {
                    if let Some(previous) = motion.main_scene.clone() {
                        motion.outgoing = Some(previous);
                        let is_pop = stack_keys.len() < motion.stack_len;
                        let spec = if let Some(scene) = main_scene.as_ref() {
                            scene
                                .metadata
                                .get(if is_pop {
                                    &POP_TRANSITION_KEY
                                } else {
                                    &TRANSITION_KEY
                                })
                                .unwrap_or(if is_pop { pop_transition } else { transition })
                        } else if is_pop {
                            pop_transition
                        } else {
                            transition
                        };
                        motion.spec = spec;
                        start_transition = Some(spec);
                    } else {
                        motion.outgoing = None;
                    }
                }
                motion.main_scene = main_scene.clone();
                motion.main_key = new_key;
                motion.initialized = true;
            }
            motion.stack_len = stack_keys.len();
        }

        let progress = anim.value();
        if let Some(spec) = start_transition {
            anim.snap_to(0.0);
            anim.animate_to(1.0f32, Tween::new(spec.duration_secs));
        }
        {
            let mut motion = motion.borrow_mut();
            if progress >= 1.0 && !anim.is_running() {
                motion.outgoing = None;
            }
        }
        let progress = if start_transition.is_some() {
            anim.value()
        } else {
            progress
        };
        let (outgoing, spec) = {
            let motion = motion.borrow();
            (motion.outgoing.clone(), motion.spec)
        };
        let (enter_alpha, enter_scale, enter_tx, enter_ty) = spec.enter(progress, vw, vh);
        let (exit_alpha, exit_scale, exit_tx, exit_ty) = spec.exit(progress, vw, vh);

        // ── 返回键登记（同一 token 每次组合只刷新回调，不改变层级顺序）────
        let back_token = remember(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1)
                .max(1)
        });
        let alive = remember(|| Rc::new(Cell::new(true)));
        {
            let callback = on_back.clone();
            register_back(back_token, callback, alive.clone());
        }
        disposable_effect(back_token).on_dispose(move || {
            alive.set(false);
            unregister_back(back_token);
        });

        // ── 渲染 ──────────────────────────────────────────────────────────
        LayoutBox(modifier, Alignment::TopStart, move || {
            for scene in below_scenes.clone() {
                scene_layer(&scene, 1.0, 1.0, 0.0, 0.0);
            }
            if let Some(outgoing) = outgoing.clone() {
                scene_layer(&outgoing, exit_alpha, exit_scale, exit_tx, exit_ty);
            }
            if let Some(scene) = main_scene.clone() {
                scene_layer(&scene, enter_alpha, enter_scale, enter_tx, enter_ty);
            }
            for scene in dialogs.clone() {
                dialog_layer(&scene);
            }
        });
    }
}

/// 主层转场追踪（非响应式容器：只在场景身份变化时改写，随后驱动动画）。
struct NavMotion<K: NavKey> {
    main_key: Option<u64>,
    main_scene: Option<Scene<K>>,
    outgoing: Option<Scene<K>>,
    spec: NavTransition,
    stack_len: usize,
    initialized: bool,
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
        }
    }
}

/// 场景图层：keyed 作用域隔离各场景的 `remember` 状态，`graphics_layer` 施加转场。
fn scene_layer<K: NavKey>(scene: &Scene<K>, alpha: f32, scale: f32, tx: f32, ty: f32) {
    let layer = scene.clone();
    emit_keyed_scope(scene.key, move || {
        let content = layer.clone();
        LayoutBox(
            Modifier::new()
                .fill_max_size()
                .graphics_layer(alpha, scale, scale, 0.0, tx, ty, 0.5, 0.5),
            Alignment::TopStart,
            move || content.content(),
        );
    });
}

/// 对话框图层：keyed 作用域保证多个对话框各自的 overlay key / 生命周期互不串扰。
fn dialog_layer<K: NavKey>(scene: &Scene<K>) {
    let Some(properties) = scene.dialog_properties() else {
        scene_layer(scene, 1.0, 1.0, 0.0, 0.0);
        return;
    };
    let body = scene.clone();
    let dismiss = scene
        .dismiss
        .clone()
        .unwrap_or_else(|| Rc::new(|| {}) as Rc<dyn Fn()>);
    emit_keyed_scope(scene.key, move || {
        let content = body.clone();
        let dismiss = dismiss.clone();
        WindowDialog(
            move || dismiss(),
            properties,
            move || content.content(),
        );
    });
}

fn hash_str(value: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}
