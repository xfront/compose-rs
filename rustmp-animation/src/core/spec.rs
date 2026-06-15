//! 对齐 `AnimationSpec.kt`：动画规格的配置层。
//!
//! Kotlin 侧 `AnimationSpec<T>` 是带 `vectorize(converter: TwoWayConverter<T, V>)` 的接口，
//! 每个实现类再派生 `FiniteAnimationSpec` / `DurationBasedAnimationSpec` 等子接口。
//! Rust 侧用一个枚举覆盖全部内置规格：既保留了 `PartialEq`（用于跳过重复配置），
//! 也让 `repeatable` 一类包装规格可以直接递归到内层。
//!
//! 与 Kotlin 的差异统一记录在各条目注释中。

use std::rc::Rc;

use crate::core::easing::{Easing, FAST_OUT_SLOW_IN_EASING, LINEAR_EASING};
use crate::core::spline::{ArcMode, ARC_ABOVE, ARC_BELOW, ARC_LINEAR};
use crate::core::vector::TwoWayConverter;
use crate::core::vectorized::{
    StartDelayVectorizedAnimationSpec, VectorizedFloatAnimationSpec, VectorizedInfiniteRepeatableSpec,
    VectorizedKeyframe, VectorizedKeyframesSpec, VectorizedMonoSplineKeyframesSpec,
    VectorizedRepeatableSpec, VectorizedSnapSpec, VectorizedSpecRef, VectorizedSpringSpec,
    VectorizedTweenSpec,
};

/// 对齐 `AnimationConstants.DefaultDurationMillis`。
pub const DEFAULT_DURATION_MILLIS: i32 = 300;

/// `Spring.StiffnessHigh`。
pub const STIFFNESS_HIGH: f32 = 10_000.0;
/// `Spring.StiffnessMedium`（弹簧默认值）。
pub const STIFFNESS_MEDIUM: f32 = 1_500.0;
/// `Spring.StiffnessMediumLow`（进出场动画默认值）。
pub const STIFFNESS_MEDIUM_LOW: f32 = 400.0;
/// `Spring.StiffnessLow`。
pub const STIFFNESS_LOW: f32 = 200.0;
/// `Spring.StiffnessVeryLow`。
pub const STIFFNESS_VERY_LOW: f32 = 50.0;

/// `Spring.DampingRatioHighBouncy`。
pub const DAMPING_RATIO_HIGH_BOUNCY: f32 = 0.2;
/// `Spring.DampingRatioMediumBouncy`。
pub const DAMPING_RATIO_MEDIUM_BOUNCY: f32 = 0.5;
/// `Spring.DampingRatioLowBouncy`。
pub const DAMPING_RATIO_LOW_BOUNCY: f32 = 0.75;
/// `Spring.DampingRatioNoBouncy`（临界阻尼，不反弹）。
pub const DAMPING_RATIO_NO_BOUNCY: f32 = 1.0;

/// 对齐 KMP `Spring` 常量命名空间；业务侧可用 `Spring::STIFFNESS_*` 写法。
pub struct Spring;

impl Spring {
    pub const STIFFNESS_HIGH: f32 = STIFFNESS_HIGH;
    pub const STIFFNESS_MEDIUM: f32 = STIFFNESS_MEDIUM;
    pub const STIFFNESS_MEDIUM_LOW: f32 = STIFFNESS_MEDIUM_LOW;
    pub const STIFFNESS_LOW: f32 = STIFFNESS_LOW;
    pub const STIFFNESS_VERY_LOW: f32 = STIFFNESS_VERY_LOW;
    pub const DAMPING_RATIO_HIGH_BOUNCY: f32 = DAMPING_RATIO_HIGH_BOUNCY;
    pub const DAMPING_RATIO_MEDIUM_BOUNCY: f32 = DAMPING_RATIO_MEDIUM_BOUNCY;
    pub const DAMPING_RATIO_LOW_BOUNCY: f32 = DAMPING_RATIO_LOW_BOUNCY;
    pub const DAMPING_RATIO_NO_BOUNCY: f32 = DAMPING_RATIO_NO_BOUNCY;
}

