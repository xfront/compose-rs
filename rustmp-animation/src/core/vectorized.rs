//! 对齐 `VectorizedAnimationSpec.kt`：把动画规格作用到 `AnimationVector` 的多维层。
//!
//! Kotlin 侧整套 API 带 `V : AnimationVector` 泛型参数；本工程用「维度 + 定长数组」的
//! 单一 [`AnimationVector`] 表达，因此这一层不再需要泛型，改为 `Rc<dyn Trait>` 组合。
//!
//! 与 Kotlin 的结构性差异：
//! - `VectorizedDurationBasedAnimationSpec` / `VectorizedFiniteAnimationSpec` 两个子接口
//!   合并为 [`VectorizedAnimationSpec`] 上的 `durationMillis` / `delayMillis` /
//!   `isDurationBased` 方法（非 duration-based 的实现返回 0/false）。
//! - 懒初始化的缓存字段用 `RefCell`，语义与 Kotlin 的可变字段一致。

use std::cell::RefCell;
use std::rc::Rc;

use crate::core::easing::{Easing, LINEAR_EASING};
use crate::core::float::{
    FloatAnimationSpecKind, FloatAnimations, FloatSpringSpec, FloatTweenSpec,
    DEFAULT_DISPLACEMENT_THRESHOLD,
};
use crate::core::spline::{ArcMode, ArcSpline, MonoSpline, ARC_LINEAR};
use crate::core::spec::{RepeatMode, StartOffset, DAMPING_RATIO_NO_BOUNCY, STIFFNESS_MEDIUM};
use crate::core::spring::{MILLIS_TO_NANOS, SECONDS_TO_MILLIS, SECONDS_TO_NANOS};
use crate::core::vector::{lerp, AnimationVector, MAX_VECTOR_DIMS};

/// 规格句柄，对齐 Kotlin 直接传对象的写法。
pub type VectorizedSpecRef = Rc<dyn VectorizedAnimationSpec>;

/// 多维动画规格，对齐 `VectorizedAnimationSpec<V : AnimationVector>`。
///
/// 规格本身无状态：起点/终点/初速度都在调用时传入，因此同一个规格可被多个动画复用。
pub trait VectorizedAnimationSpec {
    /// 对齐 `isInfinite`：无限动画不会自行结束。
    fn isInfinite(&self) -> bool {
        false
    }

    /// 对齐 `getValueFromNanos`。
    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector;

    /// 对齐 `getVelocityFromNanos`。
    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector;

    /// 对齐 `getDurationNanos`。
    fn getDurationNanos(
        &self,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> i64;

    /// 对齐 `getEndVelocity` 的默认实现。
    fn getEndVelocity(
        &self,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        let duration = self.getDurationNanos(initialValue, targetValue, initialVelocity);
        self.getVelocityFromNanos(duration, initialValue, targetValue, initialVelocity)
    }

    /// 对齐 `VectorizedAnimationSpec.getDurationMillis` 扩展函数。
    fn getDurationMillis(
        &self,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> i64 {
        self.getDurationNanos(initialValue, targetValue, initialVelocity) / MILLIS_TO_NANOS
    }

    /// 对齐 `VectorizedDurationBasedAnimationSpec.durationMillis`。
    fn durationMillis(&self) -> i32 {
        0
    }

    /// 对齐 `VectorizedDurationBasedAnimationSpec.delayMillis`。
    fn delayMillis(&self) -> i32 {
        0
    }

    /// 是否为固定时长规格。只有该类型为 `true` 的规格可以被 `repeatable` 包装。
    fn isDurationBased(&self) -> bool {
        false
    }
}

/// 减去延迟后把 `playTimeMillis` 夹到 `[0, durationMillis]`，对齐 `clampPlayTimeMillis`。
pub fn clampPlayTimeMillis(playTimeMillis: i64, delayMillis: i32, durationMillis: i32) -> i64 {
    (playTimeMillis - delayMillis as i64).clamp(0, durationMillis as i64)
}

/// 减去延迟后把 `playTimeNanos` 夹到 `[0, durationMillis * MillisToNanos]`。
pub fn clampPlayTimeNanos(playTimeNanos: i64, delayMillis: i32, durationMillis: i32) -> i64 {
    (playTimeNanos - delayMillis as i64 * MILLIS_TO_NANOS)
        .clamp(0, durationMillis as i64 * MILLIS_TO_NANOS)
}

/// 由单个 `FloatAnimationSpec` 派生多维规格，对齐 `VectorizedFloatAnimationSpec`。
#[derive(Clone, Debug)]
pub struct VectorizedFloatAnimationSpec {
    anims: FloatAnimations,
}

impl VectorizedFloatAnimationSpec {
    /// 所有维度共用一份规格。
    pub fn new(anim: FloatAnimationSpecKind) -> VectorizedFloatAnimationSpec {
        VectorizedFloatAnimationSpec {
            anims: FloatAnimations::Shared(anim),
        }
    }

    /// 逐维独立规格。
    pub fn withAnimations(anims: FloatAnimations) -> VectorizedFloatAnimationSpec {
        VectorizedFloatAnimationSpec { anims }
    }

    fn dims(&self, initialValue: &AnimationVector) -> usize {
        initialValue.dimens()
    }
}

impl VectorizedAnimationSpec for VectorizedFloatAnimationSpec {
    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        let dims = self.dims(initialValue);
        let mut result = initialValue.newInstance();
        for index in 0..dims {
            let value = self.anims.get(index).getValueFromNanos(
                playTimeNanos,
                initialValue.get(index),
                targetValue.get(index),
                initialVelocity.get(index),
            );
            result.set(index, value);
        }
        result
    }

    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        let dims = self.dims(initialValue);
        let mut result = initialVelocity.newInstance();
        for index in 0..dims {
            let value = self.anims.get(index).getVelocityFromNanos(
                playTimeNanos,
                initialValue.get(index),
                targetValue.get(index),
                initialVelocity.get(index),
            );
            result.set(index, value);
        }
        result
    }

