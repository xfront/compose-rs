//! 对齐 `MonoSpline.kt` 与 `ArcSpline.kt`。
//!
//! 两者都是 keyframes 动画的底层插值器：`MonoSpline` 做单调三次 Hermite 样条，
//! `ArcSpline` 把相邻点用四分之一椭圆（或直线）缝合，避免普通样条的过冲。

use std::cell::Cell;
use std::cmp::Ordering;
use std::f64::consts::PI;

use crate::core::vector::AnimationVector;

/// 对齐 `MonoSplineIsExtrapolate`：超出时间范围时按端点斜率外推。
const MONO_SPLINE_IS_EXTRAPOLATE: bool = true;

/// 对齐 `LutSize`。
const LUT_SIZE: usize = 101;

/// 对齐 `Epsilon`：弧段退化为直线的判定阈值。
const ARC_EPSILON: f32 = 0.001;

/// 对齐 `HalfPi`。
const HALF_PI: f32 = (PI * 0.5) as f32;

/// 对齐 `OurPercentCache` 的长度。Kotlin 侧复用全局缓存，这里改为构造期局部变量。
const OUR_PERCENT_SIZE: usize = 91;

/// 单调三次 Hermite 样条，对齐 `internal class MonoSpline`。
///
/// `time` 长度为 `n`，`y` 长度为 `n`，每个元素是该时刻各维度的取值。
pub struct MonoSpline {
    timePoints: Vec<f32>,
    values: Vec<Vec<f32>>,
    tangents: Vec<Vec<f32>>,
}

impl MonoSpline {
    /// 对齐 `MonoSpline(time, y, periodicBias)` 构造。`periodicBias` 为 NaN 表示非周期。
    pub fn new(time: &[f32], y: &[Vec<f32>], periodicBias: f32) -> MonoSpline {
        let n = time.len();
        let dim = y.first().map(|row| row.len()).unwrap_or(0);
        if n < 2 || dim == 0 {
            return MonoSpline {
                timePoints: time.to_vec(),
                values: y.to_vec(),
                tangents: vec![vec![0.0f32; dim]; n],
            };
        }
        let mut slope = vec![vec![0.0f32; dim]; n - 1];
        let mut tangent = vec![vec![0.0f32; dim]; n];

        for j in 0..dim {
            for i in 0..n - 1 {
                let dt = time[i + 1] - time[i];
                slope[i][j] = (y[i + 1][j] - y[i][j]) / dt;
                if i == 0 {
                    tangent[i][j] = slope[i][j];
                } else {
                    tangent[i][j] = (slope[i - 1][j] + slope[i][j]) * 0.5;
                }
            }
            tangent[n - 1][j] = slope[n - 2][j];
        }

        if !periodicBias.is_nan() {
            for j in 0..dim {
                // bias 为 0 时取最后一段斜率，为 1 时取第一段斜率。
                let adjustedSlope =
                    slope[n - 2][j] * (1.0 - periodicBias) + slope[0][j] * periodicBias;
                slope[0][j] = adjustedSlope;
                slope[n - 2][j] = adjustedSlope;
                tangent[n - 1][j] = adjustedSlope;
                tangent[0][j] = adjustedSlope;
            }
        }

        // 单调性修正：斜率为 0 处切线归零；(a, b) 超出半径 9 时按比例收缩。
        for i in 0..n - 1 {
            for j in 0..dim {
                if slope[i][j] == 0.0 {
                    tangent[i][j] = 0.0;
                    tangent[i + 1][j] = 0.0;
                } else {
                    let a = tangent[i][j] / slope[i][j];
                    let b = tangent[i + 1][j] / slope[i][j];
                    let h = a.hypot(b);
                    if h > 9.0 {
                        let t = 3.0 / h;
                        tangent[i][j] = t * a * slope[i][j];
                        tangent[i + 1][j] = t * b * slope[i][j];
                    }
                }
            }
        }

        MonoSpline {
            timePoints: time.to_vec(),
            values: y.to_vec(),
            tangents: tangent,
        }
    }

    /// 节点数量。
    pub fn pointCount(&self) -> usize {
        self.timePoints.len()
    }

    /// 维度数量。
    pub fn dimensions(&self) -> usize {
        self.values.first().map(|row| row.len()).unwrap_or(0)
    }

