//! 对齐 `SpringSimulation.kt` 与 `SpringEstimation.kt`。
//!
//! 弹簧采用解析解（而非数值积分）：给定初始位移、初始速度与时间差，直接得到
//! 该时刻的位置与速度。时长预估则用包络解析式（欠阻尼）或 Newton-Raphson
//! 迭代（临界阻尼 / 过阻尼）。

/// 对齐 `MillisToNanos`。
pub const MILLIS_TO_NANOS: i64 = 1_000_000;

/// 对齐 `SecondsToMillis`。
pub const SECONDS_TO_MILLIS: f32 = 1_000.0;

/// 对齐 `SecondsToNanos`。
pub const SECONDS_TO_NANOS: f64 = 1_000_000_000.0;

/// 对齐 `MAX_LONG_MILLIS`：留出纳秒换算的余量。
pub const MAX_LONG_MILLIS: i64 = i64::MAX / 1_000_000;

/// 某一时刻的位置与速度，对齐 Kotlin 的 `Motion`。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    pub value: f32,
    pub velocity: f32,
}

/// 对齐 `internal class SpringSimulation`。
///
/// 约定：位移（displacement）是「相对终点的差值」，`finalPosition` 为静止位置。
#[derive(Clone, Debug, PartialEq)]
pub struct SpringSimulation {
    /// 静止位置。
    pub finalPosition: f32,
    /// 固有频率，`sqrt(stiffness)`。
    naturalFreq: f64,
    /// 阻尼比，非负。
    pub dampingRatio: f32,
}

impl SpringSimulation {
    /// 以 `StiffnessVeryLow` 为默认刚度，对齐 Kotlin 构造。
    pub fn new(finalPosition: f32) -> SpringSimulation {
        SpringSimulation {
            finalPosition,
            naturalFreq: (super::spec::STIFFNESS_VERY_LOW as f64).sqrt(),
            dampingRatio: super::spec::DAMPING_RATIO_NO_BOUNCY,
        }
    }

    /// 刚度，`naturalFreq^2`。
    pub fn stiffness(&self) -> f32 {
        (self.naturalFreq * self.naturalFreq) as f32
    }

    /// 设置刚度，必须为正。对齐 Kotlin 的属性 setter 校验。
    pub fn setStiffness(&mut self, value: f32) {
        assert!(value > 0.0, "Spring stiffness constant must be positive.");
        self.naturalFreq = (value as f64).sqrt();
    }

    /// 直接指定固有频率的平方根。
    pub fn withStiffness(mut self, value: f32) -> Self {
        assert!(value > 0.0, "Spring stiffness constant must be positive.");
        self.naturalFreq = (value as f64).sqrt();
        self
    }

    /// 设置阻尼比，必须非负。
    pub fn setDampingRatio(&mut self, value: f32) {
        assert!(value >= 0.0, "Damping ratio must be non-negative");
        self.dampingRatio = value;
    }

    /// 链式设置阻尼比。
    pub fn withDampingRatio(mut self, value: f32) -> Self {
        assert!(value >= 0.0, "Damping ratio must be non-negative");
        self.dampingRatio = value;
        self
    }

    /// 给定上一帧位移与速度，返回加速度。
    pub fn getAcceleration(&self, lastDisplacement: f32, lastVelocity: f32) -> f32 {
        let adjusted = lastDisplacement as f64 - self.finalPosition as f64;
        let k = self.naturalFreq * self.naturalFreq;
        let c = 2.0 * self.naturalFreq * self.dampingRatio as f64;
        (-k * adjusted - c * lastVelocity as f64) as f32
    }

    /// 毫秒推进，对齐 `updateValues`。
    pub fn updateValues(
        &self,
        lastDisplacement: f32,
        lastVelocity: f32,
        timeElapsedMillis: i64,
    ) -> Motion {
        self.updateValuesSeconds(
            lastDisplacement,
            lastVelocity,
            self.finalPosition,
            timeElapsedMillis as f64 / SECONDS_TO_MILLIS as f64,
        )
    }

    /// 纳秒推进，对齐 `updateValuesNanos`。
    pub fn updateValuesNanos(
        &self,
        lastDisplacement: f32,
        lastVelocity: f32,
        timeElapsedNanos: i64,
    ) -> Motion {
        self.updateValuesSeconds(
            lastDisplacement,
            lastVelocity,
            self.finalPosition,
            timeElapsedNanos as f64 / SECONDS_TO_NANOS,
        )
    }