    fn getEndVelocity(
        &self,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        let dims = self.dims(initialValue);
        let mut result = initialVelocity.newInstance();
        for index in 0..dims {
            let value = self.anims.get(index).getEndVelocity(
                initialValue.get(index),
                targetValue.get(index),
                initialVelocity.get(index),
            );
            result.set(index, value);
        }
        result
    }

    fn getDurationNanos(
        &self,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> i64 {
        let dims = self.dims(initialValue);
        let mut maxDuration = 0i64;
        for index in 0..dims {
            let duration = self.anims.get(index).getDurationNanos(
                initialValue.get(index),
                targetValue.get(index),
                initialVelocity.get(index),
            );
            maxDuration = maxDuration.max(duration);
        }
        maxDuration
    }
}

/// 对齐 `VectorizedSpringSpec`。
#[derive(Clone, Debug)]
pub struct VectorizedSpringSpec {
    /// 阻尼比。
    pub dampingRatio: f32,
    /// 刚度。
    pub stiffness: f32,
    inner: VectorizedFloatAnimationSpec,
}

impl VectorizedSpringSpec {
    /// 对齐 `VectorizedSpringSpec(dampingRatio, stiffness, visibilityThreshold?)`。
    pub fn new(
        dampingRatio: f32,
        stiffness: f32,
        visibilityThreshold: Option<AnimationVector>,
    ) -> VectorizedSpringSpec {
        VectorizedSpringSpec {
            dampingRatio,
            stiffness,
            inner: VectorizedFloatAnimationSpec::withAnimations(createSpringAnimations(
                visibilityThreshold,
                dampingRatio,
                stiffness,
            )),
        }
    }

    /// 缺省弹簧（`DampingRatioNoBouncy` / `StiffnessMedium`）。
    pub fn withDefaults() -> VectorizedSpringSpec {
        VectorizedSpringSpec::new(DAMPING_RATIO_NO_BOUNCY, STIFFNESS_MEDIUM, None)
    }
}

/// 对齐 `createSpringAnimations`：默认参数共用一份规格，带阈值时逐维独立。
fn createSpringAnimations(
    visibilityThreshold: Option<AnimationVector>,
    dampingRatio: f32,
    stiffness: f32,
) -> FloatAnimations {
    let isDefault = visibilityThreshold.is_none()
        && dampingRatio == DAMPING_RATIO_NO_BOUNCY
        && stiffness == STIFFNESS_MEDIUM;
    if isDefault {
        return FloatAnimations::Shared(FloatAnimationSpecKind::Spring(FloatSpringSpec::new(
            DAMPING_RATIO_NO_BOUNCY,
            STIFFNESS_MEDIUM,
            DEFAULT_DISPLACEMENT_THRESHOLD,
        )));
    }
    match visibilityThreshold {
        None => FloatAnimations::Shared(FloatAnimationSpecKind::Spring(FloatSpringSpec::new(
            dampingRatio,
            stiffness,
            DEFAULT_DISPLACEMENT_THRESHOLD,
        ))),
        Some(threshold) => FloatAnimations::PerDim(
            (0..threshold.dimens())
                .map(|index| {
                    FloatAnimationSpecKind::Spring(FloatSpringSpec::new(
                        dampingRatio,
                        stiffness,
                        threshold.get(index),
                    ))
                })
                .collect(),
        ),
    }
}

impl VectorizedAnimationSpec for VectorizedSpringSpec {
    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        self.inner
            .getValueFromNanos(playTimeNanos, initialValue, targetValue, initialVelocity)
    }

    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        self.inner
            .getVelocityFromNanos(playTimeNanos, initialValue, targetValue, initialVelocity)
    }

    fn getDurationNanos(
        &self,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> i64 {
        self.inner
            .getDurationNanos(initialValue, targetValue, initialVelocity)
    }

    fn getEndVelocity(
        &self,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        self.inner
            .getEndVelocity(initialValue, targetValue, initialVelocity)
    }
}

/// 对齐 `VectorizedTweenSpec`。
#[derive(Clone, Debug)]
pub struct VectorizedTweenSpec {
    /// 时长（毫秒）。
    pub duration: i32,
    /// 延迟（毫秒）。
    pub delay: i32,
    /// 缓动曲线。
    pub easing: Easing,
    inner: VectorizedFloatAnimationSpec,
}

impl VectorizedTweenSpec {
    /// 构造。
    pub fn new(durationMillis: i32, delayMillis: i32, easing: Easing) -> VectorizedTweenSpec {
        VectorizedTweenSpec {
            duration: durationMillis,
            delay: delayMillis,
            easing: easing.clone(),
            inner: VectorizedFloatAnimationSpec::new(FloatAnimationSpecKind::Tween(
                FloatTweenSpec::new(durationMillis, delayMillis, easing),
            )),
        }
    }
}