/// 重复方式，对齐 `RepeatMode`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RepeatMode {
    /// 每次从头开始重播。
    #[default]
    Restart,
    /// 每次把上一轮反向重播。
    Reverse,
}

/// 起始偏移类型，对齐 `StartOffsetType`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StartOffsetType {
    /// 推迟动画开始。
    #[default]
    Delay,
    /// 立即从动画的某个播放时刻开始。
    FastForward,
}

impl StartOffsetType {
    /// Kotlin 内部用带符号的 `Int` 表达两种类型。
    pub fn value(&self) -> i32 {
        match self {
            Self::Delay => -1,
            Self::FastForward => 1,
        }
    }
}

/// 起始偏移，对齐 `value class StartOffset(value: Long)`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StartOffset {
    value: i64,
}

impl StartOffset {
    /// 对齐 `StartOffset(offsetMillis, offsetType = Delay)`。
    pub fn new(offsetMillis: i32, offsetType: StartOffsetType) -> StartOffset {
        StartOffset {
            value: offsetMillis as i64 * offsetType.value() as i64,
        }
    }

    /// 原始带符号值：Delay 为负、FastForward 为正。
    pub fn value(&self) -> i64 {
        self.value
    }

    /// 偏移毫秒数（绝对值）。
    pub fn offsetMillis(&self) -> i32 {
        self.value.abs() as i32
    }

    /// 偏移类型。
    pub fn offsetType(&self) -> StartOffsetType {
        if self.value > 0 {
            StartOffsetType::FastForward
        } else {
            StartOffsetType::Delay
        }
    }
}

/// 对齐 `TweenSpec`。
#[derive(Clone, Debug, PartialEq)]
pub struct TweenSpec {
    /// 时长（毫秒）。
    pub durationMillis: i32,
    /// 启动前等待（毫秒）。
    pub delay: i32,
    /// 缓动曲线。
    pub easing: Easing,
}

impl Default for TweenSpec {
    fn default() -> Self {
        TweenSpec {
            durationMillis: DEFAULT_DURATION_MILLIS,
            delay: 0,
            easing: FAST_OUT_SLOW_IN_EASING,
        }
    }
}

/// 对齐 `SpringSpec`。
#[derive(Clone, Debug, PartialEq)]
pub struct SpringSpec<T> {
    /// 阻尼比。
    pub dampingRatio: f32,
    /// 刚度。
    pub stiffness: f32,
    /// 逐维可见性阈值；`None` 表示用各类型自带的默认阈值。
    pub visibilityThreshold: Option<T>,
}

impl<T> Default for SpringSpec<T> {
    fn default() -> Self {
        SpringSpec {
            dampingRatio: DAMPING_RATIO_NO_BOUNCY,
            stiffness: STIFFNESS_MEDIUM,
            visibilityThreshold: None,
        }
    }
}

/// 对齐 `SnapSpec`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SnapSpec {
    /// 延迟（毫秒）。
    pub delay: i32,
}

/// 对齐 `ArcAnimationSpec`。
#[derive(Clone, Debug, PartialEq)]
pub struct ArcAnimationSpec {
    /// 弧线朝向。
    pub mode: ArcMode,
    /// 时长（毫秒）。
    pub durationMillis: i32,
    /// 延迟（毫秒）。
    pub delayMillis: i32,
    /// 缓动曲线。
    pub easing: Easing,
}

impl Default for ArcAnimationSpec {
    fn default() -> Self {
        ArcAnimationSpec {
            mode: ARC_BELOW,
            durationMillis: DEFAULT_DURATION_MILLIS,
            delayMillis: 0,
            easing: FAST_OUT_SLOW_IN_EASING,
        }
    }
}

/// 单个关键帧，对齐 `KeyframeEntity`。
#[derive(Clone, Debug, PartialEq)]
pub struct KeyframeEntity<T> {
    /// 该时刻的值。
    pub value: T,
    /// 从该时刻起使用的缓动。
    pub easing: Easing,
    /// 从该时刻起使用的弧线模式。
    pub arcMode: ArcMode,
}

