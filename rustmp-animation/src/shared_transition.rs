//! 对齐 `androidx.compose.animation.SharedTransitionScope.kt` 的**近似层**。
//!
//! Kotlin 的 Shared Transition 建立在三块本工程没有的地基上：
//! - `LookaheadScope` 的双轨测量（先量目标布局再量当前布局，据此得到 target bounds）；
//! - `SharedContentNode` 树 + `LayoutCoordinates` 换算（父子共享内容的层级与裁剪）；
//! - overlay 渲染（`renderInSharedTransitionScopeOverlay`）与
//!   `SharedTransitionStateMachine`（手势驱动的 seek/回弹状态机）。
//!
//! 因此本模块只落地其中「可脱离 Layout/Draw 表达」的语义：
//! **按 key 匹配进出站点 + 用 `BoundsTransform` 做一次 bounds morph 动画**。
//!
//! 用法（替代 `Modifier.sharedElement(...)`）：
//! 1. 组合期用 [`SharedTransitionLayout`] / [`sharedTransitionScopeOf`] 拿到 [`SharedTransitionScope`]；
//! 2. 用 [`SharedTransitionScope::rememberSharedContentState`] 按 key 建 [`SharedContentState`]；
//! 3. 每个进/出站点调 [`SharedTransitionScope::sharedElement`] 或
//!    [`SharedTransitionScope::sharedBounds`]，并**回报**自己在共享坐标系（scope 原点）里的 `Rect`；
//! 4. 返回的 [`SharedElementHandle`] 若 `bounds` 为 `Some`，说明该 key 正在 morph：由调用方把内容
//!    画到 overlay 位置（`renderInOverlay` / `zIndexInOverlay` / `scale` 为渲染建议）。
//!
//! 有意未移植：`OverlayClip` / `clipPathInOverlay` / `parentSharedContentState` 的层级裁剪、
//! `prepareTransitionWithInitialVelocity`（`Velocity` 手势速度交接）、`DeferredTransitionBehavior`
//! 的 seek 流程、`SharedTransitionStateMachine`、`renderInSharedTransitionScopeOverlay`、
//! `skipToLookaheadSize` / `skipToLookaheadPosition`、`DeferredEnterExitTransition`。
//! [`PlaceholderSize`] 与 [`ResizeMode`] 仅作为渲染建议数据保留，不参与计算。

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use rustmp_runtime::prelude::{
    disposableEffectUnit, mutableStateOf, rememberWithKeys,
};
use rustmp_runtime::runtime::MutableState;

use crate::animated_visibility::AnimatedVisibilityScope;
use crate::bounds::{rectConverter, rectVisibilityThreshold, BoundsTransform};
use crate::core::{
    endBlock, AnimationEndReason, AnimationResult, AnimationSpec, Animatable, Rect, Size,
};
use crate::enter_exit::{
    fadeOutDefaults, fadeInDefaults, EnterExitState, EnterTransition, ExitTransition,
};

/// 对齐 `SharedTransitionScope.DeferredTransitionBehavior`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeferredTransitionBehavior {
    /// 跟随父容器的可视化变换（默认）。
    #[default]
    FollowContainer,
    /// 脱离父容器变换，停在初始 bounds。
    Static,
    /// 脱离父容器变换，按 `sharedElementProgress` 在初始与目标之间插值。
    SeekToTarget,
}

/// 对齐 `SharedTransitionScope.SharedContentConfig`。
///
/// Kotlin 是接口（属性可覆写）；这里落成数据，`isEnabled` 动态开关由 [`Self::setEnabled`] 承担。
#[derive(Clone, Debug, PartialEq)]
pub struct SharedContentConfig {
    /// 对齐 `isEnabled`（默认 true）。
    pub isEnabled: bool,
    /// 对齐 `shouldKeepEnabledForOngoingAnimation`（默认 true）。
    pub shouldKeepEnabledForOngoingAnimation: bool,
    /// 对齐 `deferredTransitionBehavior`（默认 `FollowContainer`）。
    pub deferredTransitionBehavior: DeferredTransitionBehavior,
}

impl Default for SharedContentConfig {
    fn default() -> Self {
        Self {
            isEnabled: true,
            shouldKeepEnabledForOngoingAnimation: true,
            deferredTransitionBehavior: DeferredTransitionBehavior::FollowContainer,
        }
    }
}

