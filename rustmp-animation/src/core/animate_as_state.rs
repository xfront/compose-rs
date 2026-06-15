//! 对齐 `AnimateAsState.kt`：`animate*AsState` 一族「发射后不管」的组合期动画。
//!
//! Kotlin 侧的实现要点是 `remember { AnimateAsState(..) }` + `SideEffect { state.update(..) }`，
//! 内部用 `coroutineScope.launch { animatable.animateTo(target, spec); finishedListener?.invoke(value) }`
//! 驱动。本层按工程约定去掉协程：
//! - `launch` → [`Animatable::animateTo`]（立即返回句柄，逐帧推进交给 [`crate::driver`]）；
//! - `job?.cancel()` → [`Animatable::interrupt`]（保留速度，让新目标延续动量）；
//! - `launch` 块结尾的 `finishedListener` → [`Animatable::setEndCallback`]，
//!   并只在 `Finished` / `BoundReached` 时回调（`Cancelled` 对应 Kotlin 的协程取消路径）。
//!
//! Kotlin 的 `animateValueAsState` 返回 `State<T>`；这里返回 [`AnimateAsState`]，
//! 它同时提供 [`AnimateAsState::value`] / [`AnimateAsState::asState`] 两种读取方式。
//!
//! 有意未移植：`AnimateAsStateToolingHandle`（Android Studio 动画预览的工具链挂钩）。

use std::cell::{Cell, RefCell};
use std::fmt;
use std::rc::Rc;

use rustmp_runtime::prelude::{disposableEffectUnit, mutableStateOf, remember, sideEffect};
use rustmp_runtime::runtime::MutableState;

use crate::core::animatable::{endBlock, Animatable, AnimationEndReason, AnimationResult};
use crate::core::animation::ConverterRef;
use crate::core::spec::{AnimationSpec, SpringSpec, DAMPING_RATIO_NO_BOUNCY, STIFFNESS_MEDIUM};

/// 动画结束监听器，对齐 Kotlin 的 `((T) -> Unit)?`。
pub type FinishedListener<T> = Rc<dyn Fn(T)>;

/// 把转换器的默认可见性阈值展开成 `T`，对齐 Kotlin 各类型的 `Xxx.VisibilityThreshold`。
///
/// 阈值以「逐维 f32」表达，需要先借一个样本值确定维度，再换算回值类型。
pub fn defaultVisibilityThresholdOf<T: Clone + 'static>(
    typeConverter: &ConverterRef<T>,
    sample: &T,
) -> Option<T> {
    let threshold = typeConverter.defaultVisibilityThreshold()?;
    let mut vector = typeConverter.convertToVector(sample);
    for index in 0..vector.dimens() {
        vector.set(index, threshold);
    }
    Some(typeConverter.convertFromVector(&vector))
}

/// 类型默认的弹簧规格，对齐 `dpDefaultSpring` / `intDefaultSpring` 一类的模块级常量。
pub fn defaultSpringFor<T: Clone + 'static>(
    typeConverter: &ConverterRef<T>,
    sample: &T,
) -> AnimationSpec<T> {
    AnimationSpec::Spring(SpringSpec {
        dampingRatio: DAMPING_RATIO_NO_BOUNCY,
        stiffness: STIFFNESS_MEDIUM,
        visibilityThreshold: defaultVisibilityThresholdOf(typeConverter, sample),
    })
}

struct AnimateAsStateInner<T: Clone + 'static> {
    animatable: MutableState<Animatable<T>>,
    animationSpec: RefCell<AnimationSpec<T>>,
    finishedListener: RefCell<Option<FinishedListener<T>>>,
}

/// `animate*AsState` 的返回容器，对齐私有类 `AnimateAsState`。
///
/// 克隆共享同一份底层状态（与 Kotlin 的对象引用一致）。
pub struct AnimateAsState<T: Clone + 'static> {
    inner: Rc<AnimateAsStateInner<T>>,
}

