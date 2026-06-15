//! 对齐 animation 层的 `SplineBasedDecay.kt`（`AndroidFlingSpline`）、
//! `FlingCalculator.kt` 与 `SplineBasedFloatDecayAnimationSpec.kt`。
//!
//! Kotlin 把这几个文件放在 `androidx.compose.animation`（而非 `animation.core`），
//! 本模块沿用同样的分层：core 只提供通用衰减框架，Android 手感曲线归这一层。

use crate::core::decay::{DecayAnimationSpec, FloatDecayAnimationSpec};
use crate::core::geometry::Density;

/// `Inflection`：张力线的交点横坐标。
const INFLECTION: f32 = 0.35;
/// `StartTension`。
const START_TENSION: f32 = 0.5;
/// `EndTension`。
const END_TENSION: f32 = 1.0;
/// `P1 = StartTension * Inflection`。
const P1: f32 = START_TENSION * INFLECTION;
/// `P2 = 1 - EndTension * (1 - Inflection)`。
const P2: f32 = 1.0 - END_TENSION * (1.0 - INFLECTION);
/// `NbSamples`：样条表的采样点数。
const NB_SAMPLES: usize = 100;
/// `AndroidFlingSpline.deceleration` 用到的收敛判定阈值。
const SPLINE_EPSILON: f32 = 1e-5;

/// 非 Android 平台的滚动摩擦（`platformFlingScrollFriction` 的 nonAndroid actual 值）。
///
/// Android 侧取自 `ViewConfiguration.getScrollFriction()`，其数值同样是 0.015。
pub const PLATFORM_FLING_SCROLL_FRICTION: f32 = 0.015;

/// 地球重力加速度（m/s^2）。
const GRAVITY_EARTH: f32 = 9.80665;
/// 每米对应的英寸数。
const INCHES_PER_METER: f32 = 39.37;
/// `SecondsToMillis`
const SECONDS_TO_MILLIS: i64 = 1_000;
/// `SecondsToNanos`
const SECONDS_TO_NANOS: i64 = 1_000_000_000;
/// `MillisToNanos`
const MILLIS_TO_NANOS: i64 = 1_000_000;
/// `FlingCalculator` 内部固定使用的摩擦系数。
const PHYSICAL_FRICTION: f32 = 0.84;

/// `DecelerationRate = (ln(0.78) / ln(0.9)).toFloat()`。
///
/// Kotlin 侧是个顶层 `val`；这里用函数表示，先按 Double 求值再收窄到 Float，
/// 与 `(…).toFloat()` 的写法逐位一致。
fn decelerationRate() -> f64 {
    (0.78f64.ln() / 0.9f64.ln()) as f32 as f64
}

/// `kotlin.math.sign`：0（含 -0）返回 0，其余返回 ±1。
fn sign(value: f32) -> f32 {
    if value > 0.0 {
        1.0
    } else if value < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// `AndroidFlingSpline.FlingResult`：样条上某点的距离/速度系数。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlingResult {
    /// 0~1 的线性距离系数。
    pub distanceCoefficient: f32,
    /// 单位时间内的总距离比例。
    pub velocityCoefficient: f32,
}

/// 样条表，对齐 `AndroidFlingSpline` 的 `SplinePositions` / `SplineTimes`。
struct AndroidFlingSpline {
    positions: [f32; NB_SAMPLES + 1],
    times: [f32; NB_SAMPLES + 1],
}

