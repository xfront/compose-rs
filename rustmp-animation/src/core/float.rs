//! 对齐 `FloatAnimationSpec.kt`：单维浮点动画规格。
//!
//! 多维动画（见 [`vectorized`](super::vectorized)）本质上是「每个维度跑一份
//! `FloatAnimationSpec`」，因此这一层是所有规格的真正计算核心。

use crate::core::easing::Easing;
use crate::core::spring::{
    estimateAnimationDurationNanos, SpringSimulation, MILLIS_TO_NANOS, SECONDS_TO_MILLIS,
    SECONDS_TO_NANOS,
};
use crate::core::vector::lerp;

/// 对齐 `Spring.DefaultDisplacementThreshold`。
pub const DEFAULT_DISPLACEMENT_THRESHOLD: f32 = 0.01;

/// 单维浮点动画规格，对齐 `public interface FloatAnimationSpec`。
pub trait FloatAnimationSpec {
    /// 对齐 `getValueFromNanos`。
    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: f32,
        targetValue: f32,
        initialVelocity: f32,
    ) -> f32;

    /// 对齐 `getVelocityFromNanos`。
    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: f32,
        targetValue: f32,
        initialVelocity: f32,
    ) -> f32;

    /// 对齐 `getDurationNanos`。
    fn getDurationNanos(
        &self,
        initialValue: f32,
        targetValue: f32,
        initialVelocity: f32,
    ) -> i64;

    /// 对齐 `getEndVelocity` 的默认实现：取时长处的速度。
    fn getEndVelocity(
        &self,
        initialValue: f32,
        targetValue: f32,
        initialVelocity: f32,
    ) -> f32 {
        let duration = self.getDurationNanos(initialValue, targetValue, initialVelocity);
        self.getVelocityFromNanos(duration, initialValue, targetValue, initialVelocity)
    }
}

/// 对齐 `FloatSpringSpec`。
#[derive(Clone, Debug, PartialEq)]
pub struct FloatSpringSpec {
    /// 阻尼比。
    pub dampingRatio: f32,
    /// 刚度。
    pub stiffness: f32,
    /// 可见性阈值（小于该位移即视为到位）。
    pub visibilityThreshold: f32,
}

impl FloatSpringSpec {
    /// 对齐默认参数：`DampingRatioNoBouncy` / `StiffnessMedium` / `DefaultDisplacementThreshold`。
    pub fn new(dampingRatio: f32, stiffness: f32, visibilityThreshold: f32) -> FloatSpringSpec {
        FloatSpringSpec {
            dampingRatio,
            stiffness,
            visibilityThreshold,
        }
    }

    /// 缺省配置。
    pub fn withDefaults() -> FloatSpringSpec {
        FloatSpringSpec {
            dampingRatio: super::spec::DAMPING_RATIO_NO_BOUNCY,
            stiffness: super::spec::STIFFNESS_MEDIUM,
            visibilityThreshold: DEFAULT_DISPLACEMENT_THRESHOLD,
        }
    }

    fn simulation(&self) -> SpringSimulation {
        let mut spring = SpringSimulation::new(1.0);
        spring.setDampingRatio(self.dampingRatio);
        spring.setStiffness(self.stiffness);
        spring
    }
}

impl FloatAnimationSpec for FloatSpringSpec {
    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: f32,
        targetValue: f32,
        initialVelocity: f32,
    ) -> f32 {
        // Kotlin 侧 `ComposeAnimationCoreFlags.isNanosecondAnimationSpecEnabled` 决定精度；
        // 本工程恒走纳秒路径。
        let spring = self.simulation();
        let delta = playTimeNanos as f64 / SECONDS_TO_NANOS;
        spring
            .updateValuesSeconds(initialValue, initialVelocity, targetValue, delta)
            .value
    }

    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: f32,
        targetValue: f32,
        initialVelocity: f32,
    ) -> f32 {
        let spring = self.simulation();
        let delta = playTimeNanos as f64 / SECONDS_TO_NANOS;
        spring
            .updateValuesSeconds(initialValue, initialVelocity, targetValue, delta)
            .velocity
    }

    fn getEndVelocity(
        &self,
        _initialValue: f32,
        _targetValue: f32,
        _initialVelocity: f32,
    ) -> f32 {
        0.0
    }

    fn getDurationNanos(
        &self,
        initialValue: f32,
        targetValue: f32,
        initialVelocity: f32,
    ) -> i64 {
        estimateAnimationDurationNanos(
            self.stiffness,
            self.dampingRatio,
            initialVelocity / self.visibilityThreshold,
            (initialValue - targetValue) / self.visibilityThreshold,
            1.0,
        )
    }
}

/// 对齐 `FloatTweenSpec`。
#[derive(Clone, Debug, PartialEq)]
pub struct FloatTweenSpec {
    /// 时长（毫秒）。
    pub duration: i32,
    /// 延迟（毫秒）。
    pub delay: i32,
    /// 缓动曲线。
    pub easing: Easing,
    durationNanos: i64,
    delayNanos: i64,
}