impl VectorizedAnimationSpec for VectorizedTweenSpec {
    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        self.inner
            .getValueFromNanos(playTimeNanos, initialValue, targetValue, initialVelocity)
    }

    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        self.inner
            .getVelocityFromNanos(playTimeNanos, initialValue, targetValue, initialVelocity)
    }

    fn getDurationNanos(
        &self,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> i64 {
        self.inner
            .getDurationNanos(initialValue, targetValue, initialVelocity)
    }

    fn durationMillis(&self) -> i32 {
        self.duration
    }

    fn delayMillis(&self) -> i32 {
        self.delay
    }

    fn isDurationBased(&self) -> bool {
        true
    }
}

/// 对齐 `VectorizedSnapSpec`。
#[derive(Clone, Copy, Debug)]
pub struct VectorizedSnapSpec {
    /// 延迟（毫秒）。
    pub delay: i32,
}

impl VectorizedSnapSpec {
    /// 构造。
    pub fn new(delayMillis: i32) -> VectorizedSnapSpec {
        VectorizedSnapSpec { delay: delayMillis }
    }
}

impl VectorizedAnimationSpec for VectorizedSnapSpec {
    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        _initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        if playTimeNanos < self.delay as i64 * MILLIS_TO_NANOS {
            *initialValue
        } else {
            *targetValue
        }
    }

    fn getVelocityFromNanos(
        &self,
        _playTimeNanos: i64,
        _initialValue: &AnimationVector,
        _targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        *initialVelocity
    }

    fn getEndVelocity(
        &self,
        _initialValue: &AnimationVector,
        _targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        *initialVelocity
    }

    fn getDurationNanos(
        &self,
        _initialValue: &AnimationVector,
        _targetValue: &AnimationVector,
        _initialVelocity: &AnimationVector,
    ) -> i64 {
        self.delay as i64 * MILLIS_TO_NANOS
    }

    fn durationMillis(&self) -> i32 {
        0
    }

    fn delayMillis(&self) -> i32 {
        self.delay
    }

    fn isDurationBased(&self) -> bool {
        true
    }
}

/// 关键帧的单帧信息，对齐 `VectorizedKeyframeSpecElementInfo`。
#[derive(Clone, Debug, PartialEq)]
pub struct VectorizedKeyframe {
    /// 该时刻的向量值。
    pub value: AnimationVector,
    /// 从该时刻起使用的缓动曲线。
    pub easing: Easing,
    /// 从该时刻起使用的弧线模式。
    pub arcMode: ArcMode,
}

/// 弧线与关键帧共用的懒初始化缓存。
struct KeyframesCache {
    /// 以秒为单位的时间点，与 `timestamps` 一一对应。
    times: Vec<f32>,
    /// 每段的弧线模式。
    modes: Vec<ArcMode>,
    /// 仅在需要弧线插值时构建。
    arcSpline: Option<ArcSpline>,
    /// `arcSpline` 的写入缓冲长度（保证为偶数）。
    pointCount: usize,
    lastInitial: Option<AnimationVector>,
    lastTarget: Option<AnimationVector>,
}

impl Default for KeyframesCache {
    fn default() -> Self {
        KeyframesCache {
            times: Vec::new(),
            modes: Vec::new(),
            arcSpline: None,
            pointCount: 0,
            lastInitial: None,
            lastTarget: None,
        }
    }
}

/// 对齐 `VectorizedKeyframesSpec`。
pub struct VectorizedKeyframesSpec {
    /// 全部时间戳（含 0 与 durationMillis），升序。
    timestamps: Vec<i32>,
    /// 与 `timestamps` 平行；`None` 表示该时刻未显式声明关键帧。
    entries: Vec<Option<VectorizedKeyframe>>,
    duration: i32,
    delay: i32,
    defaultEasing: Easing,
    initialArcMode: ArcMode,
    cache: RefCell<KeyframesCache>,
}

impl std::fmt::Debug for VectorizedKeyframesSpec {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("VectorizedKeyframesSpec")
            .field("timestamps", &self.timestamps)
            .field("durationMillis", &self.duration)
            .field("delayMillis", &self.delay)
            .finish()
    }
}

impl VectorizedKeyframesSpec {
    /// 内部构造，对齐 Kotlin 的 internal 主构造函数。
    pub fn new(
        timestamps: Vec<i32>,
        entries: Vec<Option<VectorizedKeyframe>>,
        durationMillis: i32,
        delayMillis: i32,
        defaultEasing: Easing,
        initialArcMode: ArcMode,
    ) -> VectorizedKeyframesSpec {
        VectorizedKeyframesSpec {
            timestamps,
            entries,
            duration: durationMillis,
            delay: delayMillis,
            defaultEasing,
            initialArcMode,
            cache: RefCell::new(KeyframesCache::default()),
        }
    }