    /// 第 `j` 维在 `t` 处的取值，对齐 `getPos(t, j)`。
    pub fn getPosDim(&self, t: f32, j: usize) -> f32 {
        let n = self.timePoints.len();
        if n == 0 {
            return 0.0;
        }
        if t <= self.timePoints[0] {
            return self.extrapolatedPos(0, t, j);
        }
        if t >= self.timePoints[n - 1] {
            return self.extrapolatedPos(n - 1, t, j);
        }
        for i in 0..n - 1 {
            if t == self.timePoints[i] {
                return self.values[i][j];
            }
            if t < self.timePoints[i + 1] {
                let h = self.timePoints[i + 1] - self.timePoints[i];
                let x = (t - self.timePoints[i]) / h;
                return hermiteInterpolate(
                    h,
                    x,
                    self.values[i][j],
                    self.values[i + 1][j],
                    self.tangents[i][j],
                    self.tangents[i + 1][j],
                );
            }
        }
        0.0
    }

    /// 把 `time` 处各维取值写入 `v`，对齐 `getPos(time, v)`。
    pub fn getPos(&self, time: f32, v: &mut AnimationVector) {
        self.getPosFrom(time, v, 0);
    }

    /// 带起始下标的版本，对齐 `getPos(time, v, index)`。
    pub fn getPosFrom(&self, time: f32, v: &mut AnimationVector, index: usize) {
        let n = self.timePoints.len();
        if n == 0 {
            return;
        }
        let dim = self.dimensions();
        if time <= self.timePoints[0] {
            self.writePos(0, time, v, dim);
            return;
        }
        if time >= self.timePoints[n - 1] {
            self.writePos(n - 1, time, v, dim);
            return;
        }
        for i in index..n - 1 {
            if time == self.timePoints[i] {
                for j in 0..dim {
                    v.set(j, self.values[i][j]);
                }
                return;
            }
            if time < self.timePoints[i + 1] {
                let h = self.timePoints[i + 1] - self.timePoints[i];
                let x = (time - self.timePoints[i]) / h;
                for j in 0..dim {
                    v.set(
                        j,
                        hermiteInterpolate(
                            h,
                            x,
                            self.values[i][j],
                            self.values[i + 1][j],
                            self.tangents[i][j],
                            self.tangents[i + 1][j],
                        ),
                    );
                }
                return;
            }
        }
    }

    /// 在 `time` 处填充各维斜率，对齐 `getSlope(time, v: FloatArray)`。
    pub fn getSlopeSlice(&self, time: f32, v: &mut [f32]) {
        let dim = self.dimensions();
        let n = self.timePoints.len();
        if n < 2 || v.len() < dim {
            return;
        }
        let t = time.clamp(self.timePoints[0], self.timePoints[n - 1]);
        for i in 0..n - 1 {
            if t <= self.timePoints[i + 1] {
                let h = self.timePoints[i + 1] - self.timePoints[i];
                let x = (t - self.timePoints[i]) / h;
                for j in 0..dim {
                    v[j] = hermiteDifferential(
                        h,
                        x,
                        self.values[i][j],
                        self.values[i + 1][j],
                        self.tangents[i][j],
                        self.tangents[i + 1][j],
                    ) / h;
                }
                break;
            }
        }
    }

    /// 在 `time` 处把各维斜率写入向量，对齐 `getSlope(time, v: AnimationVector, index)`。
    ///
    /// 与 Kotlin 一致：落在端点之外时直接取端点切线，不做外推。
    pub fn getSlopeVector(&self, time: f32, v: &mut AnimationVector, index: usize) {
        let n = self.timePoints.len();
        if n == 0 {
            return;
        }
        let dim = self.dimensions();
        if time <= self.timePoints[0] || time >= self.timePoints[n - 1] {
            let tangentIndex = if time <= self.timePoints[0] { 0 } else { n - 1 };
            for j in 0..dim {
                v.set(j, self.tangents[tangentIndex][j]);
            }
            return;
        }
        for i in index..n - 1 {
            if time <= self.timePoints[i + 1] {
                let h = self.timePoints[i + 1] - self.timePoints[i];
                let x = (time - self.timePoints[i]) / h;
                for j in 0..dim {
                    v.set(
                        j,
                        hermiteDifferential(
                            h,
                            x,
                            self.values[i][j],
                            self.values[i + 1][j],
                            self.tangents[i][j],
                            self.tangents[i + 1][j],
                        ) / h,
                    );
                }
                break;
            }
        }
    }

