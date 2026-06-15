//! 对齐 `androidx.compose.animation.AnimatedVisibility.kt`。
//!
//! Kotlin 这一层把 [`crate::enter_exit`] 产出的 `Modifier` 挂到一个自定义 `Layout` 上，
//! 并用 `AnimatedEnterExitMeasurePolicy` 回报内容尺寸。本工程没有 Layout 体系，因此
//! 「是否组合内容」与「内容尺寸」都改成显式的组合期 API：
//! - [`AnimatedEnterExitImpl`] 返回 [`Option<AnimatedVisibilityScope>`]，`None` 对应
//!   Kotlin 外层 `if (forceVisible || visible(..) || …)` 整块不组合；
//! - 内容块在「仍应渲染」时被调用，收到 `(scope, builtinHandle)`，`builtinHandle`
//!   即 Kotlin 挂在 `Layout` 上的 `createEnterExitModifier(modifierState, …, "Built-in")`；
//! - 尺寸回报由调用方做完（取子节点最大宽高）后经
//!   [`AnimatedVisibilityScope::setTargetSize`] 写回，对应
//!   `AnimatedEnterExitMeasurePolicy` 里的 `scope.targetSize.value = IntSize(maxWidth, maxHeight)`。
//!
//! 有意未移植：
//! - `MutableTransform`（predictive back 的延迟阶段手动变换）：`AnimatedVisibilityImpl`
//!   传下来的 `mutableTransform` 恒为 `None`，因此 `updateEnterExitModifierState` 少一个参数；
//! - lookahead measure（`isLookingAhead` 时返回 0 尺寸的 modifier、以及
//!   `hasLookaheadOccurred` 双轨回报）：工程没有 lookahead，统一按单轨回报；
//! - `RowScope` / `ColumnScope` 的接收者：仅保留其默认 enter/exit 差异，见
//!   [`RowAnimatedVisibilityDefaults`] / [`ColumnAnimatedVisibilityDefaults`]。

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use rustmp_runtime::prelude::{mutableStateOf, rememberWithKeys};
use rustmp_runtime::runtime::MutableState;

use crate::core::geometry::IntSize;
use crate::core::transition::{
    rememberMutableTransition, MutableTransitionState, Transition, TransitionState,
};
use crate::slots::{inSlotScope, mixKeys};
use crate::enter_exit::{
    animateEnterExitWithState, expandHorizontallyDefaults, expandInDefaults,
    expandVerticallyDefaults, fadeInDefaults, fadeOutDefaults, intSizeZero,
    shrinkHorizontallyDefaults, shrinkOutDefaults, shrinkVerticallyDefaults,
    updateEnterExitModifierState, EnterExitHandle, EnterExitModifierState, EnterExitState,
    EnterTransition, ExitTransition,
};

/// `AnimatedVisibility` 内容块的作用域，对齐 `AnimatedVisibilityScope`。
///
/// 克隆共享同一份底层状态（与 Kotlin 的对象引用一致）。
#[derive(Clone)]
pub struct AnimatedVisibilityScope {
    inner: Rc<ScopeInner>,
}

struct ScopeInner {
    transition: Transition<EnterExitState>,
    targetSize: MutableState<IntSize>,
    /// 本轮挂在内容上的「Built-in」 enter/exit 句柄；`AnimatedContent` 需要能把它
    /// 从作用域里取回（Kotlin 直接把它挂在 `Layout` 的 modifier 上）。
    builtin: RefCell<Option<EnterExitHandle>>,
}

impl AnimatedVisibilityScope {
    /// 对齐 `AnimatedVisibilityScopeImpl(transition)`。
    fn new(transition: Transition<EnterExitState>) -> Self {
        Self {
            inner: Rc::new(ScopeInner {
                transition,
                targetSize: mutableStateOf(intSizeZero()),
                builtin: RefCell::new(None),
            }),
        }
    }

    /// 本轮是否需要渲染内容：`None` 对应 Kotlin 未产出 `AnimatedVisibility` 的 `Layout`。
    pub fn builtinHandle(&self) -> Option<EnterExitHandle> {
        self.inner.builtin.borrow().clone()
    }

    fn setBuiltin(&self, handle: Option<EnterExitHandle>) {
        *self.inner.builtin.borrow_mut() = handle;
    }

    /// 对齐 `AnimatedVisibilityScope.transition`：自定义 enter/exit 动画挂在它上面。
    pub fn transition(&self) -> &Transition<EnterExitState> {
        &self.inner.transition
    }