/// 关键帧位置：绝对毫秒或时长比例。
#[derive(Clone, Copy, Debug, PartialEq)]
enum KeyframePosition {
    At(i32),
    Fraction(f32),
}

#[derive(Clone, Debug)]
struct KeyframeEntry<T> {
    position: KeyframePosition,
    entity: KeyframeEntity<T>,
}

/// 关键帧配置，对齐 `KeyframesSpecConfig`。
///
/// Kotlin 用 DSL（`0f at 50 with LinearEasing`）就地改写 map 中的实体；这里改为链式
/// builder，位置在 `build` 时才解析，因此 `atFraction` 与 `withDuration` 的先后顺序无关。
#[derive(Clone, Debug)]
pub struct KeyframesSpecConfig<T> {
    /// 时长（毫秒），对齐 `durationMillis`。
    pub durationMillis: i32,
    /// 延迟（毫秒），对齐 `delayMillis`。
    pub delayMillis: i32,
    entries: Vec<KeyframeEntry<T>>,
}

impl<T: Clone> Default for KeyframesSpecConfig<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Clone> KeyframesSpecConfig<T> {
    /// 空配置，时长为 `DefaultDurationMillis`。
    pub fn new() -> KeyframesSpecConfig<T> {
        KeyframesSpecConfig {
            durationMillis: DEFAULT_DURATION_MILLIS,
            delayMillis: 0,
            entries: Vec::new(),
        }
    }

    /// 设置时长。
    pub fn withDuration(mut self, durationMillis: i32) -> Self {
        self.durationMillis = durationMillis;
        self
    }

    /// 设置延迟。
    pub fn withDelay(mut self, delayMillis: i32) -> Self {
        self.delayMillis = delayMillis;
        self
    }

    /// 对齐 `value at timeStamp`。
    pub fn valueAt(self, value: T, timeStampMillis: i32) -> Self {
        self.valueAtWithArcEasing(value, timeStampMillis, ARC_LINEAR, LINEAR_EASING)
    }

    /// 对齐 `value atFraction fraction`。
    pub fn valueAtFraction(self, value: T, fraction: f32) -> Self {
        self.valueAtFractionWithArcEasing(value, fraction, ARC_LINEAR, LINEAR_EASING)
    }

    /// 对齐 `value at timeStamp with easing`。
    pub fn valueAtWithEasing(self, value: T, timeStampMillis: i32, easing: Easing) -> Self {
        self.valueAtWithArcEasing(value, timeStampMillis, ARC_LINEAR, easing)
    }

    /// 对齐 `value at timeStamp using arcMode`。
    pub fn valueAtWithArc(self, value: T, timeStampMillis: i32, arcMode: ArcMode) -> Self {
        self.valueAtWithArcEasing(value, timeStampMillis, arcMode, LINEAR_EASING)
    }

    /// 同时指定弧线模式与缓动。
    pub fn valueAtWithArcEasing(
        mut self,
        value: T,
        timeStampMillis: i32,
        arcMode: ArcMode,
        easing: Easing,
    ) -> Self {
        self.entries.push(KeyframeEntry {
            position: KeyframePosition::At(timeStampMillis),
            entity: KeyframeEntity {
                value,
                easing,
                arcMode,
            },
        });
        self
    }

    /// 以时长比例指定位置，同时给出弧线与缓动。
    pub fn valueAtFractionWithArcEasing(
        mut self,
        value: T,
        fraction: f32,
        arcMode: ArcMode,
        easing: Easing,
    ) -> Self {
        self.entries.push(KeyframeEntry {
            position: KeyframePosition::Fraction(fraction),
            entity: KeyframeEntity {
                value,
                easing,
                arcMode,
            },
        });
        self
    }

    /// 批量追加，对齐 Kotlin 里连续多行 `at` 的写法。
    pub fn values(mut self, items: &[(T, i32)]) -> Self
    where
        T: Copy,
    {
        for (value, timeStamp) in items {
            self = self.valueAt(*value, *timeStamp);
        }
        self
    }