/// 对齐 `SharedTransitionScope.PlaceholderSize`（`AnimatedSize` / `ContentSize`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaceholderSize {
    /// 上报内容尺寸（默认）。
    #[default]
    ContentSize,
    /// 上报动画中的尺寸，父级会随之重排。
    AnimatedSize,
}

/// 对齐 `SharedTransitionScope.ResizeMode`（`scaleToBounds` / `remeasureToBounds`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResizeMode {
    /// 按动画尺寸缩放稳定布局（默认，等价 `scaleToBounds(ContentScale.FillWidth, Center)`）。
    #[default]
    ScaleToBounds,
    /// 每帧用动画尺寸作为约束重新测量子级（等价 `RemeasureToBounds`）。
    RemeasureToBounds,
}

/// 对齐 `SharedTransitionScope.SharedContentState`。
///
/// Kotlin 的 `internalState`（`SharedElementEntry`）承载节点树信息；这里只保留
/// 站点列表与 morph 动画，比较按对象身份。
#[derive(Clone)]
pub struct SharedContentState {
    inner: Rc<SharedContentStateInner>,
}

/// 一个进/出站点上报的可见性与边界。
#[derive(Clone, Copy, Debug, PartialEq)]
struct SiteRecord {
    token: u64,
    visible: bool,
    bounds: Rect,
}

/// 正在跑的 morph 动画：`Animatable` + 初始化时算出的规格。
#[derive(Clone)]
struct MorphAnimation {
    animatable: Animatable<Rect>,
    spec: AnimationSpec<Rect>,
}

struct SharedContentStateInner {
    key: u64,
    label: String,
    config: MutableState<SharedContentConfig>,
    sites: RefCell<Vec<SiteRecord>>,
    matchFound: MutableState<bool>,
    morphing: MutableState<bool>,
    animation: RefCell<Option<MorphAnimation>>,
    boundsTransform: RefCell<BoundsTransform>,
}

impl SharedContentState {
    /// 对齐 `SharedContentState(key, config)`。
    pub fn new(key: u64, config: Option<SharedContentConfig>, label: &str) -> Self {
        Self {
            inner: Rc::new(SharedContentStateInner {
                key,
                label: label.to_string(),
                config: mutableStateOf(config.unwrap_or_default()),
                sites: RefCell::new(Vec::new()),
                matchFound: mutableStateOf(false),
                morphing: mutableStateOf(false),
                animation: RefCell::new(None),
                boundsTransform: RefCell::new(BoundsTransform::defaults()),
            }),
        }
    }

    /// 共享内容的匹配 key。
    pub fn key(&self) -> u64 {
        self.inner.key
    }

    /// 实例标识，供 remember / effect keys 使用。
    pub fn token(&self) -> u64 {
        Rc::as_ptr(&self.inner) as *const () as usize as u64
    }

    /// 对齐 `SharedContentState.config`。
    pub fn config(&self) -> SharedContentConfig {
        self.inner.config.get()
    }

    /// 替换配置（Kotlin 的 `internal var config by mutableStateOf(config)`）。
    pub fn setConfig(&self, config: SharedContentConfig) {
        if self.inner.config.get() != config {
            self.inner.config.set(config);
        }
    }

    /// 对齐 `isEnabled || (isAnimating && shouldKeepEnabledForOngoingAnimation)`。
    pub fn isEnabledByUser(&self) -> bool {
        let config = self.config();
        let animating = self.inner.morphing.get();
        config.isEnabled || (animating && config.shouldKeepEnabledForOngoingAnimation)
    }

    /// 对齐 `SharedContentState.isMatchFound`。
    pub fn isMatchFound(&self) -> bool {
        self.inner.matchFound.get()
    }

    /// 是否正在 morph，对齐 `internalState.isAnimating`。
    pub fn isAnimating(&self) -> bool {
        self.inner.morphing.get()
    }

    /// 当前的 `boundsTransform`。
    pub fn boundsTransform(&self) -> BoundsTransform {
        self.inner.boundsTransform.borrow().clone()
    }