    /// 对齐 `AnimatedVisibilityScopeImpl.targetSize`：内容正在动画进入的目标尺寸。
    pub fn targetSize(&self) -> IntSize {
        self.inner.targetSize.get()
    }

    /// 目标尺寸的可观察状态本体，对齐 Kotlin 里 `targetSizeMap[state] = scope.targetSize`
    /// 直接交换 `State<IntSize>` 引用（`AnimatedContent` 需要它来跨帧跟踪尺寸）。
    pub fn targetSizeState(&self) -> MutableState<IntSize> {
        self.inner.targetSize.clone()
    }

    /// 回报本轮测量出的内容尺寸（Kotlin 由 measure policy 写入）。
    pub fn setTargetSize(&self, size: IntSize) {
        self.inner.targetSize.set(size);
    }

    /// 对齐 `Transition<EnterExitState>.exitFinished`。
    pub fn exitFinished(&self) -> bool {
        exitFinishedOf(&self.inner.transition)
    }

    /// 对齐 `AnimatedVisibilityScope.animateEnterExit(enter, exit, label)`。
    ///
    /// Kotlin 返回 `Modifier`；这里返回可产出属性的 [`EnterExitHandle`]。
    pub fn animateEnterExit(
        &self,
        enter: EnterTransition,
        exit: ExitTransition,
        label: &str,
    ) -> EnterExitHandle {
        let state = updateEnterExitModifierState(&self.inner.transition, &enter, &exit);
        animateEnterExitWithState(&self.inner.transition, state, label)
    }

    /// 作用域标识，对齐 Kotlin 的对象引用。
    pub fn token(&self) -> u64 {
        Rc::as_ptr(&self.inner) as *const () as usize as u64
    }
}

impl PartialEq for AnimatedVisibilityScope {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl fmt::Debug for AnimatedVisibilityScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnimatedVisibilityScope")
            .field("currentState", &self.inner.transition.currentState())
            .field("targetState", &self.inner.transition.targetState())
            .field("targetSize", &self.targetSize())
            .finish()
    }
}

/// 对齐 `private val Transition<EnterExitState>.exitFinished`。
pub fn exitFinishedOf(transition: &Transition<EnterExitState>) -> bool {
    transition.currentState() == EnterExitState::PostExit
        && transition.targetState() == EnterExitState::PostExit
}

/// 对齐 `Transition<T>.targetEnterExit(visible, targetState)`。
///
/// Kotlin 把 `hasBeenVisible` 记在 `key(this) { remember {…} }` 里；这里由
/// [`AnimatedEnterExitImpl`] 按 transition 身份 hoist 一份再传进来，同一 transition
/// 下的多次调用（initial / target / pending）共享同一份记录，语义等价。
pub fn targetEnterExit<S, Visible>(
    transition: &Transition<S>,
    visible: &Visible,
    hasBeenVisible: &MutableState<bool>,
    state: &S,
) -> EnterExitState
where
    S: Clone + PartialEq + 'static,
    Visible: Fn(&S) -> bool,
{
    if transition.isSeeking() {
        // 对齐 Kotlin 的 seeking 分支：由 target/current 直接推导，不动 hasBeenVisible。
        if visible(state) {
            return EnterExitState::Visible;
        }
        return if visible(&transition.currentState()) {
            EnterExitState::PostExit
        } else {
            EnterExitState::PreEnter
        };
    }
    let localPendingTargetState = transition.pendingTargetState();
    if visible(&transition.currentState())
        || localPendingTargetState
            .as_ref()
            .is_some_and(|pending| visible(pending))
    {
        if !hasBeenVisible.get() {
            hasBeenVisible.set(true);
        }
    }
    if visible(state) {
        EnterExitState::Visible
    } else if localPendingTargetState
        .as_ref()
        .is_some_and(|pending| visible(pending))
    {
        EnterExitState::PreEnter
    } else if hasBeenVisible.get() {
        EnterExitState::PostExit
    } else {
        EnterExitState::PreEnter
    }
}

