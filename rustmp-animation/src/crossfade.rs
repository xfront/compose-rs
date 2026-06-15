//! 对齐 `androidx.compose.animation.Crossfade.kt`。
//!
//! Kotlin 版本在 `Box` 里为每个可见状态渲染一层 `graphicsLayer { alpha = .. }`。本工程没有
//! Layout / graphicsLayer，因此 [`Crossfade`] 只做「状态列表 + alpha 动画」这一半，把结果
//! 以 [`CrossfadeEntry`] 列表交给调用方渲染：
//! - `currentlyVisible` / `contentMap` 的维护逻辑与 Kotlin 逐行对应；
//! - 每个状态的 `animateFloat { if (it == stateForContent) 1f else 0f }` 落成一路
//!   [`TransitionAnimationState`]，由过渡统一按帧推进。
//!
//! 有意未移植：
//! - `Modifier`（容器装饰）：由调用方的布局层负责；
//! - `contentKey: (T) -> Any?` 的默认值 `{ it }`：Rust 没有对象身份，默认实现要求
//!   `T: Hash` 并取哈希值，`CrossfadeWithKey` 允许自定义 key 函数；由于本工程没有
//!   `key(...)` 组，key 只用于「同 key 替换」判定与回传给渲染层做稳定身份。

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use rustmp_runtime::prelude::{disposableEffectUnit, rememberWithKeys};

use crate::core::{
    tweenDefaults, updateTransition, AnimationSpec, ConverterRef, FloatVectorConverter, Transition,
    TransitionAnimationState,
};

/// 内容 key 的擦除形式，对齐 Kotlin 的 `(targetState: T) -> Any?`。
type ContentKeyFn<T> = Rc<dyn Fn(&T) -> u64>;

/// 一个可见状态的渲染条目。
#[derive(Clone, Debug, PartialEq)]
pub struct CrossfadeEntry<T: Clone + 'static> {
    /// 该条目对应的状态。
    pub state: T,
    /// `contentKey(state)`，可直接作为渲染层的稳定 key。
    pub key: u64,
    /// 本帧透明度。
    pub alpha: f32,
}

/// 单个状态的 alpha 子动画。
#[derive(Clone)]
struct CrossfadeSlot<T: Clone + PartialEq + 'static> {
    state: T,
    key: u64,
    animation: TransitionAnimationState<T, f32>,
}

/// 交叉淡入淡出的持有者，对齐 `Transition<T>.Crossfade` 的组合期状态。
///
/// 克隆共享同一份底层状态（与 Kotlin 的对象引用一致）。
pub struct Crossfade<T: Clone + PartialEq + 'static> {
    inner: Rc<CrossfadeInner<T>>,
}

struct CrossfadeInner<T: Clone + PartialEq + 'static> {
    transition: Transition<T>,
    contentKey: ContentKeyFn<T>,
    /// 对齐 `val currentlyVisible = remember { mutableListOf(currentState) }`。
    currentlyVisible: RefCell<Vec<T>>,
    /// 对齐 `val contentMap = remember { mutableScatterMapOf<T, @Composable () -> Unit>() }`；
    /// 这里缓存的是每状态的 alpha 子动画而不是 composable lambda。
    slots: RefCell<Vec<CrossfadeSlot<T>>>,
    animationSpec: RefCell<AnimationSpec<f32>>,
    entries: RefCell<Vec<CrossfadeEntry<T>>>,
    label: String,
}