    /// 端点处按外推（或钳制）写值。
    fn writePos(&self, index: usize, time: f32, v: &mut AnimationVector, dim: usize) {
        if MONO_SPLINE_IS_EXTRAPOLATE {
            for j in 0..dim {
                let slope = self.getSlopeDim(self.timePoints[index], j);
                v.set(j, self.values[index][j] + (time - self.timePoints[index]) * slope);
            }
            return;
        }
        for j in 0..dim {
            v.set(j, self.values[index][j]);
        }
    }

    fn extrapolatedPos(&self, index: usize, time: f32, j: usize) -> f32 {
        if MONO_SPLINE_IS_EXTRAPOLATE {
            return self.values[index][j]
                + (time - self.timePoints[index]) * self.getSlopeDim(self.timePoints[index], j);
        }
        self.values[index][j]
    }

    /// 第 `j` 维在 `time` 处的斜率，对齐私有 `getSlope(time, j)`。
    fn getSlopeDim(&self, time: f32, j: usize) -> f32 {
        let n = self.timePoints.len();
        if n < 2 {
            return 0.0;
        }
        let t = time.clamp(self.timePoints[0], self.timePoints[n - 1]);
        for i in 0..n - 1 {
            if t <= self.timePoints[i + 1] {
                let h = self.timePoints[i + 1] - self.timePoints[i];
                let x = (t - self.timePoints[i]) / h;
                return hermiteDifferential(
                    h,
                    x,
                    self.values[i][j],
                    self.values[i + 1][j],
                    self.tangents[i][j],
                    self.tangents[i + 1][j],
                ) / h;
            }
        }
        0.0
    }
}

/// 三次 Hermite 插值，对齐 `hermiteInterpolate`。
pub fn hermiteInterpolate(h: f32, x: f32, y1: f32, y2: f32, t1: f32, t2: f32) -> f32 {
    let x2 = x * x;
    let x3 = x2 * x;
    h * t1 * (x - 2.0 * x2 + x3) + h * t2 * (x3 - x2) + y1 - (3.0 * x2 - 2.0 * x3) * (y1 - y2)
}

/// 三次 Hermite 斜率，对齐 `hermiteDifferential`。
pub fn hermiteDifferential(h: f32, x: f32, y1: f32, y2: f32, t1: f32, t2: f32) -> f32 {
    let x2 = x * x;
    h * (t1 - 2.0 * x * (2.0 * t1 + t2) + 3.0 * (t1 + t2) * x2) - 6.0 * (x - x2) * (y1 - y2)
}

/// 弧段模式，对齐 `ArcSplineArcStartLinear` 等常量。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArcMode {
    /// `ArcSplineArcStartLinear`。
    StartLinear,
    /// `ArcSplineArcStartVertical`。
    StartVertical,
    /// `ArcSplineArcStartHorizontal`。
    StartHorizontal,
    /// `ArcSplineArcStartFlip`：与上一段的起始方向相反。
    StartFlip,
    /// `ArcSplineArcBelow`。
    ArcBelow,
    /// `ArcSplineArcAbove`。
    ArcAbove,
}

/// Kotlin 侧 `ArcMode` 只对外暴露三个值，这里保持同名别名。
/// 对齐 `ArcMode.ArcLinear`。
pub const ARC_LINEAR: ArcMode = ArcMode::StartLinear;
/// 对齐 `ArcMode.ArcBelow`。
pub const ARC_BELOW: ArcMode = ArcMode::ArcBelow;
/// 对齐 `ArcMode.ArcAbove`。
pub const ARC_ABOVE: ArcMode = ArcMode::ArcAbove;

impl ArcMode {
    /// 对齐 Kotlin `internal val value: Int`（`ArcSplineArc*` 常量）。
    pub fn value(&self) -> i32 {
        match self {
            ArcMode::StartLinear => 0,
            ArcMode::StartVertical => 1,
            ArcMode::StartHorizontal => 2,
            ArcMode::StartFlip => 3,
            ArcMode::ArcBelow => 4,
            ArcMode::ArcAbove => 5,
        }
    }