/// 对齐 `@Composable internal fun <T> AnimatedEnterExitImpl(...)`。
///
/// `content` 收到作用域与内置 enter/exit 句柄；本轮不渲染内容时不会被调用。
/// `onLookaheadMeasured` / `mutableTransformData` 两个参数未移植（见模块头）。
pub fn AnimatedEnterExitImpl<S, Visible, Dispose, Content>(
    transition: &Transition<S>,
    visible: Visible,
    enter: EnterTransition,
    exit: ExitTransition,
    shouldDisposeBlock: Dispose,
    forceVisible: bool,
    content: Content,
) -> Option<AnimatedVisibilityScope>
where
    S: Clone + PartialEq + 'static,
    Visible: Fn(&S) -> bool,
    Dispose: Fn(EnterExitState, EnterExitState) -> bool,
    Content: FnOnce(&AnimatedVisibilityScope, &EnterExitHandle),
{
    animatedEnterExitImplKeyed(
        transition,
        &[],
        visible,
        enter,
        exit,
        shouldDisposeBlock,
        forceVisible,
        content,
    )
}

/// [`AnimatedEnterExitImpl`] 的 keyed 变体，供 `AnimatedContent` 使用。
///
/// Kotlin 靠 `key(...)` 组区分同一调用点的多个条目；本工程的槽位按 scope 内的调用
/// 顺序分配，因此这里用 [`inSlotScope`] 给每个条目派生独立作用域（key 仍并入 remember
/// 的 keys，保证同一条目跨重组复用同一槽位）。
#[allow(clippy::too_many_arguments)]
pub fn AnimatedEnterExitImplKeyed<S, Visible, Dispose, Content>(
    transition: &Transition<S>,
    extraKeys: &[u64],
    visible: Visible,
    enter: EnterTransition,
    exit: ExitTransition,
    shouldDisposeBlock: Dispose,
    forceVisible: bool,
    content: Content,
) -> Option<AnimatedVisibilityScope>
where
    S: Clone + PartialEq + 'static,
    Visible: Fn(&S) -> bool,
    Dispose: Fn(EnterExitState, EnterExitState) -> bool,
    Content: FnOnce(&AnimatedVisibilityScope, &EnterExitHandle),
{
    animatedEnterExitImplKeyed(
        transition,
        extraKeys,
        visible,
        enter,
        exit,
        shouldDisposeBlock,
        forceVisible,
        content,
    )
}

fn animatedEnterExitImplKeyed<S, Visible, Dispose, Content>(
    transition: &Transition<S>,
    extraKeys: &[u64],
    visible: Visible,
    enter: EnterTransition,
    exit: ExitTransition,
    shouldDisposeBlock: Dispose,
    forceVisible: bool,
    content: Content,
) -> Option<AnimatedVisibilityScope>
where
    S: Clone + PartialEq + 'static,
    Visible: Fn(&S) -> bool,
    Dispose: Fn(EnterExitState, EnterExitState) -> bool,
    Content: FnOnce(&AnimatedVisibilityScope, &EnterExitHandle),
{
    let localPendingTargetState = transition.pendingTargetState();
    let shouldCompose = forceVisible
        || visible(&transition.targetState())
        || visible(&transition.currentState())
        || localPendingTargetState
            .as_ref()
            .is_some_and(|pending| visible(pending))
        || transition.isSeeking()
        || transition.hasInitialValueAnimations();
    if !shouldCompose {
        return None;
    }

    // 条目自己的槽位空间：内部 `remember`（hasBeenVisible / scope）、`createChildTransitionKeyed`
    // 与内容块登记的 effect 都落在这里，条目数量变化不再造成下标漂移。
    let entryKey = mixKeys(&joinKeys(transition.token(), extraKeys));
    inSlotScope(entryKey, move || {
        let beenVisibleKeys = joinKeys(transition.token(), extraKeys);
        let hasBeenVisible = rememberWithKeys(&beenVisibleKeys, || mutableStateOf(false));
        let childTransition = {
            let host = transition.clone();
            let recorded = hasBeenVisible;
            let mapper = move |state: &S| targetEnterExit(&host, &visible, &recorded, state);
            transition.createChildTransitionKeyed("EnterExitTransition", extraKeys, mapper)
        };

        // Kotlin 把 tracker 结果提到这一层再传给 createEnterExitModifier，以免 Layout 节点
        // 临时销毁时丢失 enter/exit 追踪；这里同样先算好再交给 animateEnterExitWithState。
        let modifierState: EnterExitModifierState =
            updateEnterExitModifierState(&childTransition, &enter, &exit);

        let exitFinished = exitFinishedOf(&childTransition);
        // Kotlin 用 `computedStateOf` 包了一层派生状态；其依赖（childTransition 的 current/target）
        // 在组合期都是可观察读取，因此直接求值与派生状态等价。
        let shouldDisposeAfterExit = exitFinished
            && shouldDisposeBlock(childTransition.currentState(), childTransition.targetState());

        let scope = rememberWithKeys(&joinKeys(childTransition.token(), extraKeys), {
            let child = childTransition.clone();
            move || AnimatedVisibilityScope::new(child)
        });

        if exitFinished && shouldDisposeAfterExit {
            // 退出完成且应该销毁：对齐 Kotlin 不再产出 Layout。
            scope.setBuiltin(None);
            return Some(scope);
        }

        let builtin = animateEnterExitWithState(&childTransition, modifierState, "Built-in");
        scope.setBuiltin(Some(builtin.clone()));
        content(&scope, &builtin);
        Some(scope)
    })
}