    /// 过渡期间的动画边界；`None` 表示按原生 bounds 就地渲染。
    pub fn bounds(&self) -> Option<Rect> {
        if !self.inner.morphing.get() {
            return None;
        }
        self.inner
            .animation
            .borrow()
            .as_ref()
            .map(|animation| animation.animatable.value())
    }

    /// 有 morph 时给动画边界，否则给 `fallback`。
    pub fn boundsOr(&self, fallback: Rect) -> Rect {
        self.bounds().unwrap_or(fallback)
    }

    /// 可见站点上报的目标边界。
    pub fn targetBounds(&self) -> Option<Rect> {
        self.inner
            .sites
            .borrow()
            .iter()
            .rev()
            .find(|site| site.visible)
            .map(|site| site.bounds)
    }

    /// 不可见站点上报的起始边界。
    pub fn initialBounds(&self) -> Option<Rect> {
        self.inner
            .sites
            .borrow()
            .iter()
            .rev()
            .find(|site| !site.visible)
            .map(|site| site.bounds)
    }

    /// 注册/更新一个站点并驱动匹配，返回该站点是否处于 morph 中。
    fn report(&self, site: u64, visible: bool, bounds: Rect) -> bool {
        {
            let mut sites = self.inner.sites.borrow_mut();
            match sites.iter_mut().find(|record| record.token == site) {
                Some(record) => {
                    record.visible = visible;
                    record.bounds = bounds;
                }
                None => sites.push(SiteRecord {
                    token: site,
                    visible,
                    bounds,
                }),
            }
        }
        let matched = self.targetBounds().is_some() && self.initialBounds().is_some();
        if self.inner.matchFound.get() != matched {
            self.inner.matchFound.set(matched);
        }
        self.sync();
        self.inner.morphing.get()
    }

    /// 站点离开组合：可见站点离开时留下 bounds 作为下一轮的起始边界，对齐 Kotlin 里
    /// 退出侧内容仍被 `AnimatedVisibility` 留在树上的效果。
    fn siteLeft(&self, site: u64) {
        self.inner.sites.borrow_mut().retain(|record| record.token != site);
    }

    /// 两侧齐备时启动/续跑 morph，缺侧时不做处理（在飞的动画自然跑完）。
    fn sync(&self) {
        if !self.isEnabledByUser() {
            self.stop();
            return;
        }
        let target = match self.targetBounds() {
            Some(target) => target,
            None => return,
        };
        let initial = match self.initialBounds() {
            Some(initial) => initial,
            None => return,
        };
        let morphing = self.inner.morphing.get();
        let existing = self.inner.animation.borrow().clone();
        if morphing {
            if let Some(animation) = existing {
                // 目标变化（如父布局重排）：沿用初始化时的规格继续，对齐 Kotlin 的
                // `boundsTransform` 只在初始化参与一次。
                if animation.animatable.targetValue() != target {
                    animation.animatable.animateTo(target, animation.spec.clone());
                }
                return;
            }
        }
        let transform = self.boundsTransform();
        let spec = transform.createAnimationSpec(&initial, &target);
        let animatable = Animatable::new(
            initial,
            rectConverter(),
            Some(rectVisibilityThreshold()),
            &self.inner.label,
        );
        self.attachEndCallback(&animatable);
        *self.inner.animation.borrow_mut() = Some(MorphAnimation {
            animatable: animatable.clone(),
            spec: spec.clone(),
        });
        self.inner.morphing.set(true);
        animatable.animateTo(target, spec);
    }

    /// morph 结束后置 `morphing = false`；只捕获可观察槽位，避免与状态自身形成循环引用。
    fn attachEndCallback(&self, animatable: &Animatable<Rect>) {
        let morphing = self.inner.morphing.clone();
        animatable.setEndCallback(endBlock(move |_result: AnimationResult<Rect>, reason| {
            if matches!(
                reason,
                AnimationEndReason::Finished | AnimationEndReason::BoundReached
            ) {
                morphing.set(false);
            }
        }));
    }

    /// 停下 morph（不删除站点记录）。
    pub fn stop(&self) {
        let animation = self.inner.animation.borrow_mut().take();
        if let Some(animation) = animation {
            animation.animatable.stop();
        }
        if self.inner.morphing.get() {
            self.inner.morphing.set(false);
        }
    }
}