impl<T: Clone + PartialEq + 'static> Crossfade<T> {
    fn new(
        transition: Transition<T>,
        contentKey: ContentKeyFn<T>,
        animationSpec: AnimationSpec<f32>,
        label: &str,
    ) -> Self {
        Self {
            inner: Rc::new(CrossfadeInner {
                currentlyVisible: RefCell::new(vec![transition.currentState()]),
                transition,
                contentKey,
                slots: RefCell::new(Vec::new()),
                animationSpec: RefCell::new(animationSpec),
                entries: RefCell::new(Vec::new()),
                label: label.to_string(),
            }),
        }
    }

    /// 宿主过渡。
    pub fn transition(&self) -> &Transition<T> {
        &self.inner.transition
    }

    /// 实例标识，供 `DisposableEffect` 的 keys 使用。
    pub fn token(&self) -> u64 {
        Rc::as_ptr(&self.inner) as *const () as usize as u64
    }

    /// 上一轮算出的渲染条目。
    pub fn entries(&self) -> Vec<CrossfadeEntry<T>> {
        self.inner.entries.borrow().clone()
    }

    fn floatConverter() -> ConverterRef<f32> {
        Rc::new(FloatVectorConverter)
    }

    fn clearSlots(&self) {
        let drained: Vec<CrossfadeSlot<T>> = self.inner.slots.borrow_mut().drain(..).collect();
        for slot in drained {
            self.inner.transition.removeAnimation(slot.animation.token());
        }
    }

    /// 对齐 Kotlin 重建 `contentMap` 的那段：为每个可见状态建一路 alpha 动画。
    ///
    /// Kotlin 用 `animateFloat`（位置化 remember）；这里条目数量随状态变化，
    /// 因此直接 `TransitionAnimationState::new` + `addAnimation` 手动登记。
    fn rebuildSlots(&self, visible: &[T]) {
        self.clearSlots();
        let converter = Self::floatConverter();
        let spec = self.inner.animationSpec.borrow().clone();
        let initialState = self.inner.transition.currentState();
        let targetState = self.inner.transition.targetState();
        let label = format!("{} alpha", self.inner.label);
        let mut created = Vec::with_capacity(visible.len());
        for state in visible.iter() {
            let alphaKey = (self.inner.contentKey)(state);
            let initialValue = if *state == initialState { 1.0 } else { 0.0 };
            let animation = TransitionAnimationState::new(
                &self.inner.transition,
                initialValue,
                converter.createZeroVectorFrom(&initialValue),
                converter.clone(),
                &label,
            );
            self.inner.transition.addAnimation(animation.node());
            let target = if *state == targetState { 1.0 } else { 0.0 };
            animation.updateTargetValue(target, spec.clone(), None, None);
            created.push(CrossfadeSlot {
                state: state.clone(),
                key: alphaKey,
                animation,
            });
        }
        *self.inner.slots.borrow_mut() = created;
    }

    /// 对齐 `Transition<T>.Crossfade` 的列表维护 + 渲染阶段：返回本轮需要绘制的条目。
    pub fn update(&self, animationSpec: AnimationSpec<f32>) -> Vec<CrossfadeEntry<T>> {
        *self.inner.animationSpec.borrow_mut() = animationSpec;
        let currentState = self.inner.transition.currentState();
        let targetState = self.inner.transition.targetState();
        let mut visible = self.inner.currentlyVisible.borrow_mut();
        if currentState == targetState && (visible.len() != 1 || visible[0] != targetState) {
            // 动画结束后把中间态全部剔除，对齐 `currentlyVisible.removeAll { it != targetState }`。
            visible.retain(|state| *state == targetState);
            // 对齐 `contentMap.clear()`：同时释掉旧的 alpha 子动画。
            self.clearSlots();
        }
        let targetInMap = self
            .inner
            .slots
            .borrow()
            .iter()
            .any(|slot| slot.state == targetState);
        if !targetInMap {
            // Replace target with the same key if any.
            let targetKey = (self.inner.contentKey)(&targetState);
            match visible
                .iter()
                .position(|state| (self.inner.contentKey)(state) == targetKey)
            {
                None => visible.push(targetState.clone()),
                Some(index) => visible[index] = targetState.clone(),
            }
            self.rebuildSlots(&visible);
        }
        drop(visible);

        let slots = self.inner.slots.borrow();
        let entries = slots
            .iter()
            .map(|slot| CrossfadeEntry {
                state: slot.state.clone(),
                key: slot.key,
                alpha: slot.animation.value(),
            })
            .collect::<Vec<_>>();
        drop(slots);
        *self.inner.entries.borrow_mut() = entries.clone();
        entries
    }

    /// 离开组合时摘掉全部子动画，对齐 Kotlin 的组销毁。
    pub fn dispose(&self) {
        self.clearSlots();
        self.inner.currentlyVisible.borrow_mut().clear();
        *self.inner.entries.borrow_mut() = Vec::new();
    }
}