impl FloatTweenSpec {
    /// 构造。
    pub fn new(duration: i32, delay: i32, easing: Easing) -> FloatTweenSpec {
        FloatTweenSpec {
            duration,
            delay,
            easing,
            durationNanos: duration as i64 * MILLIS_TO_NANOS,
            delayNanos: delay as i64 * MILLIS_TO_NANOS,
        }
    }

    fn clampPlayTimeNanos(&self, playTimeNanos: i64) -> i64 {
        (playTimeNanos - self.delayNanos).clamp(0, self.durationNanos)
    }
}

impl FloatAnimationSpec for FloatTweenSpec {
    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: f32,
        targetValue: f32,
        _initialVelocity: f32,
    ) -> f32 {
        let clamped = self.clampPlayTimeNanos(playTimeNanos);
        let rawFraction = if self.duration == 0 {
            1.0
        } else {
            clamped as f32 / self.durationNanos as f32
        };
        let fraction = self.easing.transform(rawFraction);
        lerp(initialValue, targetValue, fraction)
    }

    fn getDurationNanos(
        &self,
        _initialValue: f32,
        _targetValue: f32,
        _initialVelocity: f32,
    ) -> i64 {
        self.delayNanos + self.durationNanos
    }

    // 与 Kotlin 一致：用「1ms 差分」近似缓动曲线的速度。物理类规格有精确速度。
    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: f32,
        targetValue: f32,
        initialVelocity: f32,
    ) -> f32 {
        let clamped = self.clampPlayTimeNanos(playTimeNanos);
        if clamped == 0 {
            return initialVelocity;
        }
        let startNum =
            self.getValueFromNanos(clamped - MILLIS_TO_NANOS, initialValue, targetValue, 0.0);
        let endNum = self.getValueFromNanos(clamped, initialValue, targetValue, initialVelocity);
        (endNum - startNum) * SECONDS_TO_MILLIS
    }
}

/// 每维度可以配置不同的 `FloatAnimationSpec`，对齐 Kotlin 的 `Animations` 接口。
#[derive(Clone, Debug)]
pub enum FloatAnimations {
    /// 所有维度共用同一份规格。
    Shared(FloatAnimationSpecKind),
    /// 逐维独立规格（用于按维度设置 visibilityThreshold）。
    PerDim(Vec<FloatAnimationSpecKind>),
}

/// 目前支持的两类单维规格。用枚举而非 trait object，避免装箱并保留 `PartialEq`。
#[derive(Clone, Debug, PartialEq)]
pub enum FloatAnimationSpecKind {
    Spring(FloatSpringSpec),
    Tween(FloatTweenSpec),
}

impl FloatAnimationSpecKind {
    /// 统一的取值入口。
    pub fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: f32,
        targetValue: f32,
        initialVelocity: f32,
    ) -> f32 {
        match self {
            Self::Spring(spec) => {
                spec.getValueFromNanos(playTimeNanos, initialValue, targetValue, initialVelocity)
            }
            Self::Tween(spec) => {
                spec.getValueFromNanos(playTimeNanos, initialValue, targetValue, initialVelocity)
            }
        }
    }

    /// 统一的速度入口。
    pub fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: f32,
        targetValue: f32,
        initialVelocity: f32,
    ) -> f32 {
        match self {
            Self::Spring(spec) => {
                spec.getVelocityFromNanos(playTimeNanos, initialValue, targetValue, initialVelocity)
            }
            Self::Tween(spec) => {
                spec.getVelocityFromNanos(playTimeNanos, initialValue, targetValue, initialVelocity)
            }
        }
    }

    /// 统一的时长入口。
    pub fn getDurationNanos(
        &self,
        initialValue: f32,
        targetValue: f32,
        initialVelocity: f32,
    ) -> i64 {
        match self {
            Self::Spring(spec) => spec.getDurationNanos(initialValue, targetValue, initialVelocity),
            Self::Tween(spec) => spec.getDurationNanos(initialValue, targetValue, initialVelocity),
        }
    }

    /// 统一的末速度入口。
    pub fn getEndVelocity(
        &self,
        initialValue: f32,
        targetValue: f32,
        initialVelocity: f32,
    ) -> f32 {
        match self {
            Self::Spring(spec) => spec.getEndVelocity(initialValue, targetValue, initialVelocity),
            Self::Tween(spec) => spec.getEndVelocity(initialValue, targetValue, initialVelocity),
        }
    }
}

impl FloatAnimations {
    /// 取第 `index` 维的规格，对齐 `Animations.get(index)`。
    pub fn get(&self, index: usize) -> &FloatAnimationSpecKind {
        match self {
            Self::Shared(spec) => spec,
            Self::PerDim(specs) => {
                if specs.is_empty() {
                    unreachable!("PerDim 规格至少含一维")
                }
                &specs[index.min(specs.len() - 1)]
            }
        }
    }
}