impl<T: Clone + 'static> AnimateAsState<T> {
    /// 对齐 `AnimateAsState(initialValue, typeConverter, animationSpec, visibilityThreshold, label, finishedListener, coroutineScope)`。
    pub fn new(
        initialValue: T,
        typeConverter: ConverterRef<T>,
        animationSpec: AnimationSpec<T>,
        visibilityThreshold: Option<T>,
        label: &str,
        finishedListener: Option<FinishedListener<T>>,
    ) -> Self {
        let animatable = Animatable::new(
            initialValue,
            typeConverter,
            visibilityThreshold.clone(),
            label,
        );
        let resolved = Self::resolveAnimationSpec(
            &animatable.typeConverter(),
            animationSpec,
            &visibilityThreshold,
        );
        let me = Self {
            inner: Rc::new(AnimateAsStateInner {
                animatable: mutableStateOf(animatable.clone()),
                animationSpec: RefCell::new(resolved),
                finishedListener: RefCell::new(finishedListener),
            }),
        };
        me.attachEndCallback(&animatable);
        me
    }

    /// 底层 [`Animatable`]；需要取消/夹界等更细的控制时直接使用。
    pub fn animatable(&self) -> Animatable<T> {
        self.inner.animatable.get()
    }

    /// 当前动画值（读取会登记组合依赖）。
    pub fn value(&self) -> T {
        self.animatable().value()
    }

    /// 可观察的值状态，对齐 Kotlin 的 `valueState`。
    ///
    /// 转换器或标签变化会替换内部 `Animatable`，此时返回的槽位随之改变，
    /// 与 Kotlin 的 `valueState = newAnimatable.asState()` 等价。
    pub fn asState(&self) -> MutableState<T> {
        self.animatable().asState()
    }

    /// 本轮实际使用的规格（已套用 `visibilityThreshold` 覆盖）。
    pub fn animationSpec(&self) -> AnimationSpec<T> {
        self.inner.animationSpec.borrow().clone()
    }

    /// 当前动画目标值。
    pub fn targetValue(&self) -> T {
        self.animatable().targetValue()
    }

    /// 是否正在动画。
    pub fn isRunning(&self) -> bool {
        self.animatable().isRunning()
    }

    /// 动画标签。
    pub fn label(&self) -> String {
        self.animatable().label()
    }

    /// 替换结束监听器（对齐 Kotlin 的 `var finishedListener`）。
    pub fn setFinishedListener(&self, finishedListener: Option<FinishedListener<T>>) {
        *self.inner.finishedListener.borrow_mut() = finishedListener;
    }

    /// 实例标识，供 `DisposableEffect` 的 keys 使用。
    pub fn token(&self) -> u64 {
        Rc::as_ptr(&self.inner) as *const () as usize as u64
    }

    /// 立即停下（对齐协程 scope 被取消）；离开组合时由 `DisposableEffect` 调用。
    pub fn stop(&self) {
        self.animatable().stop();
    }

    /// 对齐 `update(target, typeConverter, animationSpec, visibilityThreshold, label, finishedListener)`。
    pub fn update(
        &self,
        target: T,
        typeConverter: ConverterRef<T>,
        animationSpec: AnimationSpec<T>,
        visibilityThreshold: Option<T>,
        label: &str,
        finishedListener: Option<FinishedListener<T>>,
    ) {
        let current = self.animatable();
        let mut restartAnimation = false;
        let mut isInterrupted = false;
        // Kotlin 用 `!==` 比较转换器、`!=` 比较 label；这里转换器比指针、label 比字符串。
        let converterChanged =
            !Rc::ptr_eq(&current.typeConverter(), &typeConverter) || current.label() != label;
        let animatable = if converterChanged {
            isInterrupted = current.isRunning();
            let created = Animatable::new(
                current.value(),
                typeConverter.clone(),
                visibilityThreshold.clone(),
                label,
            );
            self.inner.animatable.set(created.clone());
            self.attachEndCallback(&created);
            restartAnimation = true;
            created
        } else {
            current
        };
        let converter = animatable.typeConverter();
        if !sameValue(&converter, &animatable.targetValue(), &target) {
            isInterrupted = isInterrupted || animatable.isRunning();
            restartAnimation = true;
        }
        let resolved = Self::resolveAnimationSpec(&converter, animationSpec, &visibilityThreshold);
        *self.inner.animationSpec.borrow_mut() = resolved.clone();
        *self.inner.finishedListener.borrow_mut() = finishedListener;
        if restartAnimation {
            self.restartAnimation(&animatable, target, resolved, isInterrupted);
        }
    }

    /// 对齐 `private fun restartAnimation(newTarget, animSpec, isInterrupted)`。
    fn restartAnimation(
        &self,
        animatable: &Animatable<T>,
        newTarget: T,
        animSpec: AnimationSpec<T>,
        isInterrupted: bool,
    ) {
        // job?.cancel()：打断在跑的动画，但保留速度以便延续动量。
        animatable.interrupt();
        if sameValue(&animatable.typeConverter(), &animatable.targetValue(), &newTarget) {
            return;
        }
        let specToUse = match &animSpec {
            AnimationSpec::InterruptionAware(aware) => {
                if isInterrupted {
                    aware.interruptionSpec.clone()
                } else {
                    aware.animationSpec.clone()
                }
            }
            other => other.clone(),
        };
        animatable.animateTo(newTarget, specToUse);
    }

    /// 把 `finishedListener` 接到 `Animatable` 的结束回执上。
    fn attachEndCallback(&self, animatable: &Animatable<T>) {
        let slot = self.inner.finishedListener.clone();
        animatable.setEndCallback(endBlock(move |result: AnimationResult<T>, reason| {
            // Cancelled 对应 Kotlin 的 CancellationException：不回调 finishedListener。
            if !matches!(
                reason,
                AnimationEndReason::Finished | AnimationEndReason::BoundReached
            ) {
                return;
            }
            let listener = slot.borrow().clone();
            if let Some(listener) = listener {
                listener(result.endState.value().clone());
            }
        }));
    }

    /// 对齐 `resolveAnimationSpec`：仅对 [`AnimationSpec::Spring`] 生效的阈值覆盖。
    fn resolveAnimationSpec(
        converter: &ConverterRef<T>,
        spec: AnimationSpec<T>,
        visibilityThreshold: &Option<T>,
    ) -> AnimationSpec<T> {
        let Some(threshold) = visibilityThreshold.as_ref() else {
            return spec;
        };
        let spring = match &spec {
            AnimationSpec::Spring(spring) => {
                Some((spring.dampingRatio, spring.stiffness, spring.visibilityThreshold.clone()))
            }
            _ => None,
        };
        let Some((dampingRatio, stiffness, current)) = spring else {
            return spec;
        };
        let changed = match &current {
            Some(value) => {
                converter.convertToVector(value) != converter.convertToVector(threshold)
            }
            None => true,
        };
        if !changed {
            return spec;
        }
        AnimationSpec::Spring(SpringSpec {
            dampingRatio,
            stiffness,
            visibilityThreshold: Some(threshold.clone()),
        })
    }
}