    /// 秒推进的解析解，对齐 `updateValuesSeconds`。
    ///
    /// `finalPosition` 作为参数传入，使同一个模拟对象可以复用到不同目标值上，
    /// 避免 Kotlin 侧「先改 `finalPosition` 再算」的隐式状态。
    pub fn updateValuesSeconds(
        &self,
        lastDisplacement: f32,
        lastVelocity: f32,
        finalPosition: f32,
        deltaTSeconds: f64,
    ) -> Motion {
        let adjusted = lastDisplacement as f64 - finalPosition as f64;
        let dampingRatio = self.dampingRatio as f64;
        let dampingRatioSquared = dampingRatio * dampingRatio;
        let r = -dampingRatio * self.naturalFreq;

        let displacement: f64;
        let currentVelocity: f64;

        if dampingRatio > 1.0 {
            // 过阻尼
            let s = self.naturalFreq * (dampingRatioSquared - 1.0).sqrt();
            let gammaPlus = r + s;
            let gammaMinus = r - s;
            let coeffB = (gammaMinus * adjusted - lastVelocity as f64) / (gammaMinus - gammaPlus);
            let coeffA = adjusted - coeffB;
            let em = (gammaMinus * deltaTSeconds).exp();
            let ep = (gammaPlus * deltaTSeconds).exp();
            displacement = coeffA * em + coeffB * ep;
            currentVelocity = coeffA * gammaMinus * em + coeffB * gammaPlus * ep;
        } else if dampingRatio == 1.0 {
            // 临界阻尼
            let coeffA = adjusted;
            let coeffB = lastVelocity as f64 + self.naturalFreq * adjusted;
            let nFdT = -self.naturalFreq * deltaTSeconds;
            let e = nFdT.exp();
            displacement = (coeffA + coeffB * deltaTSeconds) * e;
            currentVelocity = displacement * (-self.naturalFreq) + coeffB * e;
        } else {
            // 欠阻尼
            let dampedFreq = self.naturalFreq * (1.0 - dampingRatioSquared).sqrt();
            let cosCoeff = adjusted;
            let sinCoeff = (1.0 / dampedFreq) * ((-r * adjusted) + lastVelocity as f64);
            let dFdT = dampedFreq * deltaTSeconds;
            let e = (r * deltaTSeconds).exp();
            displacement = e * (cosCoeff * dFdT.cos() + sinCoeff * dFdT.sin());
            currentVelocity = displacement * r
                + e * (-dampedFreq * cosCoeff * dFdT.sin() + dampedFreq * sinCoeff * dFdT.cos());
        }

        Motion {
            value: (displacement + finalPosition as f64) as f32,
            velocity: currentVelocity as f32,
        }
    }
}

/// 对齐 `estimateAnimationDurationMillis(stiffness, dampingRatio, v0, displacement, delta)`。
pub fn estimateAnimationDurationMillis(
    stiffness: f32,
    dampingRatio: f32,
    initialVelocity: f32,
    initialDisplacement: f32,
    delta: f32,
) -> i64 {
    if dampingRatio == 0.0 {
        return MAX_LONG_MILLIS;
    }
    estimateAnimationDurationMillisF64(
        stiffness as f64,
        dampingRatio as f64,
        initialVelocity as f64,
        initialDisplacement as f64,
        delta as f64,
    )
}

/// 纳秒版时长预估，对齐 `estimateAnimationDurationNanos`。
pub fn estimateAnimationDurationNanos(
    stiffness: f32,
    dampingRatio: f32,
    initialVelocity: f32,
    initialDisplacement: f32,
    delta: f32,
) -> i64 {
    if dampingRatio == 0.0 {
        return MAX_LONG_MILLIS * MILLIS_TO_NANOS;
    }
    (estimateAnimationDurationSecondsF64(
        stiffness as f64,
        dampingRatio as f64,
        initialVelocity as f64,
        initialDisplacement as f64,
        delta as f64,
    ) * SECONDS_TO_NANOS) as i64
}

/// 双精度版时长预估（毫秒）。
pub fn estimateAnimationDurationMillisF64(
    stiffness: f64,
    dampingRatio: f64,
    initialVelocity: f64,
    initialDisplacement: f64,
    delta: f64,
) -> i64 {
    (estimateAnimationDurationSecondsF64(
        stiffness,
        dampingRatio,
        initialVelocity,
        initialDisplacement,
        delta,
    ) * SECONDS_TO_MILLIS as f64) as i64
}