    /// 解析后的「时间 → 关键帧」列表，按时间升序；同一时刻后写入者覆盖前者。
    fn resolved(&self) -> Vec<(i32, KeyframeEntity<T>)> {
        let mut result: Vec<(i32, KeyframeEntity<T>)> = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            let millis = match entry.position {
                KeyframePosition::At(time) => time,
                KeyframePosition::Fraction(fraction) => {
                    (self.durationMillis as f32 * fraction).round() as i32
                }
            };
            match result.iter_mut().find(|(time, _)| *time == millis) {
                Some(slot) => slot.1 = entry.entity.clone(),
                None => result.push((millis, entry.entity.clone())),
            }
        }
        result.sort_by_key(|(time, _)| *time);
        result
    }

    /// 生成 `keyframes { ... }` 规格。
    pub fn build(self) -> AnimationSpec<T> {
        AnimationSpec::Keyframes(KeyframesSpec { config: self })
    }

    /// 生成 `keyframesWithSpline { ... }` 规格；`periodicBias` 取 `0.0..=1.0`，
    /// `None` 对齐 Kotlin 的 `Float.NaN`。
    pub fn buildSpline(self, periodicBias: Option<f32>) -> AnimationSpec<T> {
        AnimationSpec::KeyframesWithSpline(KeyframesWithSplineSpec {
            config: self,
            periodicBias: periodicBias.unwrap_or(f32::NAN),
        })
    }
}

/// 对齐 `KeyframesSpec`。
#[derive(Clone, Debug)]
pub struct KeyframesSpec<T> {
    /// 配置。
    pub config: KeyframesSpecConfig<T>,
}

/// 对齐 `KeyframesWithSplineSpec`。
#[derive(Clone, Debug)]
pub struct KeyframesWithSplineSpec<T> {
    /// 配置。
    pub config: KeyframesSpecConfig<T>,
    /// 周期样条偏置，`NaN` 表示不做周期化处理。
    pub periodicBias: f32,
}

/// 对齐 `RepeatableSpec`。
#[derive(Clone, Debug, PartialEq)]
pub struct RepeatableSpec<T: Clone + 'static> {
    /// 循环次数，至少 1。
    pub iterations: i32,
    /// 被重复的规格，必须是 duration-based。
    pub animation: AnimationSpec<T>,
    /// 重复方式。
    pub repeatMode: RepeatMode,
    /// 起始偏移。
    pub initialStartOffset: StartOffset,
}

/// 对齐 `InfiniteRepeatableSpec`。
#[derive(Clone, Debug, PartialEq)]
pub struct InfiniteRepeatableSpec<T: Clone + 'static> {
    /// 被重复的规格，必须是 duration-based 且不能是 0 时长。
    pub animation: AnimationSpec<T>,
    /// 重复方式。
    pub repeatMode: RepeatMode,
    /// 起始偏移。
    pub initialStartOffset: StartOffset,
}

/// 对齐 `InterruptionAwareAnimationSpec`。
#[derive(Clone, Debug, PartialEq)]
pub struct InterruptionAwareAnimationSpec<T: Clone + 'static> {
    /// 静止起步时使用的规格。
    pub animationSpec: AnimationSpec<T>,
    /// 中途被打断时使用的规格。
    pub interruptionSpec: AnimationSpec<T>,
}

/// 对齐 `StartDelayAnimationSpec`（内部类，此处公开以便 `delayed` 返回）。
#[derive(Clone, Debug, PartialEq)]
pub struct StartDelayAnimationSpec<T: Clone + 'static> {
    /// 被延迟的规格。
    pub animationSpec: AnimationSpec<T>,
    /// 起始延迟（纳秒）。
    pub startDelayNanos: i64,
}