    /// 便捷构造：只给「时间 → (值, 缓动)」，对齐 Kotlin 的次构造函数。
    pub fn fromKeyframes(
        keyframes: Vec<(i32, AnimationVector, Easing)>,
        durationMillis: i32,
        delayMillis: i32,
    ) -> VectorizedKeyframesSpec {
        let mut timestamps: Vec<i32> = keyframes.iter().map(|(time, _, _)| *time).collect();
        if !timestamps.contains(&0) {
            timestamps.push(0);
        }
        if !timestamps.contains(&durationMillis) {
            timestamps.push(durationMillis);
        }
        timestamps.sort_unstable();
        let entries = timestamps
            .iter()
            .map(|time| {
                keyframes
                    .iter()
                    .find(|(key, _, _)| key == time)
                    .map(|(_, value, easing)| VectorizedKeyframe {
                        value: *value,
                        easing: easing.clone(),
                        arcMode: ARC_LINEAR,
                    })
            })
            .collect();
        VectorizedKeyframesSpec::new(
            timestamps,
            entries,
            durationMillis,
            delayMillis,
            LINEAR_EASING,
            ARC_LINEAR,
        )
    }

    /// 时间戳列表。
    pub fn timestamps(&self) -> &[i32] {
        &self.timestamps
    }

    /// 查某个整毫秒时刻的显式关键帧。
    fn keyframeAt(&self, timeMillis: i32) -> Option<&VectorizedKeyframe> {
        match self.timestamps.binary_search(&timeMillis) {
            Ok(index) => self.entries[index].as_ref(),
            Err(_) => None,
        }
    }

    /// 返回满足 `timestamps[i] <= timeMillis < timestamps[i + 1]` 的 `i`。
    fn findEntryForTimeMillis(&self, timeMillis: i32) -> usize {
        match self.timestamps.binary_search(&timeMillis) {
            Ok(index) => index,
            Err(point) => point.saturating_sub(1),
        }
    }

    /// 对齐 `init`：构建时间点/模式表，必要时构建 `ArcSpline`。
    fn ensureInit(&self, initialValue: &AnimationVector, targetValue: &AnimationVector) {
        let mut cache = self.cache.borrow_mut();
        if cache.times.is_empty() {
            cache.times = self
                .timestamps
                .iter()
                .map(|millis| *millis as f32 / SECONDS_TO_MILLIS)
                .collect();
            cache.modes = self
                .timestamps
                .iter()
                .enumerate()
                .map(|(index, _)| match self.entries[index].as_ref() {
                    Some(entry) => entry.arcMode,
                    None => self.initialArcMode,
                })
                .collect();
        }

        let requiresArcSpline = cache.arcSpline.is_some()
            || cache.modes.iter().any(|mode| *mode != ARC_LINEAR);
        if !requiresArcSpline {
            return;
        }

        let stale = cache.arcSpline.is_none()
            || cache.lastInitial != Some(*initialValue)
            || cache.lastTarget != Some(*targetValue);
        if !stale {
            return;
        }

        let dims = initialValue.dimens();
        // 强制凑成偶数个分量（x/y 成对参与弧线插值）。
        let pointCount = dims % 2 + dims;
        let values: Vec<Vec<f32>> = self
            .timestamps
            .iter()
            .enumerate()
            .map(|(index, millis)| {
                let source = match self.entries[index].as_ref() {
                    Some(entry) => entry.value,
                    None if *millis == 0 => *initialValue,
                    None if *millis == self.duration => *targetValue,
                    None => {
                        // 时间戳必定来自关键帧或端点，理论上不会到这里。
                        AnimationVector::default()
                    }
                };
                (0..pointCount).map(|i| source.get(i)).collect()
            })
            .collect();

        let spline = ArcSpline::new(&cache.modes, &cache.times, &values);
        cache.pointCount = pointCount;
        cache.arcSpline = Some(spline);
        cache.lastInitial = Some(*initialValue);
        cache.lastTarget = Some(*targetValue);
    }

    /// 对齐 `getEasedTimeNanos`。
    fn getEasedTimeNanos(&self, timeNanos: i64) -> f32 {
        let index = self.findEntryForTimeMillis((timeNanos / MILLIS_TO_NANOS) as i32);
        self.getEasedTimeFromIndexNanos(index, timeNanos, false)
    }

    /// 对齐 `getEasedTimeFromIndexNanos`。
    fn getEasedTimeFromIndexNanos(
        &self,
        index: usize,
        timeNanos: i64,
        asFraction: bool,
    ) -> f32 {
        let lastIndex = self.timestamps.len().saturating_sub(1);
        if index >= lastIndex {
            // 只会发生在动画末尾，直接按秒返回。
            return (timeNanos as f64 / SECONDS_TO_NANOS) as f32;
        }
        let timeMinMillis = self.timestamps[index];
        let timeMaxMillis = self.timestamps[index + 1];
        let timeMinNanos = timeMinMillis as i64 * MILLIS_TO_NANOS;
        if timeNanos == timeMinNanos {
            return if asFraction {
                0.0
            } else {
                timeMinMillis as f32 / SECONDS_TO_MILLIS
            };
        }
        let timeRangeMillis = timeMaxMillis - timeMinMillis;
        let timeRangeNanos = timeRangeMillis as i64 * MILLIS_TO_NANOS;
        let easing = self
            .keyframeAt(timeMinMillis)
            .map(|keyframe| keyframe.easing.clone())
            .unwrap_or_else(|| self.defaultEasing.clone());
        let rawFraction = if timeRangeNanos == 0 {
            1.0
        } else {
            ((timeNanos - timeMinNanos) as f64 / timeRangeNanos as f64) as f32
        };
        let easedFraction = easing.transform(rawFraction);
        if asFraction {
            easedFraction
        } else {
            (timeRangeMillis as f32 * easedFraction + timeMinMillis as f32) / SECONDS_TO_MILLIS
        }
    }
}