impl AndroidFlingSpline {
    /// 返回编译期生成的只读样条表（Kotlin 侧是 object 的 init 块）。
    fn shared() -> &'static AndroidFlingSpline {
        const TABLE: AndroidFlingSpline = AndroidFlingSpline::build();
        &TABLE
    }

    const fn build() -> Self {
        let mut spline = Self {
            positions: [0.0; NB_SAMPLES + 1],
            times: [0.0; NB_SAMPLES + 1],
        };
        Self::computeSplineInfo(&mut spline.positions, &mut spline.times, NB_SAMPLES);
        spline
    }

    const fn computeSplineInfo(splinePositions: &mut [f32], splineTimes: &mut [f32], nbSamples: usize) {
        // 注意：androidx 把 `xMin` / `yMin` 声明在采样循环之外且循环内不重置，
        // 于是后一次采样会继承前一次二分留下的下界。这里保持同样的写法，
        // 以确保与 Android 的查表结果逐位一致。
        let mut xMin = 0.0f32;
        let mut yMin = 0.0f32;
        let mut i = 0;
        while i < nbSamples {
            let alpha = i as f32 / nbSamples as f32;
            let mut xMax = 1.0f32;
            let mut x: f32;
            let mut coef: f32;
            let mut tx: f32;
            loop {
                x = xMin + (xMax - xMin) / 2.0;
                coef = 3.0 * x * (1.0 - x);
                tx = coef * ((1.0 - x) * P1 + x * P2) + x * x * x;
                if (if tx > alpha { tx - alpha } else { alpha - tx }) < SPLINE_EPSILON {
                    break;
                }
                if tx > alpha {
                    xMax = x;
                } else {
                    xMin = x;
                }
            }
            splinePositions[i] = coef * ((1.0 - x) * START_TENSION + x) + x * x * x;

            let mut yMax = 1.0f32;
            let mut y: f32;
            let mut dy: f32;
            loop {
                y = yMin + (yMax - yMin) / 2.0;
                coef = 3.0 * y * (1.0 - y);
                dy = coef * ((1.0 - y) * START_TENSION + y) + y * y * y;
                if (if dy > alpha { dy - alpha } else { alpha - dy }) < SPLINE_EPSILON {
                    break;
                }
                if dy > alpha {
                    yMax = y;
                } else {
                    yMin = y;
                }
            }
            splineTimes[i] = coef * ((1.0 - y) * P1 + y * P2) + y * y * y;
            i += 1;
        }
        splineTimes[nbSamples] = 1.0;
        splinePositions[nbSamples] = splineTimes[nbSamples];
    }

    /// 对齐 `AndroidFlingSpline.flingPosition(time)`。
    fn flingPosition(time: f32) -> FlingResult {
        let table = Self::shared();
        // 夹紧时间，避免时钟给出负播放时间导致越界：b/313685022。
        let clampedTime = time.clamp(0.0, 1.0);
        let index = (NB_SAMPLES as f32 * clampedTime) as usize;
        let mut distanceCoefficient = 1.0f32;
        let mut velocityCoefficient = 0.0f32;
        if index < NB_SAMPLES {
            let tInf = index as f32 / NB_SAMPLES as f32;
            let tSup = (index + 1) as f32 / NB_SAMPLES as f32;
            let dInf = table.positions[index];
            let dSup = table.positions[index + 1];
            velocityCoefficient = (dSup - dInf) / (tSup - tInf);
            distanceCoefficient = dInf + (clampedTime - tInf) * velocityCoefficient;
        }
        FlingResult {
            distanceCoefficient,
            velocityCoefficient,
        }
    }

    /// 对齐 `AndroidFlingSpline.deceleration(velocity, friction)`。
    fn deceleration(velocity: f32, friction: f32) -> f64 {
        ((INFLECTION * velocity.abs()) as f64 / friction as f64).ln()
    }
}

/// 一次 fling 的完整信息，对齐 `FlingCalculator.FlingInfo`。
///
/// `initialVelocity` 的单位决定 [`Self::distance`] 的单位，`duration` 恒为纳秒。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlingInfo {
    /// 初始速度。
    pub initialVelocity: f32,
    /// 总滑行距离。
    pub distance: f32,
    /// 总时长（纳秒）。
    pub duration: i64,
}

impl FlingInfo {
    /// 毫秒时间对应的位移。
    pub fn position(&self, timeMillis: i64) -> f32 {
        self.positionAt(timeMillis, self.duration / MILLIS_TO_NANOS)
    }

    /// 毫秒时间对应的速度（单位/秒）。
    pub fn velocity(&self, timeMillis: i64) -> f32 {
        self.velocityAt(timeMillis, self.duration / MILLIS_TO_NANOS, SECONDS_TO_MILLIS)
    }

    /// 纳秒时间对应的位移。
    pub fn positionFromNanos(&self, timeNanos: i64) -> f32 {
        self.positionAt(timeNanos, self.duration)
    }

    /// 纳秒时间对应的速度（单位/秒）。
    pub fn velocityFromNanos(&self, timeNanos: i64) -> f32 {
        self.velocityAt(timeNanos, self.duration, SECONDS_TO_NANOS)
    }

    fn positionAt(&self, time: i64, duration: i64) -> f32 {
        let splinePos = if duration > 0 {
            (time as f64 / duration as f64) as f32
        } else {
            1.0
        };
        self.distance
            * sign(self.initialVelocity)
            * AndroidFlingSpline::flingPosition(splinePos).distanceCoefficient
    }

    fn velocityAt(&self, time: i64, duration: i64, secondsMultiplier: i64) -> f32 {
        let splinePos = if duration > 0 {
            (time as f64 / duration as f64) as f32
        } else {
            1.0
        };
        AndroidFlingSpline::flingPosition(splinePos).velocityCoefficient
            * sign(self.initialVelocity)
            * self.distance
            / duration as f32
            * secondsMultiplier as f32
    }
}

/// Android 手感的 fling 配置，对齐 `FlingCalculator`。
#[derive(Clone, Copy, Debug)]
pub struct FlingCalculator {
    friction: f32,
    pub density: Density,
    /// 按密度换算到物理量纲后的摩擦系数。
    magicPhysicalCoefficient: f32,
}