/// 值相等性一律走转换后的向量：本工程的 `T` 不要求 `PartialEq`。
fn sameValue<T: Clone + 'static>(converter: &ConverterRef<T>, a: &T, b: &T) -> bool {
    converter.convertToVector(a) == converter.convertToVector(b)
}

impl<T: Clone + 'static> Clone for AnimateAsState<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T: Clone + 'static> PartialEq for AnimateAsState<T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.inner, &other.inner)
    }
}

impl<T: Clone + 'static> fmt::Debug for AnimateAsState<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnimateAsState")
            .field("label", &self.label())
            .field("isRunning", &self.isRunning())
            .finish_non_exhaustive()
    }
}

/// 对齐 `animateValueAsState(targetValue, typeConverter, animationSpec, visibilityThreshold, label, finishedListener)`。
///
/// 必须在组合上下文中调用；返回值克隆共享同一份动画状态。
pub fn animateValueAsState<T: Clone + 'static>(
    targetValue: T,
    typeConverter: ConverterRef<T>,
    animationSpec: AnimationSpec<T>,
    visibilityThreshold: Option<T>,
    label: &str,
    finishedListener: Option<FinishedListener<T>>,
) -> AnimateAsState<T> {
    let created = Rc::new(Cell::new(false));
    let state = remember({
        let created = created.clone();
        let initialValue = targetValue.clone();
        let converter = typeConverter.clone();
        let spec = animationSpec.clone();
        let threshold = visibilityThreshold.clone();
        let label = label.to_string();
        let listener = finishedListener.clone();
        move || {
            created.set(true);
            AnimateAsState::new(initialValue, converter, spec, threshold, &label, listener)
        }
    });
    if !created.get() {
        // 非首次组合：把新参数在 SideEffect 里灌进去，避免组合期改状态。
        let updater = state.clone();
        let target = targetValue.clone();
        let converter = typeConverter.clone();
        let spec = animationSpec.clone();
        let threshold = visibilityThreshold.clone();
        let label = label.to_string();
        let listener = finishedListener.clone();
        sideEffect(move || {
            updater.update(
                target.clone(),
                converter.clone(),
                spec.clone(),
                threshold.clone(),
                &label,
                listener.clone(),
            );
        });
    }
    // 离开组合时停掉动画，对齐 Kotlin 的 rememberCoroutineScope 被取消。
    let token = state.token();
    let disposer = state.clone();
    disposableEffectUnit(&[token], move || disposer.stop());
    state
}