impl VectorizedAnimationSpec for VectorizedKeyframesSpec {
    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        let clampedPlayTimeNanos = clampPlayTimeNanos(playTimeNanos, self.delay, self.duration);
        let clampedPlayTimeMillis = (clampedPlayTimeNanos / MILLIS_TO_NANOS) as i32;

        // 命中整毫秒的关键帧时直接返回该值。
        if clampedPlayTimeNanos == clampedPlayTimeMillis as i64 * MILLIS_TO_NANOS {
            if let Some(keyframe) = self.keyframeAt(clampedPlayTimeMillis) {
                return keyframe.value;
            }
        }

        if clampedPlayTimeNanos >= self.duration as i64 * MILLIS_TO_NANOS {
            return *targetValue;
        }
        if clampedPlayTimeNanos <= 0 {
            return *initialValue;
        }

        self.ensureInit(initialValue, targetValue);

        let index = self.findEntryForTimeMillis(clampedPlayTimeMillis);
        let cache = self.cache.borrow();

        if let Some(spline) = cache.arcSpline.as_ref() {
            let easedTime = self.getEasedTimeFromIndexNanos(index, clampedPlayTimeNanos, false);
            let count = cache.pointCount.min(MAX_VECTOR_DIMS);
            let mut buffer = [0.0f32; MAX_VECTOR_DIMS];
            spline.getPos(easedTime, &mut buffer[..count]);
            let mut result = initialValue.newInstance();
            for (index, value) in buffer[..count].iter().enumerate() {
                result.set(index, *value);
            }
            return result;
        }

        // 无弧线需求时做逐维线性插值。
        let easedTime = self.getEasedTimeFromIndexNanos(index, clampedPlayTimeNanos, true);
        let startValue = self
            .keyframeAt(self.timestamps[index])
            .map(|keyframe| keyframe.value)
            .unwrap_or(*initialValue);
        let endValue = self
            .keyframeAt(self.timestamps[index + 1])
            .map(|keyframe| keyframe.value)
            .unwrap_or(*targetValue);

        let dims = initialValue.dimens();
        let mut result = initialValue.newInstance();
        for i in 0..dims {
            result.set(i, lerp(startValue.get(i), endValue.get(i), easedTime));
        }
        let _ = initialVelocity;
        result
    }

    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        let clampedPlayTimeNanos = clampPlayTimeNanos(playTimeNanos, self.delay, self.duration);
        if clampedPlayTimeNanos < 0 {
            return *initialVelocity;
        }

        self.ensureInit(initialValue, targetValue);

        let cache = self.cache.borrow();
        if let Some(spline) = cache.arcSpline.as_ref() {
            // `getEasedTimeNanos` 只读 `timestamps`/`entries`，不会再借用 cache。
            let easedTime = self.getEasedTimeNanos(clampedPlayTimeNanos);
            let count = cache.pointCount.min(MAX_VECTOR_DIMS);
            let mut buffer = [0.0f32; MAX_VECTOR_DIMS];
            spline.getSlope(easedTime, &mut buffer[..count]);
            let mut result = initialVelocity.newInstance();
            for (index, value) in buffer[..count].iter().enumerate() {
                result.set(index, *value);
            }
            return result;
        }
        drop(cache);

        // 与 Kotlin 一致：用「1ms 差分」近似曲线速度。
        let startNum =
            self.getValueFromNanos(clampedPlayTimeNanos - MILLIS_TO_NANOS, initialValue, targetValue, initialVelocity);
        let endNum =
            self.getValueFromNanos(clampedPlayTimeNanos, initialValue, targetValue, initialVelocity);
        let dims = initialValue.dimens();
        let mut result = initialVelocity.newInstance();
        for i in 0..dims {
            // 注意：androidx 此处写作 `(startNum - endNum) * 1000f`，与 `FloatTweenSpec`
            // 的符号相反，属于上游笔误。这里统一采用数学上正确的差分方向。
            result.set(i, (endNum.get(i) - startNum.get(i)) * SECONDS_TO_MILLIS);
        }
        result
    }

    fn getDurationNanos(
        &self,
        _initialValue: &AnimationVector,
        _targetValue: &AnimationVector,
        _initialVelocity: &AnimationVector,
    ) -> i64 {
        (self.delay as i64 + self.duration as i64) * MILLIS_TO_NANOS
    }

    fn durationMillis(&self) -> i32 {
        self.duration
    }

    fn delayMillis(&self) -> i32 {
        self.delay
    }

    fn isDurationBased(&self) -> bool {
        true
    }
}

/// 对齐 `VectorizedMonoSplineKeyframesSpec`：用单调三次 Hermite 样条插值。
pub struct VectorizedMonoSplineKeyframesSpec {
    timestamps: Vec<i32>,
    entries: Vec<Option<(AnimationVector, Easing)>>,
    duration: i32,
    delay: i32,
    periodicBias: f32,
    cache: RefCell<MonoSplineCache>,
}