impl PartialEq for SharedContentState {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl fmt::Debug for SharedContentState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedContentState")
            .field("key", &self.inner.key)
            .field("isMatchFound", &self.inner.matchFound.get())
            .field("isAnimating", &self.inner.morphing.get())
            .finish_non_exhaustive()
    }
}

/// 对齐 `SharedTransitionScope.sharedElement` / `sharedBounds` 的返回数据。
///
/// Kotlin 返回的是 `Modifier`；这里给渲染层一份可直接消费的数据。
#[derive(Clone, Debug)]
pub struct SharedElementHandle {
    /// 共享内容状态。
    pub state: SharedContentState,
    /// 站点标识。
    pub site: u64,
    /// 过渡期间的动画边界；`None` 表示按自然边界就地渲染。
    pub bounds: Option<Rect>,
    /// 对齐 `renderInOverlayDuringTransition`。
    pub renderInOverlay: bool,
    /// 对齐 `zIndexInOverlay`。
    pub zIndexInOverlay: f32,
    /// 对齐 `resizeMode`。
    pub resizeMode: ResizeMode,
    /// 对齐 `placeholderSize`。
    pub placeholderSize: PlaceholderSize,
    /// `sharedBounds` 的内容进入动画（`sharedElement` 为 `None`）。
    pub enter: Option<EnterTransition>,
    /// `sharedBounds` 的内容退出动画（`sharedElement` 为 `None`）。
    pub exit: Option<ExitTransition>,
}

impl SharedElementHandle {
    /// 是否处于 morph 中（需要走 overlay 渲染）。
    pub fn isMorphing(&self) -> bool {
        self.bounds.is_some()
    }

    /// 对齐 `ResizeMode.scaleToBounds` 的缩放建议：动画尺寸 / 自然尺寸。
    pub fn scale(&self) -> Option<Size> {
        let bounds = self.bounds?;
        if self.resizeMode != ResizeMode::ScaleToBounds {
            return None;
        }
        let width = if bounds.width() > 0.0 { bounds.width() } else { 1.0 };
        let height = if bounds.height() > 0.0 { bounds.height() } else { 1.0 };
        Some(Size::new(width, height))
    }

    /// 动画矩形的左上角，供摆放使用。
    pub fn position(&self) -> Option<Size> {
        self.bounds
            .map(|bounds| Size::new(bounds.left, bounds.top))
    }
}

/// `sharedElement` / `sharedBounds` 的可选参数，对齐 Kotlin 的一串默认参数。
#[derive(Clone, Debug)]
pub struct SharedElementOptions {
    /// 对齐 `boundsTransform`。
    pub boundsTransform: Option<BoundsTransform>,
    /// 对齐 `renderInOverlayDuringTransition`（默认 true）。
    pub renderInOverlayDuringTransition: bool,
    /// 对齐 `zIndexInOverlay`（默认 0f）。
    pub zIndexInOverlay: f32,
    /// 对齐 `placeholderSize`（默认 `ContentSize`）。
    pub placeholderSize: PlaceholderSize,
    /// 对齐 `resizeMode`（默认 `scaleToBounds`）。
    pub resizeMode: ResizeMode,
}

impl Default for SharedElementOptions {
    fn default() -> Self {
        Self {
            boundsTransform: None,
            renderInOverlayDuringTransition: true,
            zIndexInOverlay: 0.0,
            placeholderSize: PlaceholderSize::ContentSize,
            resizeMode: ResizeMode::ScaleToBounds,
        }
    }
}

/// 对齐 `SharedTransitionScope`（`interface`，此处为唯一实现）。
#[derive(Clone)]
pub struct SharedTransitionScope {
    inner: Rc<ScopeInner>,
}

struct ScopeInner {
    states: RefCell<Vec<SharedContentState>>,
}

impl Default for SharedTransitionScope {
    fn default() -> Self {
        Self::new()
    }
}

impl SharedTransitionScope {
    /// 新建一个共享过渡协调域。
    pub fn new() -> Self {
        Self {
            inner: Rc::new(ScopeInner {
                states: RefCell::new(Vec::new()),
            }),
        }
    }