/// 动画规格，对齐 `AnimationSpec<T>` 接口的全部内置实现。
#[derive(Clone)]
pub enum AnimationSpec<T: Clone + 'static> {
    Tween(TweenSpec),
    Spring(SpringSpec<T>),
    Snap(SnapSpec),
    Keyframes(KeyframesSpec<T>),
    KeyframesWithSpline(KeyframesWithSplineSpec<T>),
    Arc(ArcAnimationSpec),
    Repeatable(Box<RepeatableSpec<T>>),
    InfiniteRepeatable(Box<InfiniteRepeatableSpec<T>>),
    InterruptionAware(Box<InterruptionAwareAnimationSpec<T>>),
    Delayed(Box<StartDelayAnimationSpec<T>>),
    /// 自定义：直接给出多维规格工厂，对齐 Kotlin 自建 `VectorizedAnimationSpec` 实现。
    Custom(Rc<dyn Fn() -> VectorizedSpecRef>),
}

impl<T: Clone + 'static + std::fmt::Debug> std::fmt::Debug for AnimationSpec<T> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Custom(_) => formatter.write_str("AnimationSpec::Custom"),
            Self::Tween(spec) => formatter.debug_tuple("Tween").field(spec).finish(),
            Self::Spring(spec) => formatter.debug_tuple("Spring").field(spec).finish(),
            Self::Snap(spec) => formatter.debug_tuple("Snap").field(spec).finish(),
            Self::Keyframes(spec) => formatter.debug_tuple("Keyframes").field(&spec.config).finish(),
            Self::KeyframesWithSpline(spec) => {
                formatter.debug_tuple("KeyframesWithSpline").field(&spec.config).finish()
            }
            Self::Arc(spec) => formatter.debug_tuple("Arc").field(spec).finish(),
            Self::Repeatable(spec) => formatter.debug_tuple("Repeatable").field(spec).finish(),
            Self::InfiniteRepeatable(spec) => {
                formatter.debug_tuple("InfiniteRepeatable").field(spec).finish()
            }
            Self::InterruptionAware(spec) => {
                formatter.debug_tuple("InterruptionAware").field(spec).finish()
            }
            Self::Delayed(spec) => formatter.debug_tuple("Delayed").field(spec).finish(),
        }
    }
}