/// 把 transition 标识与额外 key 拼成 remember 的 keys。
fn joinKeys(token: u64, extraKeys: &[u64]) -> Vec<u64> {
    let mut keys = vec![token];
    keys.extend_from_slice(extraKeys);
    keys
}

/// `AnimatedVisibility` 的默认销毁判据，对齐 Kotlin 传入的
/// `{ current, target -> current == target && target == PostExit }`。
pub fn defaultShouldDisposeBlock(current: EnterExitState, target: EnterExitState) -> bool {
    current == target && target == EnterExitState::PostExit
}

/// 可见性谓词的默认实现，对齐 Kotlin 的 `{ it }`。
pub fn identityVisible(state: &bool) -> bool {
    *state
}

/// 对齐 `@Composable internal fun <T> AnimatedVisibilityImpl(...)`。
pub fn AnimatedVisibilityImpl<S, Visible, Content>(
    transition: &Transition<S>,
    visible: Visible,
    enter: EnterTransition,
    exit: ExitTransition,
    content: Content,
) -> Option<AnimatedVisibilityScope>
where
    S: Clone + PartialEq + 'static,
    Visible: Fn(&S) -> bool,
    Content: FnOnce(&AnimatedVisibilityScope, &EnterExitHandle),
{
    AnimatedEnterExitImpl(
        transition,
        visible,
        enter,
        exit,
        defaultShouldDisposeBlock,
        false,
        content,
    )
}

/// 对齐 `AnimatedVisibility(visibleState, enter, exit, label, content)`。
pub fn AnimatedVisibility<Content>(
    visibleState: &MutableTransitionState<bool>,
    enter: EnterTransition,
    exit: ExitTransition,
    label: &str,
    content: Content,
) -> Option<AnimatedVisibilityScope>
where
    Content: FnOnce(&AnimatedVisibilityScope, &EnterExitHandle),
{
    let transition = rememberMutableTransition(visibleState, Some(label));
    AnimatedVisibilityImpl(&transition, identityVisible, enter, exit, content)
}

/// 采用 Kotlin 默认参数（`fadeIn() + expandIn()` / `fadeOut() + shrinkOut()`）的
/// [`AnimatedVisibility`]。
pub fn AnimatedVisibilityDefaults<Content>(
    visibleState: &MutableTransitionState<bool>,
    content: Content,
) -> Option<AnimatedVisibilityScope>
where
    Content: FnOnce(&AnimatedVisibilityScope, &EnterExitHandle),
{
    AnimatedVisibility(
        visibleState,
        fadeInDefaults() + expandInDefaults(),
        fadeOutDefaults() + shrinkOutDefaults(),
        "AnimatedVisibility",
        content,
    )
}

/// 对齐 `AnimatedVisibility(visible, enter, exit, label, content)`。
///
/// Kotlin 内部 `remember { MutableTransitionState(false) }.apply { targetState = visible }`，
/// 这里等价地按 label 记住状态对象，并在目标值变化时写入。
pub fn AnimatedVisibilityOf<Content>(
    visible: bool,
    enter: EnterTransition,
    exit: ExitTransition,
    label: &str,
    content: Content,
) -> Option<AnimatedVisibilityScope>
where
    Content: FnOnce(&AnimatedVisibilityScope, &EnterExitHandle),
{
    let state = rememberWithKeys(&[labelHash(label)], || MutableTransitionState::new(false));
    if state.targetState() != visible {
        state.setTargetState(visible);
    }
    AnimatedVisibility(&state, enter, exit, label, content)
}