struct MonoSplineCache {
    times: Vec<f32>,
    values: Vec<Vec<f32>>,
    spline: Option<MonoSpline>,
    lastInitial: Option<AnimationVector>,
    lastTarget: Option<AnimationVector>,
}

impl Default for MonoSplineCache {
    fn default() -> Self {
        MonoSplineCache {
            times: Vec::new(),
            values: Vec::new(),
            spline: None,
            lastInitial: None,
            lastTarget: None,
        }
    }
}

impl std::fmt::Debug for VectorizedMonoSplineKeyframesSpec {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("VectorizedMonoSplineKeyframesSpec")
            .field("timestamps", &self.timestamps)
            .field("durationMillis", &self.duration)
            .field("delayMillis", &self.delay)
            .finish()
    }
}

impl VectorizedMonoSplineKeyframesSpec {
    /// 构造。
    pub fn new(
        timestamps: Vec<i32>,
        entries: Vec<Option<(AnimationVector, Easing)>>,
        durationMillis: i32,
        delayMillis: i32,
        periodicBias: f32,
    ) -> VectorizedMonoSplineKeyframesSpec {
        VectorizedMonoSplineKeyframesSpec {
            timestamps,
            entries,
            duration: durationMillis,
            delay: delayMillis,
            periodicBias,
            cache: RefCell::new(MonoSplineCache::default()),
        }
    }

    fn keyframeAt(&self, timeMillis: i32) -> Option<&(AnimationVector, Easing)> {
        match self.timestamps.binary_search(&timeMillis) {
            Ok(index) => self.entries[index].as_ref(),
            Err(_) => None,
        }
    }

    fn findEntryForTimeMillis(&self, timeMillis: i32) -> usize {
        match self.timestamps.binary_search(&timeMillis) {
            Ok(index) => index,
            Err(point) => point.saturating_sub(1),
        }
    }

    fn ensureInit(&self, initialValue: &AnimationVector, targetValue: &AnimationVector) {
        let mut cache = self.cache.borrow_mut();
        if cache.times.is_empty() {
            cache.times = self
                .timestamps
                .iter()
                .map(|millis| *millis as f32 / SECONDS_TO_MILLIS)
                .collect();
        }

        let stale = cache.spline.is_none()
            || cache.lastInitial != Some(*initialValue)
            || cache.lastTarget != Some(*targetValue);
        if !stale {
            return;
        }

        let dims = initialValue.dimens();
        if cache.values.is_empty() {
            cache.values = self
                .timestamps
                .iter()
                .enumerate()
                .map(|(index, millis)| match self.entries[index].as_ref() {
                    Some((value, _)) => (0..dims).map(|i| value.get(i)).collect(),
                    None if *millis == 0 => (0..dims).map(|i| initialValue.get(i)).collect(),
                    None if *millis == self.duration => (0..dims).map(|i| targetValue.get(i)).collect(),
                    None => vec![0.0f32; dims],
                })
                .collect();
        } else {
            // 复用已有的 values，只替换未由用户声明的起点/终点。
            if !self.contains(0) {
                if let Ok(index) = self.timestamps.binary_search(&0) {
                    cache.values[index] = (0..dims).map(|i| initialValue.get(i)).collect();
                }
            }
            if !self.contains(self.duration) {
                if let Ok(index) = self.timestamps.binary_search(&self.duration) {
                    cache.values[index] = (0..dims).map(|i| targetValue.get(i)).collect();
                }
            }
        }

        let spline = MonoSpline::new(&cache.times, &cache.values, self.periodicBias);
        cache.spline = Some(spline);
        cache.lastInitial = Some(*initialValue);
        cache.lastTarget = Some(*targetValue);
    }

    fn contains(&self, timeMillis: i32) -> bool {
        self.keyframeAt(timeMillis).is_some()
    }

    fn getEasing(&self, index: usize) -> Easing {
        let millis = self.timestamps[index];
        // 缺省段用线性，对齐 Kotlin。
        self.keyframeAt(millis)
            .map(|(_, easing)| easing.clone())
            .unwrap_or(LINEAR_EASING)
    }

    fn getEasedTimeFromIndexNanos(&self, index: usize, timeNanos: i64) -> f32 {
        let lastIndex = self.timestamps.len().saturating_sub(1);
        if index >= lastIndex {
            return (timeNanos as f64 / SECONDS_TO_NANOS) as f32;
        }
        let timeMinMillis = self.timestamps[index];
        let timeMaxMillis = self.timestamps[index + 1];
        let timeMinNanos = timeMinMillis as i64 * MILLIS_TO_NANOS;
        if timeNanos == timeMinNanos {
            return timeMinMillis as f32 / SECONDS_TO_MILLIS;
        }
        let timeRangeMillis = timeMaxMillis - timeMinMillis;
        let timeRangeNanos = timeRangeMillis as i64 * MILLIS_TO_NANOS;
        let easing = self.getEasing(index);
        let rawFraction = if timeRangeNanos == 0 {
            1.0
        } else {
            ((timeNanos - timeMinNanos) as f64 / timeRangeNanos as f64) as f32
        };
        let easedFraction = easing.transform(rawFraction);
        (timeRangeMillis as f32 * easedFraction + timeMinMillis as f32) / SECONDS_TO_MILLIS
    }
}