/// 带质量的时长预估，对齐 `estimateAnimationDurationMillis(springConstant, dampingCoefficient, mass, ...)`。
pub fn estimateAnimationDurationMillisWithMass(
    springConstant: f64,
    dampingCoefficient: f64,
    mass: f64,
    initialVelocity: f64,
    initialDisplacement: f64,
    delta: f64,
) -> i64 {
    let criticalDamping = 2.0 * (springConstant * mass).sqrt();
    let dampingRatio = dampingCoefficient / criticalDamping;

    let partialRoot = dampingCoefficient * dampingCoefficient - 4.0 * mass * springConstant;
    let divisor = 1.0 / (2.0 * mass);
    let partialRootReal = if partialRoot < 0.0 { 0.0 } else { partialRoot.sqrt() };
    let partialRootImaginary = if partialRoot < 0.0 {
        partialRoot.abs().sqrt()
    } else {
        0.0
    };

    let firstRootReal = (-dampingCoefficient + partialRootReal) * divisor;
    let firstRootImaginary = partialRootImaginary * divisor;
    let secondRootReal = (-dampingCoefficient - partialRootReal) * divisor;

    (estimateDurationSeconds(
        firstRootReal,
        firstRootImaginary,
        secondRootReal,
        dampingRatio,
        initialVelocity,
        initialDisplacement,
        delta,
    ) * SECONDS_TO_MILLIS as f64) as i64
}

/// 秒为单位的时长预估，对齐私有 `estimateAnimationDurationSeconds`。
fn estimateAnimationDurationSecondsF64(
    stiffness: f64,
    dampingRatio: f64,
    initialVelocity: f64,
    initialDisplacement: f64,
    delta: f64,
) -> f64 {
    let dampingCoefficient = 2.0 * dampingRatio * stiffness.sqrt();

    // 特征方程 x^2 + b x + c = 0 的根（可能为复数）。首项系数取 1 并折入其余计算。
    let partialRoot = dampingCoefficient * dampingCoefficient - 4.0 * stiffness;
    let partialRootReal = if partialRoot < 0.0 { 0.0 } else { partialRoot.sqrt() };
    let partialRootImaginary = if partialRoot < 0.0 {
        partialRoot.abs().sqrt()
    } else {
        0.0
    };

    let firstRootReal = (-dampingCoefficient + partialRootReal) * 0.5;
    let firstRootImaginary = partialRootImaginary * 0.5;
    let secondRootReal = (-dampingCoefficient - partialRootReal) * 0.5;

    estimateDurationSeconds(
        firstRootReal,
        firstRootImaginary,
        secondRootReal,
        dampingRatio,
        initialVelocity,
        initialDisplacement,
        delta,
    )
}

fn estimateDurationSeconds(
    firstRootReal: f64,
    firstRootImaginary: f64,
    secondRootReal: f64,
    dampingRatio: f64,
    initialVelocity: f64,
    initialPosition: f64,
    delta: f64,
) -> f64 {
    if initialPosition == 0.0 && initialVelocity == 0.0 {
        return 0.0;
    }

    // 归一化：把初始位移翻正，速度随之翻转。
    let v0 = if initialPosition < 0.0 {
        -initialVelocity
    } else {
        initialVelocity
    };
    let p0 = initialPosition.abs();

    if dampingRatio > 1.0 {
        estimateOverDamped(firstRootReal, secondRootReal, p0, v0, delta)
    } else if dampingRatio < 1.0 {
        estimateUnderDamped(firstRootReal, firstRootImaginary, p0, v0, delta)
    } else {
        estimateCriticallyDamped(firstRootReal, p0, v0, delta)
    }
}

/// 欠阻尼：直接解包络 `c * e^(r t) = delta`。
fn estimateUnderDamped(
    firstRootReal: f64,
    firstRootImaginary: f64,
    p0: f64,
    v0: f64,
    delta: f64,
) -> f64 {
    let r = firstRootReal;
    let c1 = p0;
    let c2 = (v0 - r * c1) / firstRootImaginary;
    let c = (c1 * c1 + c2 * c2).sqrt();

    (delta / c).ln() / r
}