impl<T: Clone + PartialEq + 'static> Clone for Crossfade<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T: Clone + PartialEq + 'static> PartialEq for Crossfade<T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl<T: Clone + PartialEq + 'static> fmt::Debug for Crossfade<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Crossfade")
            .field("label", &self.inner.label)
            .field("visible", &self.inner.currentlyVisible.borrow().len())
            .finish_non_exhaustive()
    }
}

/// 对齐 `Crossfade(targetState, animationSpec, label, content)`。
///
/// `contentKey` 取 `T` 的哈希（Kotlin 默认 `{ it }` 依赖对象相等性）。
pub fn Crossfade<T>(
    targetState: T,
    animationSpec: AnimationSpec<f32>,
    label: &str,
) -> Crossfade<T>
where
    T: Clone + PartialEq + Hash + 'static,
{
    let key: ContentKeyFn<T> = Rc::new(|state| hashOf(state));
    CrossfadeWithKey(targetState, key, animationSpec, label)
}

/// 采用 Kotlin 默认 `tween()` 规格的 [`Crossfade`]。
pub fn CrossfadeDefaults<T>(targetState: T, label: &str) -> Crossfade<T>
where
    T: Clone + PartialEq + Hash + 'static,
{
    Crossfade(targetState, tweenDefaults(), label)
}

/// 对齐 `Transition<T>.Crossfade(modifier, animationSpec, contentKey, content)`。
pub fn TransitionCrossfade<T>(
    transition: &Transition<T>,
    contentKey: ContentKeyFn<T>,
    animationSpec: AnimationSpec<f32>,
    label: &str,
) -> Crossfade<T>
where
    T: Clone + PartialEq + 'static,
{
    let token = transition.token();
    // 独立槽位作用域：`Crossfade` 的 remember 与 dispose effect 不应被宿主里其他条目
    // （数量可变的动画项）挤占下标，否则条目变化会让 effect 被判定为「离开组合」。
    crate::slots::inSlotScope(crate::slots::mixKeys(&[token]), {
        let transition = transition.clone();
        let label = label.to_string();
        let contentKey = Rc::clone(&contentKey);
        move || {
            let crossfade = rememberWithKeys(&[token], {
                let transition = transition.clone();
                let label = label.clone();
                let contentKey = Rc::clone(&contentKey);
                let spec = animationSpec.clone();
                move || Crossfade::new(transition, contentKey, spec, &label)
            });
            crossfade.update(animationSpec.clone());
            // 离开组合时摘掉子动画，避免过渡里残留已不再渲染的 alpha 动画。
            let disposer = crossfade.clone();
            disposableEffectUnit(&[token], move || disposer.dispose());
            crossfade
        }
    })
}

/// 自定义 `contentKey` 的 [`Crossfade`] 入口。
pub fn CrossfadeWithKey<T>(
    targetState: T,
    contentKey: ContentKeyFn<T>,
    animationSpec: AnimationSpec<f32>,
    label: &str,
) -> Crossfade<T>
where
    T: Clone + PartialEq + 'static,
{
    let transition = updateTransition(targetState, Some(label));
    TransitionCrossfade(&transition, contentKey, animationSpec, label)
}

/// 默认 key：状态的哈希，对齐 Kotlin 的对象相等等价物。
fn hashOf<T: Hash>(state: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    state.hash(&mut hasher);
    hasher.finish()
}