    /// 实例标识，供 remember keys 使用。
    pub fn token(&self) -> u64 {
        Rc::as_ptr(&self.inner) as *const () as usize as u64
    }

    /// 对齐 `SharedTransitionScope.isTransitionActive`。
    ///
    /// 读取每个状态的 `morphing`，因此天然是可观察的：任一 morph 起止都会让读它的组失效。
    pub fn isTransitionActive(&self) -> bool {
        self.inner
            .states
            .borrow()
            .iter()
            .any(|state| state.inner.morphing.get())
    }

    /// 已登记的共享内容状态快照。
    pub fn states(&self) -> Vec<SharedContentState> {
        self.inner.states.borrow().clone()
    }

    /// 对齐 `SharedTransitionScope.rememberSharedContentState(key, config)`。
    ///
    /// 同一个 scope 内相同 `key` 复用同一份状态（Kotlin 的 key match）。
    pub fn rememberSharedContentState(
        &self,
        key: u64,
        config: Option<SharedContentConfig>,
    ) -> SharedContentState {
        let existing = self
            .inner
            .states
            .borrow()
            .iter()
            .find(|state| state.key() == key)
            .cloned();
        match existing {
            Some(state) => {
                if let Some(config) = config {
                    state.setConfig(config);
                }
                state
            }
            None => {
                let state = SharedContentState::new(key, config, "SharedTransition");
                self.inner.states.borrow_mut().push(state.clone());
                state
            }
        }
    }

    /// 对齐 `Modifier.sharedElement(sharedContentState, animatedVisibilityScope, ...)`。
    ///
    /// 可见性取自 `animatedVisibilityScope` 的目标态（Kotlin 的 `incoming`），
    /// `bounds` 由调用方回报（本层没有 `LayoutCoordinates`）。
    pub fn sharedElement(
        &self,
        state: &SharedContentState,
        animatedVisibilityScope: &AnimatedVisibilityScope,
        bounds: Rect,
        options: &SharedElementOptions,
    ) -> SharedElementHandle {
        let visible = animatedVisibilityScope.transition().targetState() == EnterExitState::Visible;
        self.sharedElementWithCallerManagedVisibility(state, visible, bounds, options)
    }

    /// 对齐 `Modifier.sharedElementWithCallerManagedVisibility(state, visible, ...)`。
    pub fn sharedElementWithCallerManagedVisibility(
        &self,
        state: &SharedContentState,
        visible: bool,
        bounds: Rect,
        options: &SharedElementOptions,
    ) -> SharedElementHandle {
        self.registerSite(state, visible, bounds, options, None, None, 0)
    }

    /// 对齐 `Modifier.sharedBounds(state, animatedVisibilityScope, enter, exit, ...)`。
    pub fn sharedBounds(
        &self,
        state: &SharedContentState,
        animatedVisibilityScope: &AnimatedVisibilityScope,
        enter: EnterTransition,
        exit: ExitTransition,
        bounds: Rect,
        options: &SharedElementOptions,
    ) -> SharedElementHandle {
        let visible = animatedVisibilityScope.transition().targetState() == EnterExitState::Visible;
        self.registerSite(state, visible, bounds, options, Some(enter), Some(exit), 1)
    }

    /// 站点登记的共同实现。
    ///
    /// `kind` 区分 `sharedElement` / `sharedBounds`，避免同一状态下的两类站点抢同一个槽位。
    fn registerSite(
        &self,
        state: &SharedContentState,
        visible: bool,
        bounds: Rect,
        options: &SharedElementOptions,
        enter: Option<EnterTransition>,
        exit: Option<ExitTransition>,
        kind: u64,
    ) -> SharedElementHandle {
        if let Some(transform) = options.boundsTransform.clone() {
            let current = state.boundsTransform().token();
            if current != transform.token() {
                *state.inner.boundsTransform.borrow_mut() = transform;
            }
        }
        // 站点身份：key 含 visible，翻转时旧站点会被 dispose（自动注销），新站点重新登记。
        // 登记本身放进独立槽位作用域：共享元素常出现在数量可变的列表里，与宿主共用
        // 一维游标会因条目增减而错位，导致正在使用的站点被误判为「离开组合」。
        let scopeKey =
            crate::slots::mixKeys(&[self.token(), state.token(), kind, visible as u64]);
        let site = crate::slots::inSlotScope(scopeKey, {
            let holder = state.clone();
            move || {
                let site = rememberWithKeys(
                    &[self.token(), state.token(), kind, visible as u64],
                    move || scopeKey,
                );
                let holder = holder.clone();
                disposableEffectUnit(&[site], move || holder.siteLeft(site));
                site
            }
        });
        let morphing = state.report(site, visible, bounds);
        SharedElementHandle {
            state: state.clone(),
            site,
            bounds: morphing.then(|| state.bounds()).flatten(),
            renderInOverlay: options.renderInOverlayDuringTransition && morphing,
            zIndexInOverlay: options.zIndexInOverlay,
            resizeMode: options.resizeMode,
            placeholderSize: options.placeholderSize,
            enter,
            exit,
        }
    }