impl FlingCalculator {
    /// 对齐 `FlingCalculator(friction, density)`。
    pub fn new(friction: f32, density: Density) -> Self {
        Self {
            friction,
            magicPhysicalCoefficient: computeDeceleration(PHYSICAL_FRICTION, density.density),
            density,
        }
    }

    /// 默认平台滚动摩擦下的计算器。
    pub fn withDensity(density: Density) -> Self {
        Self::new(PLATFORM_FLING_SCROLL_FRICTION, density)
    }

    fn getSplineDeceleration(&self, velocity: f32) -> f64 {
        AndroidFlingSpline::deceleration(velocity, self.friction * self.magicPhysicalCoefficient)
    }

    /// fling 时长（毫秒）。
    pub fn flingDuration(&self, velocity: f32) -> i64 {
        self.flingDurationNanos(velocity) / MILLIS_TO_NANOS
    }

    /// fling 时长（纳秒）。
    pub fn flingDurationNanos(&self, velocity: f32) -> i64 {
        let l = self.getSplineDeceleration(velocity);
        let decelMinusOne = decelerationRate() - 1.0;
        (SECONDS_TO_NANOS as f64 * (l / decelMinusOne).exp()) as i64
    }

    /// fling 总距离，单位与 `velocity` 一致（每秒单位数）。
    pub fn flingDistance(&self, velocity: f32) -> f32 {
        let l = self.getSplineDeceleration(velocity);
        let decelMinusOne = decelerationRate() - 1.0;
        (self.friction as f64 * self.magicPhysicalCoefficient as f64
            * (decelerationRate() / decelMinusOne * l).exp()) as f32
    }

    /// 一次性算出 fling 的全部关键量，对齐 `flingInfo(velocity)`。
    pub fn flingInfo(&self, velocity: f32) -> FlingInfo {
        let l = self.getSplineDeceleration(velocity);
        let decelMinusOne = decelerationRate() - 1.0;
        FlingInfo {
            initialVelocity: velocity,
            distance: (self.friction as f64 * self.magicPhysicalCoefficient as f64
                * (decelerationRate() / decelMinusOne * l).exp())
                as f32,
            duration: (SECONDS_TO_NANOS as f64 * (l / decelMinusOne).exp()) as i64,
        }
    }
}

/// `computeDeceleration(friction, density)`：按像素密度与物理重力算减速度。
fn computeDeceleration(friction: f32, density: f32) -> f32 {
    GRAVITY_EARTH * INCHES_PER_METER * density * 160.0 * friction
}

/// 原生 Android fling 曲线，对齐 `SplineBasedFloatDecayAnimationSpec`。
#[derive(Clone, Copy, Debug)]
pub struct SplineBasedFloatDecayAnimationSpec {
    flingCalculator: FlingCalculator,
}

impl SplineBasedFloatDecayAnimationSpec {
    /// 对齐 `SplineBasedFloatDecayAnimationSpec(density)`。
    pub fn new(density: Density) -> Self {
        Self {
            flingCalculator: FlingCalculator::new(PLATFORM_FLING_SCROLL_FRICTION, density),
        }
    }

    /// 以自定义摩擦构造（Android 侧可用 `ViewConfiguration.getScrollFriction()` 覆盖默认值）。
    pub fn withFriction(friction: f32, density: Density) -> Self {
        Self {
            flingCalculator: FlingCalculator::new(friction, density),
        }
    }

    fn flingDistance(&self, startVelocity: f32) -> f32 {
        self.flingCalculator.flingDistance(startVelocity) * sign(startVelocity)
    }
}

impl FloatDecayAnimationSpec for SplineBasedFloatDecayAnimationSpec {
    fn absVelocityThreshold(&self) -> f32 {
        0.0
    }

    fn getValueFromNanos(
        &self,
        playTimeNanos: i64,
        initialValue: f32,
        initialVelocity: f32,
    ) -> f32 {
        let flingInfo = self.flingCalculator.flingInfo(initialVelocity);
        initialValue + flingInfo.positionFromNanos(playTimeNanos)
    }

    fn getDurationNanos(&self, _initialValue: f32, initialVelocity: f32) -> i64 {
        self.flingCalculator.flingDurationNanos(initialVelocity)
    }

    fn getVelocityFromNanos(
        &self,
        playTimeNanos: i64,
        _initialValue: f32,
        initialVelocity: f32,
    ) -> f32 {
        let flingInfo = self.flingCalculator.flingInfo(initialVelocity);
        flingInfo.velocityFromNanos(playTimeNanos)
    }

    fn getTargetValue(&self, initialValue: f32, initialVelocity: f32) -> f32 {
        initialValue + self.flingDistance(initialVelocity)
    }
}

/// 对齐 `splineBasedDecay<T>(density)`。
pub fn splineBasedDecay<T: Clone + 'static>(density: Density) -> DecayAnimationSpec<T> {
    DecayAnimationSpec::fromFloat(std::rc::Rc::new(SplineBasedFloatDecayAnimationSpec::new(
        density,
    )))
}