impl VectorizedAnimationSpec for VectorizedMonoSplineKeyframesSpec {
    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        let clampedPlayTimeNanos = clampPlayTimeNanos(playTimeNanos, self.delay, self.duration);
        let clampedPlayTimeMillis = (clampedPlayTimeNanos / MILLIS_TO_NANOS) as i32;

        if clampedPlayTimeNanos == clampedPlayTimeMillis as i64 * MILLIS_TO_NANOS {
            if let Some((value, _)) = self.keyframeAt(clampedPlayTimeMillis) {
                return *value;
            }
        }
        if clampedPlayTimeNanos >= self.duration as i64 * MILLIS_TO_NANOS {
            return *targetValue;
        }
        if clampedPlayTimeNanos <= 0 {
            return *initialValue;
        }

        self.ensureInit(initialValue, targetValue);
        let index = self.findEntryForTimeMillis(clampedPlayTimeMillis);
        let time = self.getEasedTimeFromIndexNanos(index, clampedPlayTimeNanos);
        let mut result = initialValue.newInstance();
        let cache = self.cache.borrow();
        if let Some(spline) = cache.spline.as_ref() {
            spline.getPosFrom(time, &mut result, index);
        }
        let _ = initialVelocity;
        result
    }

    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        let clampedPlayTimeNanos = clampPlayTimeNanos(playTimeNanos, self.delay, self.duration);
        let clampedPlayTimeMillis = (clampedPlayTimeNanos / MILLIS_TO_NANOS) as i32;

        self.ensureInit(initialValue, targetValue);
        let index = self.findEntryForTimeMillis(clampedPlayTimeMillis);
        let time = self.getEasedTimeFromIndexNanos(index, clampedPlayTimeNanos);
        let mut result = initialVelocity.newInstance();
        let cache = self.cache.borrow();
        if let Some(spline) = cache.spline.as_ref() {
            spline.getSlopeVector(time, &mut result, index);
        }
        result
    }

    fn getDurationNanos(
        &self,
        _initialValue: &AnimationVector,
        _targetValue: &AnimationVector,
        _initialVelocity: &AnimationVector,
    ) -> i64 {
        (self.delay as i64 + self.duration as i64) * MILLIS_TO_NANOS
    }

    fn durationMillis(&self) -> i32 {
        self.duration
    }

    fn delayMillis(&self) -> i32 {
        self.delay
    }

    fn isDurationBased(&self) -> bool {
        true
    }
}

/// 单次循环时长（纳秒），对齐 `(delayMillis + durationMillis) * MillisToNanos`。
fn repetitionDurationNanos(animation: &dyn VectorizedAnimationSpec) -> i64 {
    (animation.delayMillis() as i64 + animation.durationMillis() as i64) * MILLIS_TO_NANOS
}

/// 对齐 `VectorizedRepeatableSpec`。
pub struct VectorizedRepeatableSpec {
    iterations: i32,
    animation: VectorizedSpecRef,
    repeatMode: RepeatMode,
    durationNanos: i64,
    initialOffsetNanos: i64,
}

impl VectorizedRepeatableSpec {
    /// 构造；`iterations` 必须 ≥ 1。
    pub fn new(
        iterations: i32,
        animation: VectorizedSpecRef,
        repeatMode: RepeatMode,
        initialStartOffset: StartOffset,
    ) -> VectorizedRepeatableSpec {
        assert!(iterations >= 1, "Iterations count can't be less than 1");
        let durationNanos = repetitionDurationNanos(animation.as_ref());
        VectorizedRepeatableSpec {
            iterations,
            animation,
            repeatMode,
            durationNanos,
            initialOffsetNanos: initialStartOffset.value() * MILLIS_TO_NANOS,
        }
    }

    fn repetitionPlayTimeNanos(&self, playTimeNanos: i64) -> i64 {
        if playTimeNanos + self.initialOffsetNanos <= 0 {
            return 0;
        }
        let postOffset = playTimeNanos + self.initialOffsetNanos;
        let repeatsCount = (postOffset / self.durationNanos).min(self.iterations as i64 - 1);
        if self.repeatMode == RepeatMode::Restart || repeatsCount % 2 == 0 {
            postOffset - repeatsCount * self.durationNanos
        } else {
            (repeatsCount + 1) * self.durationNanos - postOffset
        }
    }

    fn repetitionStartVelocity(
        &self,
        playTimeNanos: i64,
        start: &AnimationVector,
        startVelocity: &AnimationVector,
        end: &AnimationVector,
    ) -> AnimationVector {
        if playTimeNanos + self.initialOffsetNanos > self.durationNanos {
            // 第二轮及之后的起始速度取第一轮结束时的速度。
            self.animation.getVelocityFromNanos(
                self.durationNanos - self.initialOffsetNanos,
                start,
                end,
                startVelocity,
            )
        } else {
            *startVelocity
        }
    }
}