    /// 反向映射；未知值退化为 `StartLinear`，对齐 Kotlin 的 `when` 默认分支。
    pub fn fromValue(value: i32) -> ArcMode {
        match value {
            1 => ArcMode::StartVertical,
            2 => ArcMode::StartHorizontal,
            3 => ArcMode::StartFlip,
            4 => ArcMode::ArcBelow,
            5 => ArcMode::ArcAbove,
            _ => ArcMode::StartLinear,
        }
    }
}

/// 内部模式，对齐 Kotlin 私有常量。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InnerMode {
    StartVertical,
    StartHorizontal,
    StartLinear,
    DownArc,
    UpArc,
}

/// 单条四分之一椭圆（或直线）弧段。
struct Arc {
    time1: f32,
    time2: f32,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    vertical: f32,
    oneOverDeltaTime: f32,
    arcVelocity: f32,
    isLinear: bool,
    ellipseA: f32,
    ellipseB: f32,
    /// 非直线时为椭圆中心；直线时复用为缓存的斜率分量。
    ellipseCenterX: f32,
    ellipseCenterY: f32,
    lut: Vec<f32>,
    tmpSinAngle: Cell<f32>,
    tmpCosAngle: Cell<f32>,
}

impl Arc {
    fn new(mode: InnerMode, time1: f32, time2: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> Arc {
        let dx = x2 - x1;
        let dy = y2 - y1;
        let isVertical = match mode {
            InnerMode::StartVertical => true,
            InnerMode::UpArc => dy < 0.0,
            InnerMode::DownArc => dy > 0.0,
            _ => false,
        };
        let vertical = if isVertical { -1.0 } else { 1.0 };
        let oneOverDeltaTime = 1.0 / (time2 - time1);

        let mut arc = Arc {
            time1,
            time2,
            x1,
            y1,
            x2,
            y2,
            vertical,
            oneOverDeltaTime,
            arcVelocity: 0.0,
            isLinear: false,
            ellipseA: f32::NAN,
            ellipseB: f32::NAN,
            ellipseCenterX: 0.0,
            ellipseCenterY: 0.0,
            lut: vec![0.0f32; LUT_SIZE],
            tmpSinAngle: Cell::new(0.0),
            tmpCosAngle: Cell::new(0.0),
        };

        let mut isLinear = mode == InnerMode::StartLinear;
        if isLinear || dx.abs() < ARC_EPSILON || dy.abs() < ARC_EPSILON {
            isLinear = true;
            let arcDistance = dy.hypot(dx);
            arc.arcVelocity = arcDistance * oneOverDeltaTime;
            // 复用「椭圆中心」字段缓存直线斜率。
            arc.ellipseCenterX = dx * oneOverDeltaTime;
            arc.ellipseCenterY = dy * oneOverDeltaTime;
            arc.ellipseA = f32::NAN;
            arc.ellipseB = f32::NAN;
        } else {
            arc.ellipseA = dx * vertical;
            arc.ellipseB = dy * -vertical;
            arc.ellipseCenterX = if isVertical { x2 } else { x1 };
            arc.ellipseCenterY = if isVertical { y1 } else { y2 };
            let arcDistance = arc.buildTable();
            arc.arcVelocity = arcDistance * oneOverDeltaTime;
        }
        arc.isLinear = isLinear;
        arc
    }

    fn linearDX(&self) -> f32 {
        self.ellipseCenterX
    }

    fn linearDY(&self) -> f32 {
        self.ellipseCenterY
    }

    fn setPoint(&self, time: f32) {
        let angle = self.calcAngle(time);
        self.tmpSinAngle.set(angle.sin());
        self.tmpCosAngle.set(angle.cos());
    }

    fn calcAngle(&self, time: f32) -> f32 {
        let percent = if self.vertical == -1.0 {
            (self.time2 - time) * self.oneOverDeltaTime
        } else {
            (time - self.time1) * self.oneOverDeltaTime
        };
        HALF_PI * self.lookup(percent)
    }

    fn calcX(&self) -> f32 {
        self.ellipseCenterX + self.ellipseA * self.tmpSinAngle.get()
    }

    fn calcY(&self) -> f32 {
        self.ellipseCenterY + self.ellipseB * self.tmpCosAngle.get()
    }

    fn calcDX(&self) -> f32 {
        let vx = self.ellipseA * self.tmpCosAngle.get();
        let vy = -self.ellipseB * self.tmpSinAngle.get();
        let norm = self.arcVelocity / vx.hypot(vy);
        vx * self.vertical * norm
    }

    fn calcDY(&self) -> f32 {
        let vx = self.ellipseA * self.tmpCosAngle.get();
        let vy = -self.ellipseB * self.tmpSinAngle.get();
        let norm = self.arcVelocity / vx.hypot(vy);
        vy * self.vertical * norm
    }

    fn getLinearX(&self, time: f32) -> f32 {
        let t = (time - self.time1) * self.oneOverDeltaTime;
        self.x1 + t * (self.x2 - self.x1)
    }

    fn getLinearY(&self, time: f32) -> f32 {
        let t = (time - self.time1) * self.oneOverDeltaTime;
        self.y1 + t * (self.y2 - self.y1)
    }

    fn lookup(&self, v: f32) -> f32 {
        if v <= 0.0 {
            return 0.0;
        }
        if v >= 1.0 {
            return 1.0;
        }
        let pos = v * (LUT_SIZE - 1) as f32;
        let iv = pos as usize;
        let off = pos - iv as f32;
        self.lut[iv] + off * (self.lut[iv + 1] - self.lut[iv])
    }

    /// 建立「弧长百分比 → 角度百分比」查找表，返回总弧长。
    fn buildTable(&mut self) -> f32 {
        let a = self.x2 - self.x1;
        let b = self.y1 - self.y2;
        let mut lx = 0.0f32;
        let mut ly = b;
        let mut dist = 0.0f32;

        let mut ourPercent = vec![0.0f32; OUR_PERCENT_SIZE];
        let lastIndex = OUR_PERCENT_SIZE - 1;
        let lastIndexFloat = lastIndex as f32;

        for i in 1..=lastIndex {
            let angle = ((90.0 * i as f64) / lastIndex as f64).to_radians() as f32;
            let s = angle.sin();
            let c = angle.cos();
            let px = a * s;
            let py = b * c;
            dist += (px - lx).hypot(py - ly);
            ourPercent[i] = dist;
            lx = px;
            ly = py;
        }

        if dist == 0.0 {
            return 0.0;
        }
        for i in 1..=lastIndex {
            ourPercent[i] /= dist;
        }

        let lutLastIndex = (LUT_SIZE - 1) as f32;
        let mut lut = vec![0.0f32; LUT_SIZE];
        for i in 0..LUT_SIZE {
            let pos = (i as f32) / lutLastIndex;
            match binarySearch(&ourPercent, pos) {
                Ok(index) => lut[i] = (index as f32) / lastIndexFloat,
                Err(0) => lut[i] = 0.0,
                Err(insertionPoint) => {
                    let p2 = insertionPoint.min(lastIndex);
                    let p1 = p2 - 1;
                    let denominator = ourPercent[p2] - ourPercent[p1];
                    let ratio = if denominator == 0.0 {
                        0.0
                    } else {
                        (pos - ourPercent[p1]) / denominator
                    };
                    lut[i] = (p1 as f32 + ratio) / lastIndexFloat;
                }
            }
        }
        self.lut = lut;
        dist
    }
}

/// 四分之一椭圆/直线缝合的样条，对齐 `internal class ArcSpline`。
///
/// `y` 的每个元素长度必须是偶数（成对的 x/y），因此维度数是 `y[i].len() / 2`。
pub struct ArcSpline {
    arcs: Vec<Vec<Arc>>,
}

impl ArcSpline {
    /// 对齐 `ArcSpline(arcModes, timePoints, y)` 构造。
    pub fn new(arcModes: &[ArcMode], timePoints: &[f32], y: &[Vec<f32>]) -> ArcSpline {
        let mut last = InnerMode::StartVertical;
        let mut arcs = Vec::with_capacity(timePoints.len().saturating_sub(1));

        for i in 0..timePoints.len().saturating_sub(1) {
            let mode = match arcModes.get(i).copied().unwrap_or(ArcMode::StartLinear) {
                ArcMode::StartVertical => {
                    last = InnerMode::StartVertical;
                    last
                }
                ArcMode::StartHorizontal => {
                    last = InnerMode::StartHorizontal;
                    last
                }
                ArcMode::StartFlip => {
                    last = if last == InnerMode::StartVertical {
                        InnerMode::StartHorizontal
                    } else {
                        InnerMode::StartVertical
                    };
                    last
                }
                ArcMode::StartLinear => InnerMode::StartLinear,
                ArcMode::ArcAbove => InnerMode::UpArc,
                ArcMode::ArcBelow => InnerMode::DownArc,
            };

            let yArray = &y[i];
            let yArray1 = &y[i + 1];
            let timeArray = timePoints[i];
            let timeArray1 = timePoints[i + 1];
            let dim = yArray.len() / 2 + yArray.len() % 2;

            let mut row = Vec::with_capacity(dim);
            for j in 0..dim {
                let k = j * 2;
                row.push(Arc::new(
                    mode,
                    timeArray,
                    timeArray1,
                    yArray[k],
                    yArray[k + 1],
                    yArray1[k],
                    yArray1[k + 1],
                ));
            }
            arcs.push(row);
        }

        ArcSpline { arcs }
    }