/// 对齐 `animateFloatAsState(targetValue, animationSpec, visibilityThreshold, label, finishedListener)`。
///
/// `visibilityThreshold` 传 `None` 表示沿用 `animationSpec` 内的阈值（Kotlin 传默认值 0.01f
/// 时也是这个语义）。
pub fn animateFloatAsStateWith(
    targetValue: f32,
    animationSpec: AnimationSpec<f32>,
    visibilityThreshold: Option<f32>,
    label: &str,
    finishedListener: Option<FinishedListener<f32>>,
) -> AnimateAsState<f32> {
    let converter: ConverterRef<f32> = Rc::new(crate::core::FloatVectorConverter);
    let resolved = match (&animationSpec, &visibilityThreshold) {
        // 对齐 Kotlin：默认规格 + 非默认阈值时，重建一个带阈值的 spring。
        (AnimationSpec::Spring(spring), Some(threshold))
            if spring.visibilityThreshold.is_none() && spring.dampingRatio == DAMPING_RATIO_NO_BOUNCY
                && spring.stiffness == STIFFNESS_MEDIUM =>
        {
            AnimationSpec::Spring(SpringSpec {
                dampingRatio: DAMPING_RATIO_NO_BOUNCY,
                stiffness: STIFFNESS_MEDIUM,
                visibilityThreshold: Some(*threshold),
            })
        }
        _ => animationSpec.clone(),
    };
    animateValueAsState(
        targetValue,
        converter,
        resolved,
        visibilityThreshold,
        label,
        finishedListener,
    )
}

/// 默认弹簧 + 默认标签的 `animateFloatAsState`。
pub fn animateFloatAsState(targetValue: f32) -> AnimateAsState<f32> {
    let converter: ConverterRef<f32> = Rc::new(crate::core::FloatVectorConverter);
    let spec = defaultSpringFor(&converter, &targetValue);
    animateValueAsState(targetValue, converter, spec, None, "FloatAnimation", None)
}

/// 带标签与规格的 `animateFloatAsState` 便捷形式。
pub fn animateFloatAsStateLabeled(
    targetValue: f32,
    label: &str,
    animationSpec: AnimationSpec<f32>,
    finishedListener: Option<FinishedListener<f32>>,
) -> AnimateAsState<f32> {
    animateFloatAsStateWith(targetValue, animationSpec, None, label, finishedListener)
}