impl<T: Clone + 'static> PartialEq for AnimationSpec<T>
where
    T: PartialEq,
{
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Tween(a), Self::Tween(b)) => a == b,
            (Self::Spring(a), Self::Spring(b)) => a == b,
            (Self::Snap(a), Self::Snap(b)) => a == b,
            (Self::Keyframes(a), Self::Keyframes(b)) => a.config.durationMillis
                == b.config.durationMillis
                && a.config.delayMillis == b.config.delayMillis
                && a.config.resolved() == b.config.resolved(),
            (Self::KeyframesWithSpline(a), Self::KeyframesWithSpline(b)) => {
                a.periodicBias.to_bits() == b.periodicBias.to_bits()
                    && a.config.durationMillis == b.config.durationMillis
                    && a.config.delayMillis == b.config.delayMillis
                    && a.config.resolved() == b.config.resolved()
            }
            (Self::Arc(a), Self::Arc(b)) => a == b,
            (Self::Repeatable(a), Self::Repeatable(b)) => a == b,
            (Self::InfiniteRepeatable(a), Self::InfiniteRepeatable(b)) => a == b,
            (Self::InterruptionAware(a), Self::InterruptionAware(b)) => a == b,
            (Self::Delayed(a), Self::Delayed(b)) => a == b,
            (Self::Custom(a), Self::Custom(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl<T: Clone + 'static> Default for AnimationSpec<T> {
    fn default() -> Self {
        // 对齐 Kotlin 各 API 的默认规格：`tween()`。
        Self::Tween(TweenSpec::default())
    }
}

impl<T: Clone + 'static> AnimationSpec<T> {
    /// 转换为多维动画规格，对齐 `vectorize(converter)`。
    pub fn vectorize(&self, converter: &dyn TwoWayConverter<T>) -> VectorizedSpecRef {
        match self {
            Self::Custom(factory) => factory(),
            Self::Tween(spec) => Rc::new(VectorizedTweenSpec::new(
                spec.durationMillis,
                spec.delay,
                spec.easing.clone(),
            )),
            Self::Spring(spec) => Rc::new(VectorizedSpringSpec::new(
                spec.dampingRatio,
                spec.stiffness,
                spec.visibilityThreshold
                    .as_ref()
                    .map(|value| converter.convertToVector(value)),
            )),
            Self::Snap(spec) => Rc::new(VectorizedSnapSpec::new(spec.delay)),
            Self::Keyframes(spec) => {
                let resolved = spec.config.resolved();
                let (timestamps, entries) = buildKeyframeEntries(
                    &spec.config,
                    resolved,
                    converter,
                );
                Rc::new(VectorizedKeyframesSpec::new(
                    timestamps,
                    entries,
                    spec.config.durationMillis,
                    spec.config.delayMillis,
                    LINEAR_EASING,
                    ARC_LINEAR,
                ))
            }
            Self::KeyframesWithSpline(spec) => {
                let resolved = spec.config.resolved();
                let timestamps = buildTimestamps(spec.config.durationMillis, &resolved);
                let entries = timestamps
                    .iter()
                    .map(|time| {
                        resolved.iter().find(|(key, _)| key == time).map(|(_, entity)| {
                            (
                                converter.convertToVector(&entity.value),
                                entity.easing.clone(),
                            )
                        })
                    })
                    .collect();
                Rc::new(VectorizedMonoSplineKeyframesSpec::new(
                    timestamps,
                    entries,
                    spec.config.durationMillis,
                    spec.config.delayMillis,
                    spec.periodicBias,
                ))
            }
            Self::Arc(spec) => Rc::new(VectorizedKeyframesSpec::new(
                vec![0, spec.durationMillis],
                vec![None, None],
                spec.durationMillis,
                spec.delayMillis,
                spec.easing.clone(),
                spec.mode,
            )),
            Self::Repeatable(spec) => Rc::new(VectorizedRepeatableSpec::new(
                spec.iterations,
                spec.animation.vectorizeDuration(converter),
                spec.repeatMode,
                spec.initialStartOffset,
            )),
            Self::InfiniteRepeatable(spec) => Rc::new(VectorizedInfiniteRepeatableSpec::new(
                spec.animation.vectorizeDuration(converter),
                spec.repeatMode,
                spec.initialStartOffset,
            )),
            Self::InterruptionAware(spec) => spec.animationSpec.vectorize(converter),
            Self::Delayed(spec) => Rc::new(StartDelayVectorizedAnimationSpec::new(
                spec.animationSpec.vectorize(converter),
                spec.startDelayNanos,
            )),
        }
    }

    /// 与 [`vectorize`](Self::vectorize) 相同，但断言结果为 duration-based。
    ///
    /// 对齐 Kotlin 用 `DurationBasedAnimationSpec<T>` 类型参数做的编译期约束。
    pub fn vectorizeDuration(&self, converter: &dyn TwoWayConverter<T>) -> VectorizedSpecRef {
        let spec = self.vectorize(converter);
        assert!(
            spec.isDurationBased(),
            "repeatable/infiniteRepeatable requires a duration-based animation spec"
        );
        spec
    }

    /// 是否为无限动画，对齐 `isInfinite` 的规格层近似。
    pub fn isInfinite(&self) -> bool {
        match self {
            Self::InfiniteRepeatable(_) => true,
            Self::InterruptionAware(spec) => spec.animationSpec.isInfinite(),
            Self::Delayed(spec) => spec.animationSpec.isInfinite(),
            _ => false,
        }
    }

    /// 对齐 `spring()` 在 `Transition` 里被当作「打断兜底规格」的用法。
    pub fn defaultInterruptionSpec() -> AnimationSpec<T> {
        AnimationSpec::Spring(SpringSpec::default())
    }

    /// 取出打断规格；非 `InterruptionAware` 返回 `None`。
    pub fn interruptionSpec(&self) -> Option<&AnimationSpec<T>> {
        match self {
            Self::InterruptionAware(spec) => Some(&spec.interruptionSpec),
            _ => None,
        }
    }
}