    /// 段数。
    pub fn segmentCount(&self) -> usize {
        self.arcs.len()
    }

    /// 在 `time` 处填充成对的 x/y 值，对齐 `getPos(time, v)`。
    pub fn getPos(&self, time: f32, v: &mut [f32]) {
        let Some(first) = self.arcs.first() else {
            return;
        };
        let lastIndex = self.arcs.len() - 1;
        let start = first[0].time1;
        let end = self.arcs[lastIndex][0].time2;
        let size = v.len();
        let t = time;

        // isExtrapolate == true：范围外按端点切线外推。
        if t < start || t > end {
            let (p, t0) = if t > end { (lastIndex, end) } else { (0, start) };
            let dt = t - t0;
            let mut i = 0usize;
            let mut j = 0usize;
            while i < size.saturating_sub(1) {
                let Some(arc) = self.arcs[p].get(j) else {
                    break;
                };
                if arc.isLinear {
                    v[i] = arc.getLinearX(t0) + dt * arc.linearDX();
                    v[i + 1] = arc.getLinearY(t0) + dt * arc.linearDY();
                } else {
                    arc.setPoint(t0);
                    v[i] = arc.calcX() + dt * arc.calcDX();
                    v[i + 1] = arc.calcY() + dt * arc.calcDY();
                }
                i += 2;
                j += 1;
            }
            return;
        }

        let mut populated = false;
        for row in self.arcs.iter() {
            let mut k = 0usize;
            let mut j = 0usize;
            while j < size.saturating_sub(1) {
                let Some(arc) = row.get(k) else { break };
                if t <= arc.time2 {
                    if arc.isLinear {
                        v[j] = arc.getLinearX(t);
                        v[j + 1] = arc.getLinearY(t);
                    } else {
                        arc.setPoint(t);
                        v[j] = arc.calcX();
                        v[j + 1] = arc.calcY();
                    }
                    populated = true;
                }
                j += 2;
                k += 1;
            }
            if populated {
                return;
            }
        }
    }