/// 临界阻尼：Newton-Raphson 迭代 `x(t) = c1 e^(rt) + c2 t e^(rt)`。
fn estimateCriticallyDamped(firstRootReal: f64, p0: f64, v0: f64, delta: f64) -> f64 {
    let r = firstRootReal;
    let c1 = p0;
    let c2 = v0 - r * c1;

    // 初值：分别解 `c1 e^(rt) = delta` 与 `c2 t e^(rt) = delta`，取更大者。
    let t1 = (delta / c1).abs().ln() / r;
    let t2 = {
        // Lambert W 的近似的近似：不动点迭代 6 次。
        let guess = (delta / c2).abs().ln();
        let mut t = guess;
        for _ in 0..=5 {
            t = guess - (t / r).abs().ln();
        }
        t / r
    };
    let mut tCurr = if !t1.is_finite() {
        t2
    } else if !t2.is_finite() {
        t1
    } else {
        t1.max(t2)
    };

    let tInflection = -(r * c1 + c2) / (r * c2);
    let xInflection =
        c1 * (r * tInflection).exp() + c2 * tInflection * (r * tInflection).exp();

    let signedDelta = if tInflection.is_nan() || tInflection <= 0.0 {
        -delta
    } else if tInflection > 0.0 && -xInflection < delta {
        // 极值未越过阈值：从左向右找第一次穿越。
        if c2 < 0.0 && c1 > 0.0 {
            tCurr = 0.0;
        }
        -delta
    } else {
        // 存在三次穿越，取最右侧那一次：把初值放在拐点与凹性变化点之间。
        tCurr = -(2.0 / r) - (c1 / c2);
        delta
    };

    let mut tDelta = f64::MAX;
    let mut iterations = 0;
    while tDelta > 0.001 && iterations < 100 {
        iterations += 1;
        let tLast = tCurr;
        tCurr = iterateNewtonsMethod(
            tCurr,
            |t| (c1 + c2 * t) * (r * t).exp() + signedDelta,
            |t| (c2 * (r * t + 1.0) + c1 * r) * (r * t).exp(),
        );
        tDelta = (tLast - tCurr).abs();
    }

    tCurr
}

/// 过阻尼：Newton-Raphson 迭代 `x(t) = c1 e^(r1 t) + c2 e^(r2 t)`。
fn estimateOverDamped(
    firstRootReal: f64,
    secondRootReal: f64,
    p0: f64,
    v0: f64,
    delta: f64,
) -> f64 {
    let r1 = firstRootReal;
    let r2 = secondRootReal;
    let c2 = (r1 * p0 - v0) / (r1 - r2);
    let c1 = p0 - c2;

    let t1 = (delta / c1).abs().ln() / r1;
    let t2 = (delta / c2).abs().ln() / r2;
    let mut tCurr = if !t1.is_finite() {
        t2
    } else if !t2.is_finite() {
        t1
    } else {
        t1.max(t2)
    };

    let tInflection = ((c1 * r1) / (-c2 * r2)).ln() / (r2 - r1);
    let xInflection = || c1 * (r1 * tInflection).exp() + c2 * (r2 * tInflection).exp();

    let signedDelta = if tInflection.is_nan() || tInflection <= 0.0 {
        -delta
    } else if tInflection > 0.0 && -xInflection() < delta {
        if c2 > 0.0 && c1 < 0.0 {
            tCurr = 0.0;
        }
        -delta
    } else {
        tCurr = (-(c2 * r2 * r2) / (c1 * r1 * r1)).ln() / (r1 - r2);
        delta
    };

    // 初值已经足够精确时直接返回。
    if (c1 * r1 * (r1 * tCurr).exp() + c2 * r2 * (r2 * tCurr).exp()).abs() < 0.0001 {
        return tCurr;
    }

    let mut tDelta = f64::MAX;
    let mut iterations = 0;
    while tDelta > 0.001 && iterations < 100 {
        iterations += 1;
        let tLast = tCurr;
        tCurr = iterateNewtonsMethod(
            tCurr,
            |t| c1 * (r1 * t).exp() + c2 * (r2 * t).exp() + signedDelta,
            |t| c1 * r1 * (r1 * t).exp() + c2 * r2 * (r2 * t).exp(),
        );
        tDelta = (tLast - tCurr).abs();
    }

    tCurr
}

fn iterateNewtonsMethod(
    x: f64,
    fnValue: impl Fn(f64) -> f64,
    fnPrime: impl Fn(f64) -> f64,
) -> f64 {
    let derivative = fnPrime(x);
    if derivative == 0.0 {
        return x;
    }
    x - fnValue(x) / derivative
}