impl<T: Clone + 'static> From<TweenSpec> for AnimationSpec<T> {
    fn from(spec: TweenSpec) -> Self {
        AnimationSpec::Tween(spec)
    }
}

impl<T: Clone + 'static> From<SnapSpec> for AnimationSpec<T> {
    fn from(spec: SnapSpec) -> Self {
        AnimationSpec::Snap(spec)
    }
}

impl<T: Clone + 'static> From<ArcAnimationSpec> for AnimationSpec<T> {
    fn from(spec: ArcAnimationSpec) -> Self {
        AnimationSpec::Arc(spec)
    }
}

/// 补齐 0 与 `durationMillis` 两个端点时间戳并去重排序。
///
/// Kotlin 直接 `times.sort()`，在 `durationMillis == 0` 时会留下重复的 `0`，
/// 导致后续 `binarySearch` 结果不稳定；这里去重，行为等价于「0 时长即首尾同值」。
fn buildTimestamps<T>(
    durationMillis: i32,
    resolved: &[(i32, KeyframeEntity<T>)],
) -> Vec<i32> {
    let mut timestamps: Vec<i32> = resolved.iter().map(|(time, _)| *time).collect();
    if !timestamps.contains(&0) {
        timestamps.push(0);
    }
    if !timestamps.contains(&durationMillis) {
        timestamps.push(durationMillis);
    }
    timestamps.sort_unstable();
    timestamps.dedup();
    timestamps
}

/// 生成与时间戳平行、且带向量值的条目表。
fn buildKeyframeEntries<T: Clone + 'static>(
    config: &KeyframesSpecConfig<T>,
    resolved: Vec<(i32, KeyframeEntity<T>)>,
    converter: &dyn TwoWayConverter<T>,
) -> (Vec<i32>, Vec<Option<VectorizedKeyframe>>) {
    let timestamps = buildTimestamps(config.durationMillis, &resolved);
    let entries = timestamps
        .iter()
        .map(|time| {
            resolved.iter().find(|(key, _)| key == time).map(|(_, entity)| {
                VectorizedKeyframe {
                    value: converter.convertToVector(&entity.value),
                    easing: entity.easing.clone(),
                    arcMode: entity.arcMode,
                }
            })
        })
        .collect();
    (timestamps, entries)
}

/// 对齐 `tween(durationMillis, delay, easing)`。
pub fn tween<T: Clone + 'static>(
    durationMillis: i32,
    delay: i32,
    easing: Easing,
) -> AnimationSpec<T> {
    AnimationSpec::Tween(TweenSpec {
        durationMillis,
        delay,
        easing,
    })
}

/// 对齐默认参数的 `tween()`。
pub fn tweenDefaults<T: Clone + 'static>() -> AnimationSpec<T> {
    AnimationSpec::Tween(TweenSpec::default())
}

/// 对齐 `spring(dampingRatio, stiffness, visibilityThreshold)`。
pub fn spring<T: Clone + 'static>(
    dampingRatio: f32,
    stiffness: f32,
    visibilityThreshold: Option<T>,
) -> AnimationSpec<T> {
    AnimationSpec::Spring(SpringSpec {
        dampingRatio,
        stiffness,
        visibilityThreshold,
    })
}

/// 对齐默认参数的 `spring()`。
pub fn springDefaults<T: Clone + 'static>() -> AnimationSpec<T> {
    AnimationSpec::Spring(SpringSpec::default())
}

/// 对齐 `snap(delayMillis)`。
pub fn snap<T: Clone + 'static>(delayMillis: i32) -> AnimationSpec<T> {
    AnimationSpec::Snap(SnapSpec {
        delay: delayMillis,
    })
}

/// 对齐 `arc(mode, durationMillis, delayMillis, easing)`。
pub fn arc<T: Clone + 'static>(
    mode: ArcMode,
    durationMillis: i32,
    delayMillis: i32,
    easing: Easing,
) -> AnimationSpec<T> {
    AnimationSpec::Arc(ArcAnimationSpec {
        mode,
        durationMillis,
        delayMillis,
        easing,
    })
}