    /// 停下全部 morph（scope 离开组合时调用）。
    pub fn stopAll(&self) {
        let states = self.inner.states.borrow().clone();
        for state in states {
            state.stop();
        }
    }

    /// 释放登记（对齐 scope 被销毁时的节点清理）。
    pub fn dispose(&self) {
        self.stopAll();
        self.inner.states.borrow_mut().clear();
    }
}

impl fmt::Debug for SharedTransitionScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedTransitionScope")
            .field("stateCount", &self.inner.states.borrow().len())
            .field("isTransitionActive", &self.isTransitionActive())
            .finish()
    }
}

/// 对齐 `SharedTransitionDefaults`。
pub struct SharedTransitionDefaults;

impl SharedTransitionDefaults {
    /// `EnterTransition = fadeIn()`。
    pub fn enterTransition() -> EnterTransition {
        fadeInDefaults()
    }

    /// `ExitTransition = fadeOut()`。
    pub fn exitTransition() -> ExitTransition {
        fadeOutDefaults()
    }

    /// `BoundsTransform = BoundsTransform { _, _ -> DefaultSpring }`。
    pub fn boundsTransform() -> BoundsTransform {
        BoundsTransform::defaults()
    }

    /// `ResizeMode = scaleToBounds()`。
    pub fn resizeMode() -> ResizeMode {
        ResizeMode::ScaleToBounds
    }

    /// `SharedContentConfig` 默认实现。
    pub fn sharedContentConfig() -> SharedContentConfig {
        SharedContentConfig::default()
    }
}

/// 把任意可哈希的值折成共享内容 key，对齐 Kotlin 用 `Any` 作 key 的习惯。
pub fn sharedContentKeyOf<T: std::hash::Hash + ?Sized>(value: &T) -> u64 {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// 组合期取得（并登记清理）一个 [`SharedTransitionScope`]，对齐 Kotlin 的
/// `SharedTransitionScope { ... }`（不引入新布局的版本）。
///
/// scope 本体跨重组复用：已登记的 [`SharedContentState`] 与正在跑的 morph 必须活过
/// 重组（站点本身的增/减由各自的 `DisposableEffect` 负责）；只有整个作用域离开组合
/// 时才一次性释清。
pub fn sharedTransitionScopeOf(label: &str) -> SharedTransitionScope {
    let scopeKey = sharedContentKeyOf(label);
    crate::slots::inSlotScope(scopeKey, move || {
        let scope = rememberWithKeys(&[scopeKey], SharedTransitionScope::new);
        let disposer = scope.clone();
        let token = scope.token();
        disposableEffectUnit(&[token], move || disposer.dispose());
        scope
    })
}

/// 对齐 `SharedTransitionLayout(modifier, content)`。
///
/// Kotlin 版会新建一个 `Box` 承载 overlay；本层没有布局，`content` 拿到的 scope 仅用于登记。
pub fn SharedTransitionLayout(content: impl Fn(&SharedTransitionScope)) {
    let scope = sharedTransitionScopeOf("SharedTransitionLayout");
    content(&scope);
}

/// 对齐 `SharedTransitionScope(content)`（不新建布局的版本）。
pub fn SharedTransitionScopeWith(content: impl Fn(&SharedTransitionScope)) {
    let scope = sharedTransitionScopeOf("SharedTransitionScope");
    content(&scope);
}