    /// 在 `time` 处填充成对的 x/y 速度，对齐 `getSlope(time, v)`。
    pub fn getSlope(&self, time: f32, v: &mut [f32]) {
        let Some(first) = self.arcs.first() else {
            return;
        };
        let last = &self.arcs[self.arcs.len() - 1];
        let t = time.clamp(first[0].time1, last[0].time2);
        let size = v.len();
        let mut populated = false;
        for row in self.arcs.iter() {
            let mut j = 0usize;
            let mut k = 0usize;
            while j < size.saturating_sub(1) {
                let Some(arc) = row.get(k) else { break };
                if t <= arc.time2 {
                    if arc.isLinear {
                        v[j] = arc.linearDX();
                        v[j + 1] = arc.linearDY();
                    } else {
                        arc.setPoint(t);
                        v[j] = arc.calcDX();
                        v[j + 1] = arc.calcDY();
                    }
                    populated = true;
                }
                j += 2;
                k += 1;
            }
            if populated {
                return;
            }
        }
    }
}

/// 对齐 Kotlin `binarySearch`：命中返回 `Ok(index)`，否则返回插入点。
fn binarySearch(array: &[f32], position: f32) -> Result<usize, usize> {
    array.binary_search_by(|value| value.partial_cmp(&position).unwrap_or(Ordering::Equal))
}