/// 采用 Kotlin 默认参数的 [`AnimatedVisibilityOf`]。
pub fn AnimatedVisibilityOfDefaults<Content>(
    visible: bool,
    content: Content,
) -> Option<AnimatedVisibilityScope>
where
    Content: FnOnce(&AnimatedVisibilityScope, &EnterExitHandle),
{
    AnimatedVisibilityOf(
        visible,
        fadeInDefaults() + expandInDefaults(),
        fadeOutDefaults() + shrinkOutDefaults(),
        "AnimatedVisibility",
        content,
    )
}

/// 对齐 `RowScope.AnimatedVisibility(visibleState, enter, exit, label, content)`。
pub fn RowAnimatedVisibility<Content>(
    visibleState: &MutableTransitionState<bool>,
    enter: EnterTransition,
    exit: ExitTransition,
    label: &str,
    content: Content,
) -> Option<AnimatedVisibilityScope>
where
    Content: FnOnce(&AnimatedVisibilityScope, &EnterExitHandle),
{
    AnimatedVisibility(visibleState, enter, exit, label, content)
}

/// `RowScope` 版本的默认 enter/exit：`expandHorizontally() + fadeIn()`。
pub fn RowAnimatedVisibilityDefaults<Content>(
    visibleState: &MutableTransitionState<bool>,
    content: Content,
) -> Option<AnimatedVisibilityScope>
where
    Content: FnOnce(&AnimatedVisibilityScope, &EnterExitHandle),
{
    RowAnimatedVisibility(
        visibleState,
        expandHorizontallyDefaults() + fadeInDefaults(),
        shrinkHorizontallyDefaults() + fadeOutDefaults(),
        "AnimatedVisibility",
        content,
    )
}

/// 对齐 `ColumnScope.AnimatedVisibility(visibleState, enter, exit, label, content)`。
pub fn ColumnAnimatedVisibility<Content>(
    visibleState: &MutableTransitionState<bool>,
    enter: EnterTransition,
    exit: ExitTransition,
    label: &str,
    content: Content,
) -> Option<AnimatedVisibilityScope>
where
    Content: FnOnce(&AnimatedVisibilityScope, &EnterExitHandle),
{
    AnimatedVisibility(visibleState, enter, exit, label, content)
}

/// `ColumnScope` 版本的默认 enter/exit：`expandVertically() + fadeIn()`。
pub fn ColumnAnimatedVisibilityDefaults<Content>(
    visibleState: &MutableTransitionState<bool>,
    content: Content,
) -> Option<AnimatedVisibilityScope>
where
    Content: FnOnce(&AnimatedVisibilityScope, &EnterExitHandle),
{
    ColumnAnimatedVisibility(
        visibleState,
        expandVerticallyDefaults() + fadeInDefaults(),
        shrinkVerticallyDefaults() + fadeOutDefaults(),
        "AnimatedVisibility",
        content,
    )
}

/// 对齐 `Transition<T>.AnimatedVisibility(visible, enter, exit, content)`。
pub fn TransitionAnimatedVisibility<S, Visible, Content>(
    transition: &Transition<S>,
    visible: Visible,
    enter: EnterTransition,
    exit: ExitTransition,
    content: Content,
) -> Option<AnimatedVisibilityScope>
where
    S: Clone + PartialEq + 'static,
    Visible: Fn(&S) -> bool,
    Content: FnOnce(&AnimatedVisibilityScope, &EnterExitHandle),
{
    AnimatedVisibilityImpl(transition, visible, enter, exit, content)
}

/// 对齐 `DeferredTransition<T>.DeferredAnimatedVisibility(...)`。
///
/// Kotlin 的 `mutableTransform` 未移植（见模块头），因此本函数与
/// [`TransitionAnimatedVisibility`] 目前实现相同，保留独立入口只为对齐 API 表面；
/// 延迟阶段（`pendingTargetState`）的判定已经由 [`AnimatedEnterExitImpl`] 覆盖。
pub fn DeferredAnimatedVisibility<S, Visible, Content>(
    transition: &Transition<S>,
    visible: Visible,
    enter: EnterTransition,
    exit: ExitTransition,
    content: Content,
) -> Option<AnimatedVisibilityScope>
where
    S: Clone + PartialEq + 'static,
    Visible: Fn(&S) -> bool,
    Content: FnOnce(&AnimatedVisibilityScope, &EnterExitHandle),
{
    AnimatedVisibilityImpl(transition, visible, enter, exit, content)
}

/// 标签的稳定哈希，供 `rememberWithKeys` 使用。
fn labelHash(label: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in label.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}