impl VectorizedAnimationSpec for VectorizedRepeatableSpec {
    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        let repetitionVelocity =
            self.repetitionStartVelocity(playTimeNanos, initialValue, initialVelocity, targetValue);
        self.animation.getValueFromNanos(
            self.repetitionPlayTimeNanos(playTimeNanos),
            initialValue,
            targetValue,
            &repetitionVelocity,
        )
    }

    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        let repetitionVelocity =
            self.repetitionStartVelocity(playTimeNanos, initialValue, initialVelocity, targetValue);
        self.animation.getVelocityFromNanos(
            self.repetitionPlayTimeNanos(playTimeNanos),
            initialValue,
            targetValue,
            &repetitionVelocity,
        )
    }

    fn getDurationNanos(
        &self,
        _initialValue: &AnimationVector,
        _targetValue: &AnimationVector,
        _initialVelocity: &AnimationVector,
    ) -> i64 {
        self.iterations as i64 * self.durationNanos - self.initialOffsetNanos
    }
}

/// 对齐 `VectorizedInfiniteRepeatableSpec`。
pub struct VectorizedInfiniteRepeatableSpec {
    animation: VectorizedSpecRef,
    repeatMode: RepeatMode,
    durationNanos: i64,
    initialOffsetNanos: i64,
}

impl VectorizedInfiniteRepeatableSpec {
    /// 构造。
    pub fn new(
        animation: VectorizedSpecRef,
        repeatMode: RepeatMode,
        initialStartOffset: StartOffset,
    ) -> VectorizedInfiniteRepeatableSpec {
        let durationNanos = repetitionDurationNanos(animation.as_ref());
        VectorizedInfiniteRepeatableSpec {
            animation,
            repeatMode,
            durationNanos,
            initialOffsetNanos: initialStartOffset.value() * MILLIS_TO_NANOS,
        }
    }

    fn repetitionPlayTimeNanos(&self, playTimeNanos: i64) -> i64 {
        if playTimeNanos + self.initialOffsetNanos <= 0 {
            return 0;
        }
        let postOffset = playTimeNanos + self.initialOffsetNanos;
        let repeatsCount = postOffset / self.durationNanos;
        if self.repeatMode == RepeatMode::Restart || repeatsCount % 2 == 0 {
            postOffset - repeatsCount * self.durationNanos
        } else {
            (repeatsCount + 1) * self.durationNanos - postOffset
        }
    }

    fn repetitionStartVelocity(
        &self,
        playTimeNanos: i64,
        start: &AnimationVector,
        startVelocity: &AnimationVector,
        end: &AnimationVector,
    ) -> AnimationVector {
        if playTimeNanos + self.initialOffsetNanos > self.durationNanos {
            self.animation.getVelocityFromNanos(
                self.durationNanos - self.initialOffsetNanos,
                start,
                end,
                startVelocity,
            )
        } else {
            *startVelocity
        }
    }
}

impl VectorizedAnimationSpec for VectorizedInfiniteRepeatableSpec {
    fn isInfinite(&self) -> bool {
        true
    }

    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        let repetitionVelocity =
            self.repetitionStartVelocity(playTimeNanos, initialValue, initialVelocity, targetValue);
        self.animation.getValueFromNanos(
            self.repetitionPlayTimeNanos(playTimeNanos),
            initialValue,
            targetValue,
            &repetitionVelocity,
        )
    }

    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        let repetitionVelocity =
            self.repetitionStartVelocity(playTimeNanos, initialValue, initialVelocity, targetValue);
        self.animation.getVelocityFromNanos(
            self.repetitionPlayTimeNanos(playTimeNanos),
            initialValue,
            targetValue,
            &repetitionVelocity,
        )
    }

    fn getDurationNanos(
        &self,
        _initialValue: &AnimationVector,
        _targetValue: &AnimationVector,
        _initialVelocity: &AnimationVector,
    ) -> i64 {
        i64::MAX
    }
}

/// 对齐 `StartDelayVectorizedAnimationSpec`：给任意规格再套一层起始延迟。
pub struct StartDelayVectorizedAnimationSpec {
    animation: VectorizedSpecRef,
    startDelayNanos: i64,
}

impl StartDelayVectorizedAnimationSpec {
    /// 构造。
    pub fn new(
        animation: VectorizedSpecRef,
        startDelayNanos: i64,
    ) -> StartDelayVectorizedAnimationSpec {
        StartDelayVectorizedAnimationSpec {
            animation,
            startDelayNanos,
        }
    }
}

impl VectorizedAnimationSpec for StartDelayVectorizedAnimationSpec {
    fn isInfinite(&self) -> bool {
        self.animation.isInfinite()
    }

    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        if playTimeNanos < self.startDelayNanos {
            return *initialValue;
        }
        self.animation.getValueFromNanos(
            playTimeNanos - self.startDelayNanos,
            initialValue,
            targetValue,
            initialVelocity,
        )
    }

    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> AnimationVector {
        if playTimeNanos < self.startDelayNanos {
            return *initialVelocity;
        }
        self.animation.getVelocityFromNanos(
            playTimeNanos - self.startDelayNanos,
            initialValue,
            targetValue,
            initialVelocity,
        )
    }

    fn getDurationNanos(
        &self,
        initialValue: &AnimationVector,
        targetValue: &AnimationVector,
        initialVelocity: &AnimationVector,
    ) -> i64 {
        self.animation
            .getDurationNanos(initialValue, targetValue, initialVelocity)
            + self.startDelayNanos
    }
}

/// 把规格转成共享句柄，便于在 `Animatable` / `Transition` 中复用。
pub fn vectorized(spec: impl VectorizedAnimationSpec + 'static) -> VectorizedSpecRef {
    Rc::new(spec)
}
