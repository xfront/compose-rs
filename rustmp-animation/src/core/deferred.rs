//! 对齐 `DeferredTargetAnimation.kt`。
//!
//! Kotlin 版在 `updateTarget` 里用 `coroutineScope.launch { animateTo(..) }` 启动动画；
//! 本层按工程约定改为「调用方按帧推进」，`animateTo` 只是把逐帧逻辑注册进
//! [`crate::driver`]，因此这里无需 `coroutineScope` 参数，调用即等价于 Kotlin 的
//! 「launch 后立即返回」。

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use rustmp_runtime::prelude::mutableStateOf;
use rustmp_runtime::runtime::MutableState;

use crate::core::animatable::Animatable;
use crate::core::animation::ConverterRef;
use crate::core::spec::AnimationSpec;

/// 目标值延迟确定的动画容器，对齐 `DeferredTargetAnimation<T, V>`。
///
/// 克隆共享同一份底层状态（与 Kotlin 的对象引用一致）。
#[derive(Clone)]
pub struct DeferredTargetAnimation<T: Clone + 'static> {
    inner: Rc<DeferredInner<T>>,
}

struct DeferredInner<T: Clone + 'static> {
    vectorConverter: ConverterRef<T>,
    pendingTarget: MutableState<Option<T>>,
    animatable: RefCell<Option<Animatable<T>>>,
}

impl<T: Clone + 'static> DeferredTargetAnimation<T> {
    /// 对齐 `DeferredTargetAnimation(vectorConverter)`。
    pub fn new(vectorConverter: ConverterRef<T>) -> Self {
        Self {
            inner: Rc::new(DeferredInner {
                vectorConverter,
                pendingTarget: mutableStateOf(None),
                animatable: RefCell::new(None),
            }),
        }
    }

    /// 最近一次 [`DeferredTargetAnimation::updateTarget`] 的目标值。
    pub fn pendingTarget(&self) -> Option<T> {
        self.inner.pendingTarget.get()
    }

    /// 当前动画值；尚未 `updateTarget` 时返回 `None`。
    pub fn value(&self) -> Option<T> {
        self.inner.animatable.borrow().as_ref().map(|anim| anim.value())
    }

    /// 内部 `Animatable` 的目标值；尚未 `updateTarget` 时返回 `None`。
    pub fn target(&self) -> Option<T> {
        self.inner
            .animatable
            .borrow()
            .as_ref()
            .map(|anim| anim.targetValue())
    }

    /// 内部 `Animatable`（可能为 `None`），供上层复用同一份动画状态。
    pub fn animatable(&self) -> Option<Animatable<T>> {
        self.inner.animatable.borrow().clone()
    }

    /// 对齐 `updateTarget(target, coroutineScope, animationSpec)`，返回动画当前值。
    ///
    /// Kotlin 直接比较 `T`；本层的 `T` 不要求 `PartialEq`，故改成比较转换后的向量。
    pub fn updateTarget(&self, target: T, animationSpec: AnimationSpec<T>) -> T {
        self.inner.pendingTarget.set(Some(target.clone()));
        let anim = self.ensureAnimatable(&target);
        let pendingVector = self.inner.vectorConverter.convertToVector(
            &self.inner.pendingTarget.get().expect("pending target just set"),
        );
        let targetVector = self.inner.vectorConverter.convertToVector(&anim.targetValue());
        if targetVector != pendingVector {
            anim.animateTo(target, animationSpec);
        }
        anim.value()
    }

    /// 使用默认弹簧规格的 [`DeferredTargetAnimation::updateTarget`]。
    pub fn updateTargetDefault(&self, target: T) -> T {
        self.updateTarget(target, crate::core::springDefaults())
    }

    /// 懒建内部 `Animatable`，对齐 `animatable ?: Animatable(..).also { .. }`。
    fn ensureAnimatable(&self, target: &T) -> Animatable<T> {
        let mut slot = self.inner.animatable.borrow_mut();
        if let Some(anim) = slot.as_ref() {
            return anim.clone();
        }
        let anim = Animatable::new(
            target.clone(),
            self.inner.vectorConverter.clone(),
            None,
            "DeferredTargetAnimation",
        );
        *slot = Some(anim.clone());
        anim
    }

    /// 对齐 `isIdle`：动画已结束并停在 `pendingTarget`，或从未 `updateTarget`。
    pub fn isIdle(&self) -> bool {
        let pending = self.inner.pendingTarget.get();
        let animatable = self.inner.animatable.borrow().clone();
        let Some(animatable) = animatable else {
            return pending.is_none();
        };
        let running = animatable.isRunning();
        match (&pending, animatable.targetValue()) {
            (Some(pending), target) => {
                let pendingVector = self.inner.vectorConverter.convertToVector(pending);
                let targetVector = self.inner.vectorConverter.convertToVector(&target);
                pendingVector == targetVector && !running
            }
            (None, _) => false,
        }
    }

    /// 打断在跑的动画（Kotlin 靠作用域取消协程，本层显式提供）。
    pub fn cancel(&self) {
        if let Some(animatable) = self.inner.animatable.borrow().as_ref() {
            animatable.stop();
        }
    }
}

impl<T: Clone + 'static> fmt::Debug for DeferredTargetAnimation<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeferredTargetAnimation")
            .field("isIdle", &self.isIdle())
            .finish_non_exhaustive()
    }
}