/// 对齐 `ArcAbove`。
pub fn arcAbove<T: Clone + 'static>(
    durationMillis: i32,
    delayMillis: i32,
    easing: Easing,
) -> AnimationSpec<T> {
    arc(ARC_ABOVE, durationMillis, delayMillis, easing)
}

/// 对齐 `ArcLinear`。
pub fn arcLinear<T: Clone + 'static>(
    durationMillis: i32,
    delayMillis: i32,
    easing: Easing,
) -> AnimationSpec<T> {
    arc(ARC_LINEAR, durationMillis, delayMillis, easing)
}

/// 对齐 `keyframes { ... }` 的起点。
pub fn keyframes<T: Clone + 'static>() -> KeyframesSpecConfig<T> {
    KeyframesSpecConfig::new()
}

/// 对齐 `repeatable(iterations, animation, repeatMode, initialStartOffset)`。
pub fn repeatable<T: Clone + 'static>(
    iterations: i32,
    animation: AnimationSpec<T>,
    repeatMode: RepeatMode,
    initialStartOffset: StartOffset,
) -> AnimationSpec<T> {
    assert!(iterations >= 1, "Iterations count can't be less than 1");
    AnimationSpec::Repeatable(Box::new(RepeatableSpec {
        iterations,
        animation,
        repeatMode,
        initialStartOffset,
    }))
}

/// 对齐 `infiniteRepeatable(animation, repeatMode, initialStartOffset)`。
///
/// 与 Kotlin 的 `init` 块一致：内层 0 时长会造成死循环，直接拒绝。
pub fn infiniteRepeatable<T: Clone + 'static>(
    animation: AnimationSpec<T>,
    repeatMode: RepeatMode,
    initialStartOffset: StartOffset,
) -> AnimationSpec<T> {
    assert!(
        !isZeroDuration(&animation),
        "Animation to be infinitely repeated cannot have a 0-duration"
    );
    AnimationSpec::InfiniteRepeatable(Box::new(InfiniteRepeatableSpec {
        animation,
        repeatMode,
        initialStartOffset,
    }))
}

/// 对齐 `InterruptionAwareAnimationSpec(animationSpec, interruptionSpec)`。
pub fn interruptionAware<T: Clone + 'static>(
    animationSpec: AnimationSpec<T>,
    interruptionSpec: AnimationSpec<T>,
) -> AnimationSpec<T> {
    AnimationSpec::InterruptionAware(Box::new(InterruptionAwareAnimationSpec {
        animationSpec,
        interruptionSpec,
    }))
}

/// 对齐 `delayed(animationSpec, startDelayNanos)`。
pub fn delayed<T: Clone + 'static>(
    animationSpec: AnimationSpec<T>,
    startDelayNanos: i64,
) -> AnimationSpec<T> {
    AnimationSpec::Delayed(Box::new(StartDelayAnimationSpec {
        animationSpec,
        startDelayNanos,
    }))
}

/// 对齐 `InfiniteRepeatableSpec.init` 里的 0 时长检测。
fn isZeroDuration<T: Clone + 'static>(animation: &AnimationSpec<T>) -> bool {
    match animation {
        AnimationSpec::Tween(spec) => spec.durationMillis == 0 && spec.delay == 0,
        AnimationSpec::Snap(spec) => spec.delay == 0,
        AnimationSpec::Keyframes(spec) => {
            spec.config.durationMillis == 0 && spec.config.delayMillis == 0
        }
        AnimationSpec::KeyframesWithSpline(spec) => {
            spec.config.durationMillis == 0 && spec.config.delayMillis == 0
        }
        AnimationSpec::Arc(spec) => spec.durationMillis == 0 && spec.delayMillis == 0,
        _ => false,
    }
}

/// 便捷别名：把任意 `FloatAnimationSpec` 直接提升为多维规格。
pub fn vectorizedFloat(anim: crate::core::float::FloatAnimationSpecKind) -> VectorizedSpecRef {
    Rc::new(VectorizedFloatAnimationSpec::new(anim))
}