/// 为其余值类型生成 `<type>AsState` / `<type>AsStateWith` 一对入口。
macro_rules! define_animate_as_state {
    ($name:ident, $name_with:ident, $ty:ty, $converter:expr, $label:literal) => {
        /// 使用默认类型弹簧（对齐 Kotlin 的 `xxxDDefaultSpring`）与默认标签。
        pub fn $name(targetValue: $ty) -> AnimateAsState<$ty> {
            let converter: ConverterRef<$ty> = Rc::new($converter);
            let spec = defaultSpringFor(&converter, &targetValue);
            animateValueAsState(targetValue, converter, spec, None, $label, None)
        }

        /// 自定义规格、标签与结束监听的版本。
        pub fn $name_with(
            targetValue: $ty,
            animationSpec: AnimationSpec<$ty>,
            label: &str,
            finishedListener: Option<FinishedListener<$ty>>,
        ) -> AnimateAsState<$ty> {
            let converter: ConverterRef<$ty> = Rc::new($converter);
            animateValueAsState(
                targetValue,
                converter,
                animationSpec,
                None,
                label,
                finishedListener,
            )
        }
    };
}

define_animate_as_state!(
    animateDpAsState,
    animateDpAsStateWith,
    crate::core::Dp,
    crate::core::DpVectorConverter,
    "DpAnimation"
);
define_animate_as_state!(
    animateSizeAsState,
    animateSizeAsStateWith,
    crate::core::Size,
    crate::core::SizeVectorConverter,
    "SizeAnimation"
);
define_animate_as_state!(
    animateOffsetAsState,
    animateOffsetAsStateWith,
    crate::core::Offset,
    crate::core::OffsetVectorConverter,
    "OffsetAnimation"
);
define_animate_as_state!(
    animateRectAsState,
    animateRectAsStateWith,
    crate::core::Rect,
    crate::core::RectVectorConverter,
    "RectAnimation"
);
define_animate_as_state!(
    animateIntAsState,
    animateIntAsStateWith,
    i32,
    crate::core::IntVectorConverter,
    "IntAnimation"
);
define_animate_as_state!(
    animateIntOffsetAsState,
    animateIntOffsetAsStateWith,
    crate::core::IntOffset,
    crate::core::IntOffsetVectorConverter,
    "IntOffsetAnimation"
);
define_animate_as_state!(
    animateIntSizeAsState,
    animateIntSizeAsStateWith,
    crate::core::IntSize,
    crate::core::IntSizeVectorConverter,
    "IntSizeAnimation"
);
define_animate_as_state!(
    animateDpOffsetAsState,
    animateDpOffsetAsStateWith,
    crate::core::DpOffset,
    crate::core::DpOffsetVectorConverter,
    "DpOffsetAnimation"
);

/// 颜色动画入口（对齐 `androidx.compose.animation.animateColorAsState`）。
///
/// Kotlin 里它位于 `animation` 模块（依赖 `Color.VectorConverter`）；本工程的
/// `Color` 是 `[f32; 4]`，直接复用 animation-core 的转换器。
pub fn animateColorAsState(
    targetValue: rustmp_runtime::runtime::Color,
) -> AnimateAsState<rustmp_runtime::runtime::Color> {
    let converter: ConverterRef<rustmp_runtime::runtime::Color> =
        Rc::new(crate::core::ColorVectorConverter);
    let spec = defaultSpringFor(&converter, &targetValue);
    animateValueAsState(
        targetValue,
        converter,
        spec,
        None,
        "ColorAnimation",
        None,
    )
}

/// 自定义规格的颜色动画。
pub fn animateColorAsStateWith(
    targetValue: rustmp_runtime::runtime::Color,
    animationSpec: AnimationSpec<rustmp_runtime::runtime::Color>,
    label: &str,
    finishedListener: Option<FinishedListener<rustmp_runtime::runtime::Color>>,
) -> AnimateAsState<rustmp_runtime::runtime::Color> {
    let converter: ConverterRef<rustmp_runtime::runtime::Color> =
        Rc::new(crate::core::ColorVectorConverter);
    animateValueAsState(
        targetValue,
        converter,
        animationSpec,
        None,
        label,
        finishedListener,
    )
}
