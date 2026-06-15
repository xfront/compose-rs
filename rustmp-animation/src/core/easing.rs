//! 对齐 `Easing.kt` / `EasingFunctions.kt` / `PathEasing.kt`，以及
//! `ui-graphics` 里被 easing 复用的 `Bezier.kt` 数学。

use std::f64::consts::PI;
use std::rc::Rc;

/// 对齐 `Bezier.kt` 的 `Epsilon`（Double 判定）。
const EPSILON: f64 = 1e-7;

/// 对齐 `Bezier.kt` 的 `FloatEpsilon`：浮点求根容差。
const FLOAT_EPSILON: f32 = 1.05e-6;

/// 对齐 `CubicBezierEasing.oneUlpAt1`。
const ONE_ULP_AT_1: f32 = 1.1920929e-7;

/// 把任意求根结果约束到 `[0, 1]`，超出容差返回 `NaN`。对齐 `clampValidRootInUnitRange`。
fn clampValidRootInUnitRange(root: f32) -> f32 {
    let clamped = root.clamp(0.0, 1.0);
    if (clamped - root).abs() > FLOAT_EPSILON {
        f32::NAN
    } else {
        clamped
    }
}

/// 把求根结果写入 `roots`，返回写入数量（0 或 1）。对齐 `writeValidRootInUnitRange`。
fn writeValidRootInUnitRange(root: f32, roots: &mut Vec<f32>) -> usize {
    let clamped = clampValidRootInUnitRange(root);
    roots.push(clamped);
    if clamped.is_nan() {
        0
    } else {
        1
    }
}

/// 对齐 `evaluateCubic(p1, p2, t)`：起点 `(0,0)`、终点 `(1,1)` 的三次贝塞尔求值。
pub fn evaluateCubic(p1: f32, p2: f32, t: f32) -> f32 {
    let a = 1.0 / 3.0 + (p1 - p2);
    let b = p2 - 2.0 * p1;
    let c = p1;
    3.0 * ((a * t + b) * t + c) * t
}

/// 对齐 `evaluateCubic(p0, p1, p2, p3, t)`：任意四点的三次贝塞尔求值。
pub fn evaluateCubicAt(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let a = p3 + 3.0 * (p1 - p2) - p0;
    let b = 3.0 * (p2 - 2.0 * p1 + p0);
    let c = 3.0 * (p1 - p0);
    ((a * t + b) * t + c) * t + p0
}

/// 对齐 `evaluateLine`。
pub fn evaluateLine(p0: f32, p1: f32, t: f32) -> f32 {
    (p1 - p0) * t + p0
}

/// 对齐 `evaluateQuadratic`。
pub fn evaluateQuadratic(p0: f32, p1: f32, p2: f32, t: f32) -> f32 {
    let by = 2.0 * (p1 - p0);
    let ay = p2 - 2.0 * p1 + p0;
    (ay * t + by) * t + p0
}

/// 对齐 `findFirstCubicRoot`：Cardano 算法求 `[0,1]` 内第一个实根。
pub fn findFirstCubicRoot(p0: f32, p1: f32, p2: f32, p3: f32) -> f32 {
    let mut a = 3.0 * (p0 as f64 - 2.0 * p1 as f64 + p2 as f64);
    let mut b = 3.0 * (p1 as f64 - p0 as f64);
    let mut c = p0 as f64;
    let d = -(p0 as f64) + 3.0 * (p1 as f64 - p2 as f64) + p3 as f64;

    // 退化为二次/一次
    if (d - 0.0).abs() < EPSILON {
        if (a - 0.0).abs() < EPSILON {
            if (b - 0.0).abs() < EPSILON {
                return f32::NAN;
            }
            return clampValidRootInUnitRange((-c / b) as f32);
        }
        let q = (b * b - 4.0 * a * c).sqrt();
        let a2 = 2.0 * a;
        let root = clampValidRootInUnitRange(((q - b) / a2) as f32);
        if !root.is_nan() {
            return root;
        }
        return clampValidRootInUnitRange(((-b - q) / a2) as f32);
    }

    a /= d;
    b /= d;
    c /= d;

    let o3 = (3.0 * b - a * a) / 9.0;
    let q2 = (2.0 * a * a * a - 9.0 * a * b + 27.0 * c) / 54.0;
    let discriminant = q2 * q2 + o3 * o3 * o3;
    let a3 = a / 3.0;

    if discriminant < 0.0 {
        let mp33 = -(o3 * o3 * o3);
        let r = mp33.sqrt();
        let t = -q2 / r;
        let cosPhi = t.clamp(-1.0, 1.0);
        let phi = cosPhi.acos();
        let t1 = 2.0 * r.cbrt();

        let root = clampValidRootInUnitRange((t1 * (phi / 3.0).cos() - a3) as f32);
        if !root.is_nan() {
            return root;
        }
        let root = clampValidRootInUnitRange((t1 * ((phi + 2.0 * PI) / 3.0).cos() - a3) as f32);
        if !root.is_nan() {
            return root;
        }
        return clampValidRootInUnitRange((t1 * ((phi + 4.0 * PI) / 3.0).cos() - a3) as f32);
    } else if discriminant == 0.0 {
        let u1 = -q2.cbrt();
        let root = clampValidRootInUnitRange((2.0 * u1 - a3) as f32);
        if !root.is_nan() {
            return root;
        }
        return clampValidRootInUnitRange((-u1 - a3) as f32);
    }

    let sd = discriminant.sqrt();
    let u1 = (-q2 + sd).cbrt();
    let v1 = (q2 + sd).cbrt();
    clampValidRootInUnitRange((u1 - v1 - a3) as f32)
}

/// 对齐 `findFirstQuadraticRoot`。
fn findFirstQuadraticRoot(p0: f32, p1: f32, p2: f32) -> f32 {
    let a = p0 as f64;
    let b = p1 as f64;
    let c = p2 as f64;
    let d = a - 2.0 * b + c;

    if d != 0.0 {
        let v1 = -(b * b - a * c).sqrt();
        let v2 = -a + b;
        let root = clampValidRootInUnitRange((-(v1 + v2) / d) as f32);
        if !root.is_nan() {
            return root;
        }
        return clampValidRootInUnitRange(((v1 - v2) / d) as f32);
    } else if b != c {
        return clampValidRootInUnitRange(((2.0 * b - c) / (2.0 * b - 2.0 * c)) as f32);
    }
    f32::NAN
}

/// 对齐 `findFirstLineRoot`。
fn findFirstLineRoot(p0: f32, p1: f32) -> f32 {
    clampValidRootInUnitRange(-p0 / (p1 - p0))
}

/// 对齐 `computeCubicVerticalBounds`：返回曲线在 `[0,1]` 上的 y 极值 `(min, max)`。
pub fn computeCubicVerticalBounds(p0y: f32, p1y: f32, p2y: f32, p3y: f32) -> (f32, f32) {
    let mut roots = Vec::with_capacity(5);
    let d0 = 3.0 * (p1y - p0y);
    let d1 = 3.0 * (p2y - p1y);
    let d2 = 3.0 * (p3y - p2y);

    // 一阶导（二次）的根
    let mut count = findQuadraticRoots(d0, d1, d2, &mut roots);
    // 二阶导（一次）的根
    let dd0 = 2.0 * (d1 - d0);
    let dd1 = 2.0 * (d2 - d1);
    count += writeValidRootInUnitRange(findFirstLineRoot(dd0, dd1), &mut roots);

    let mut minY = p0y.min(p3y);
    let mut maxY = p0y.max(p3y);
    for index in 0..count {
        let t = roots[index];
        let y = evaluateCubicAt(p0y, p1y, p2y, p3y, t);
        minY = minY.min(y);
        maxY = maxY.max(y);
    }
    (minY, maxY)
}

/// 对齐 `findQuadraticRoots`：把有效根写入 `roots`，返回数量（0/1/2）。
fn findQuadraticRoots(p0: f32, p1: f32, p2: f32, roots: &mut Vec<f32>) -> usize {
    let a = p0 as f64;
    let b = p1 as f64;
    let c = p2 as f64;
    let d = a - 2.0 * b + c;

    let mut count = 0usize;
    if d != 0.0 {
        let v1 = -(b * b - a * c).sqrt();
        let v2 = -a + b;
        count += writeValidRootInUnitRange((-(v1 + v2) / d) as f32, roots);
        count += writeValidRootInUnitRange(((v1 - v2) / d) as f32, roots);
        if count > 1 {
            let (start, s, t) = (roots.len() - count, roots[roots.len() - count], roots[roots.len() - count + 1]);
            if s > t {
                roots.swap(start, start + 1);
            } else if s == t {
                roots.pop();
                count -= 1;
            }
        }
    } else if b != c {
        count += writeValidRootInUnitRange(((2.0 * b - c) / (2.0 * b - 2.0 * c)) as f32, roots);
    }
    count
}

/// 缓动曲线。对齐 Kotlin 的 `fun interface Easing`。
#[derive(Clone)]
pub enum Easing {
    /// `LinearEasing`。
    Linear,
    /// `CubicBezierEasing(x1, y1, x2, y2)`。
    CubicBezier { x1: f32, y1: f32, x2: f32, y2: f32 },
    /// `Elastic` 系列：pow + sin 公式，无法用单条贝塞尔表达。
    Elastic { mode: ElasticMode },
    /// `Bounce` 系列：四段二次抛物线。
    Bounce { mode: BounceMode },
    /// 任意 `Path` 表达的节奏曲线。
    Path(Rc<PathEasing>),
    /// 自定义闭包，对齐 `fun easing(function: (Float) -> Float)`。
    Custom(Rc<dyn Fn(f32) -> f32>),
}

/// Elastic 的三种形态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElasticMode {
    In,
    Out,
    InOut,
}

/// Bounce 的三种形态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BounceMode {
    In,
    Out,
    InOut,
}

impl Easing {
    /// 对齐 `CubicBezierEasing(a, b, c, d)`。
    pub fn cubicBezier(x1: f32, y1: f32, x2: f32, y2: f32) -> Easing {
        assert!(
            (0.0..=1.0).contains(&x1) && (0.0..=1.0).contains(&x2),
            "Invalid component values in constructor of CubicBezierEasing."
        );
        Easing::CubicBezier { x1, y1, x2, y2 }
    }

    /// 对齐 `fun easing(function: (Float) -> Float): Easing`。
    pub fn fromFn(function: impl Fn(f32) -> f32 + 'static) -> Easing {
        Easing::Custom(Rc::new(function))
    }

    /// 对齐 `PathEasing(path)`。
    pub fn fromPath(path: Path) -> Easing {
        Easing::Path(Rc::new(PathEasing::new(path)))
    }

    /// 对齐 `Easing.transform(fraction)`。
    pub fn transform(&self, fraction: f32) -> f32 {
        match self {
            Self::Linear => fraction,
            Self::CubicBezier { x1, y1, x2, y2 } => {
                if fraction <= 0.0 {
                    return 0.0;
                }
                if fraction >= 1.0 {
                    return 1.0;
                }
                let (min, max) = computeCubicVerticalBounds(0.0, *y1, *y2, 1.0);
                let f = fraction.max(ONE_ULP_AT_1);
                let t = findFirstCubicRoot(-f, x1 - f, x2 - f, 1.0 - f);
                evaluateCubic(*y1, *y2, t).clamp(min, max)
            }
            Self::Elastic { mode } => match mode {
                ElasticMode::In => {
                    let c4 = (2.0 * PI as f32) / 3.0;
                    if fraction == 0.0 {
                        0.0
                    } else if fraction == 1.0 {
                        1.0
                    } else {
                        -(2.0f32).powf(10.0 * fraction - 10.0)
                            * ((fraction * 10.0 - 10.75) * c4).sin()
                    }
                }
                ElasticMode::Out => {
                    let c4 = (2.0 * PI as f32) / 3.0;
                    if fraction == 0.0 {
                        0.0
                    } else if fraction == 1.0 {
                        1.0
                    } else {
                        (2.0f32).powf(-10.0 * fraction)
                            * ((fraction * 10.0 - 0.75) * c4).sin()
                            + 1.0
                    }
                }
                ElasticMode::InOut => {
                    let c5 = (2.0 * PI as f32) / 4.5;
                    if fraction == 0.0 {
                        0.0
                    } else if fraction == 1.0 {
                        1.0
                    } else if fraction <= 0.5 {
                        -(2.0f32.powf(20.0 * fraction - 10.0)
                            * ((20.0 * fraction - 11.125) * c5).sin())
                            / 2.0
                    } else {
                        (2.0f32.powf(-20.0 * fraction + 10.0)
                            * ((fraction * 20.0 - 11.125) * c5).sin())
                            / 2.0
                            + 1.0
                    }
                }
            },
            Self::Bounce { mode } => match mode {
                BounceMode::Out => bounceOut(fraction),
                BounceMode::In => 1.0 - bounceOut(1.0 - fraction),
                BounceMode::InOut => {
                    if fraction < 0.5 {
                        (1.0 - bounceOut(1.0 - 2.0 * fraction)) / 2.0
                    } else {
                        (1.0 + bounceOut(2.0 * fraction - 1.0)) / 2.0
                    }
                }
            },
            Self::Path(easing) => easing.transform(fraction),
            Self::Custom(function) => function(fraction),
        }
    }
}

impl Default for Easing {
    fn default() -> Self {
        Self::Linear
    }
}

impl PartialEq for Easing {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Linear, Self::Linear) => true,
            (
                Self::CubicBezier {
                    x1: a1,
                    y1: b1,
                    x2: c1,
                    y2: d1,
                },
                Self::CubicBezier {
                    x1: a2,
                    y1: b2,
                    x2: c2,
                    y2: d2,
                },
            ) => a1 == a2 && b1 == b2 && c1 == c2 && d1 == d2,
            (Self::Elastic { mode: a }, Self::Elastic { mode: b }) => a == b,
            (Self::Bounce { mode: a }, Self::Bounce { mode: b }) => a == b,
            (Self::Path(a), Self::Path(b)) => Rc::ptr_eq(a, b),
            (Self::Custom(a), Self::Custom(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl std::fmt::Debug for Easing {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Linear => formatter.write_str("Easing::Linear"),
            Self::CubicBezier { x1, y1, x2, y2 } => formatter
                .debug_struct("CubicBezier")
                .field("x1", x1)
                .field("y1", y1)
                .field("x2", x2)
                .field("y2", y2)
                .finish(),
            Self::Elastic { mode } => {
                formatter.write_str("Easing::Elastic(")?;
                std::fmt::Debug::fmt(mode, formatter)?;
                formatter.write_str(")")
            }
            Self::Bounce { mode } => {
                formatter.write_str("Easing::Bounce(")?;
                std::fmt::Debug::fmt(mode, formatter)?;
                formatter.write_str(")")
            }
            Self::Path(_) => formatter.write_str("Easing::Path"),
            Self::Custom(_) => formatter.write_str("Easing::Custom"),
        }
    }
}

/// `EaseOutBounce` 的四段实现。
fn bounceOut(fraction: f32) -> f32 {
    let n1 = 7.5625f32;
    let d1 = 2.75f32;
    let mut t = fraction;

    if t < 1.0 / d1 {
        n1 * t * t
    } else if t < 2.0 / d1 {
        t -= 1.5 / d1;
        n1 * t * t + 0.75
    } else if t < 2.5 / d1 {
        t -= 2.25 / d1;
        n1 * t * t + 0.9375
    } else {
        t -= 2.625 / d1;
        n1 * t * t + 0.984375
    }
}

/// 对齐 `LinearEasing`。
pub const LINEAR_EASING: Easing = Easing::Linear;

/// 对齐 `FastOutSlowInEasing`。
pub const FAST_OUT_SLOW_IN_EASING: Easing = Easing::CubicBezier {
    x1: 0.4,
    y1: 0.0,
    x2: 0.2,
    y2: 1.0,
};

/// 对齐 `LinearOutSlowInEasing`。
pub const LINEAR_OUT_SLOW_IN_EASING: Easing = Easing::CubicBezier {
    x1: 0.0,
    y1: 0.0,
    x2: 0.2,
    y2: 1.0,
};

/// 对齐 `FastOutLinearInEasing`。
pub const FAST_OUT_LINEAR_IN_EASING: Easing = Easing::CubicBezier {
    x1: 0.4,
    y1: 0.0,
    x2: 1.0,
    y2: 1.0,
};

/// 对齐 `Ease`。
pub const EASE: Easing = Easing::CubicBezier {
    x1: 0.25,
    y1: 0.1,
    x2: 0.25,
    y2: 1.0,
};

/// 对齐 `EaseOut`。
pub const EASE_OUT: Easing = Easing::CubicBezier {
    x1: 0.0,
    y1: 0.0,
    x2: 0.58,
    y2: 1.0,
};

/// 对齐 `EaseIn`。
pub const EASE_IN: Easing = Easing::CubicBezier {
    x1: 0.42,
    y1: 0.0,
    x2: 1.0,
    y2: 1.0,
};

/// 对齐 `EaseInOut`。
pub const EASE_IN_OUT: Easing = Easing::CubicBezier {
    x1: 0.42,
    y1: 0.0,
    x2: 0.58,
    y2: 1.0,
};

macro_rules! bezier_easing {
    ($name:ident, $x1:expr, $y1:expr, $x2:expr, $y2:expr) => {
        /// 由 `EasingFunctions.kt` 中的命名曲线展开的常量。
        pub const $name: Easing = Easing::CubicBezier {
            x1: $x1,
            y1: $y1,
            x2: $x2,
            y2: $y2,
        };
    };
}

bezier_easing!(EASE_IN_SINE, 0.12, 0.0, 0.39, 0.0);
bezier_easing!(EASE_OUT_SINE, 0.61, 1.0, 0.88, 1.0);
bezier_easing!(EASE_IN_OUT_SINE, 0.37, 0.0, 0.63, 1.0);
bezier_easing!(EASE_IN_QUAD, 0.11, 0.0, 0.50, 0.0);
bezier_easing!(EASE_OUT_QUAD, 0.50, 1.0, 0.89, 1.0);
bezier_easing!(EASE_IN_OUT_QUAD, 0.45, 0.0, 0.55, 1.0);
bezier_easing!(EASE_IN_CUBIC, 0.32, 0.0, 0.67, 0.0);
bezier_easing!(EASE_OUT_CUBIC, 0.33, 1.0, 0.68, 1.0);
bezier_easing!(EASE_IN_OUT_CUBIC, 0.65, 0.0, 0.35, 1.0);
bezier_easing!(EASE_IN_QUART, 0.50, 0.0, 0.75, 0.0);
bezier_easing!(EASE_OUT_QUART, 0.25, 1.0, 0.50, 1.0);
bezier_easing!(EASE_IN_OUT_QUART, 0.76, 0.0, 0.24, 1.0);
bezier_easing!(EASE_IN_QUINT, 0.64, 0.0, 0.78, 0.0);
bezier_easing!(EASE_OUT_QUINT, 0.22, 1.0, 0.36, 1.0);
bezier_easing!(EASE_IN_OUT_QUINT, 0.83, 0.0, 0.17, 1.0);
bezier_easing!(EASE_IN_EXPO, 0.70, 0.0, 0.84, 0.0);
bezier_easing!(EASE_OUT_EXPO, 0.16, 1.0, 0.30, 1.0);
bezier_easing!(EASE_IN_OUT_EXPO, 0.87, 0.0, 0.13, 1.0);
bezier_easing!(EASE_IN_CIRC, 0.55, 0.0, 1.00, 0.45);
bezier_easing!(EASE_OUT_CIRC, 0.00, 0.55, 0.45, 1.0);
bezier_easing!(EASE_IN_OUT_CIRC, 0.85, 0.0, 0.15, 1.0);
bezier_easing!(EASE_IN_BACK, 0.36, 0.0, 0.66, -0.56);
bezier_easing!(EASE_OUT_BACK, 0.34, 1.56, 0.64, 1.0);
bezier_easing!(EASE_IN_OUT_BACK, 0.68, -0.6, 0.32, 1.6);

/// 对齐 `EaseInElastic`。
pub const EASE_IN_ELASTIC: Easing = Easing::Elastic {
    mode: ElasticMode::In,
};

/// 对齐 `EaseOutElastic`。
pub const EASE_OUT_ELASTIC: Easing = Easing::Elastic {
    mode: ElasticMode::Out,
};

/// 对齐 `EaseInOutElastic`。
pub const EASE_IN_OUT_ELASTIC: Easing = Easing::Elastic {
    mode: ElasticMode::InOut,
};

/// 对齐 `EaseInBounce`。
pub const EASE_IN_BOUNCE: Easing = Easing::Bounce {
    mode: BounceMode::In,
};

/// 对齐 `EaseOutBounce`。
pub const EASE_OUT_BOUNCE: Easing = Easing::Bounce {
    mode: BounceMode::Out,
};

/// 对齐 `EaseInOutBounce`。
pub const EASE_IN_OUT_BOUNCE: Easing = Easing::Bounce {
    mode: BounceMode::InOut,
};

/// 贝塞尔线段：`Line` 只有端点，`Quadratic`/`Cubic` 含控制点。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathSegment {
    /// 仅移动画笔，不参与求值，对齐 `PathSegment.Type.Move`。
    Move,
    /// 直线段。
    Line {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
    },
    /// 二次曲线段。
    Quadratic {
        x0: f32,
        y0: f32,
        cx: f32,
        cy: f32,
        x1: f32,
        y1: f32,
    },
    /// 三次曲线段。
    Cubic {
        x0: f32,
        y0: f32,
        c1x: f32,
        c1y: f32,
        c2x: f32,
        c2y: f32,
        x1: f32,
        y1: f32,
    },
}

impl PathSegment {
    /// 段起点 x。
    pub fn startX(&self) -> f32 {
        match self {
            Self::Move => f32::NAN,
            Self::Line { x0, .. } | Self::Quadratic { x0, .. } | Self::Cubic { x0, .. } => *x0,
        }
    }

    /// 段终点 x。
    pub fn endX(&self) -> f32 {
        match self {
            Self::Move => f32::NAN,
            Self::Line { x1, .. } | Self::Quadratic { x1, .. } | Self::Cubic { x1, .. } => *x1,
        }
    }

    /// 在参数 `t` 处求 x。
    pub fn evaluateX(&self, t: f32) -> f32 {
        match self {
            Self::Move => f32::NAN,
            Self::Line { x0, x1, .. } => evaluateLine(*x0, *x1, t),
            Self::Quadratic { x0, cx, x1, .. } => evaluateQuadratic(*x0, *cx, *x1, t),
            Self::Cubic {
                x0,
                c1x,
                c2x,
                x1,
                ..
            } => evaluateCubicAt(*x0, *c1x, *c2x, *x1, t),
        }
    }

    /// 在参数 `t` 处求 y。对齐 `evaluateY(segment, t)`。
    pub fn evaluateY(&self, t: f32) -> f32 {
        match self {
            Self::Move => f32::NAN,
            Self::Line { y0, y1, .. } => evaluateLine(*y0, *y1, t),
            Self::Quadratic { y0, cy, y1, .. } => evaluateQuadratic(*y0, *cy, *y1, t),
            Self::Cubic {
                y0,
                c1y,
                c2y,
                y1,
                ..
            } => evaluateCubicAt(*y0, *c1y, *c2y, *y1, t),
        }
    }

    /// 水平包围盒 `(minX, maxX)`。对齐 `computeHorizontalBounds`。
    pub fn horizontalBounds(&self) -> (f32, f32) {
        let (mut minX, mut maxX) = match self {
            Self::Move => return (f32::NAN, f32::NAN),
            Self::Line { x0, x1, .. } => (x0.min(*x1), x0.max(*x1)),
            Self::Quadratic { x0, x1, .. } => (x0.min(*x1), x0.max(*x1)),
            Self::Cubic { x0, x1, .. } => (x0.min(*x1), x0.max(*x1)),
        };
        let mut roots = Vec::with_capacity(5);
        let count = match self {
            Self::Quadratic { x0, cx, x1, .. } => {
                let d0 = 2.0 * (cx - x0);
                let d1 = 2.0 * (x1 - cx);
                writeValidRootInUnitRange(findFirstLineRoot(d0, d1), &mut roots)
            }
            Self::Cubic {
                x0,
                c1x,
                c2x,
                x1,
                ..
            } => {
                let d0 = 3.0 * (c1x - x0);
                let d1 = 3.0 * (c2x - c1x);
                let d2 = 3.0 * (x1 - c2x);
                let mut count = findQuadraticRoots(d0, d1, d2, &mut roots);
                let dd0 = 2.0 * (d1 - d0);
                let dd1 = 2.0 * (d2 - d1);
                count += writeValidRootInUnitRange(findFirstLineRoot(dd0, dd1), &mut roots);
                count
            }
            _ => 0,
        };
        for index in 0..count {
            let x = self.evaluateX(roots[index]);
            minX = minX.min(x);
            maxX = maxX.max(x);
        }
        (minX, maxX)
    }

    /// 求 `x(t) == fraction` 的第一个根。对齐 `findFirstRoot(segment, fraction)`。
    pub fn findFirstRoot(&self, fraction: f32) -> f32 {
        match self {
            Self::Move => f32::NAN,
            Self::Line { x0, x1, .. } => findFirstLineRoot(*x0 - fraction, *x1 - fraction),
            Self::Quadratic { x0, cx, x1, .. } => {
                findFirstQuadraticRoot(*x0 - fraction, *cx - fraction, *x1 - fraction)
            }
            Self::Cubic {
                x0,
                c1x,
                c2x,
                x1,
                ..
            } => findFirstCubicRoot(
                *x0 - fraction,
                *c1x - fraction,
                *c2x - fraction,
                *x1 - fraction,
            ),
        }
    }
}

/// 供 `PathEasing` 使用的最小路径构造器。
///
/// 本层没有 `ui-graphics` 的完整 `Path`，只保留缓动需要的 move/line/quadratic/cubic；
/// 不支持 `conicTo`（Kotlin 侧也是按二次曲线展开的近似）。
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    segments: Vec<PathSegment>,
    startX: f32,
    startY: f32,
    lastX: f32,
    lastY: f32,
    closed: bool,
}

impl Path {
    /// 空路径。
    pub fn new() -> Self {
        Self::default()
    }

    /// 已生成的段列表。
    pub fn segments(&self) -> &[PathSegment] {
        &self.segments
    }

    /// 对齐 `Path.moveTo`。
    pub fn moveTo(&mut self, x: f32, y: f32) -> &mut Self {
        self.startX = x;
        self.startY = y;
        self.lastX = x;
        self.lastY = y;
        self
    }

    /// 对齐 `Path.lineTo`。
    pub fn lineTo(&mut self, x: f32, y: f32) -> &mut Self {
        self.push(PathSegment::Line {
            x0: self.lastX,
            y0: self.lastY,
            x1: x,
            y1: y,
        });
        self.lastX = x;
        self.lastY = y;
        self
    }

    /// 对齐 `Path.quadraticBezierTo`：按控制点升阶为三次段处理，保持与 Kotlin 一致的结果。
    pub fn quadraticTo(&mut self, cx: f32, cy: f32, x: f32, y: f32) -> &mut Self {
        self.push(PathSegment::Quadratic {
            x0: self.lastX,
            y0: self.lastY,
            cx,
            cy,
            x1: x,
            y1: y,
        });
        self.lastX = x;
        self.lastY = y;
        self
    }

    /// 对齐 `Path.cubicTo`。
    pub fn cubicTo(&mut self, c1x: f32, c1y: f32, c2x: f32, c2y: f32, x: f32, y: f32) -> &mut Self {
        self.push(PathSegment::Cubic {
            x0: self.lastX,
            y0: self.lastY,
            c1x,
            c1y,
            c2x,
            c2y,
            x1: x,
            y1: y,
        });
        self.lastX = x;
        self.lastY = y;
        self
    }

    /// 对齐 `Path.relativeLineTo`。
    pub fn relativeLineTo(&mut self, dx: f32, dy: f32) -> &mut Self {
        let (x, y) = (self.lastX + dx, self.lastY + dy);
        self.lineTo(x, y)
    }

    /// 闭合回起点。缓动路径一旦闭合即不合法，`PathEasing` 会据此拒绝。
    pub fn close(&mut self) -> &mut Self {
        if self.lastX != self.startX || self.lastY != self.startY {
            self.lineTo(self.startX, self.startY);
        }
        self.closed = true;
        self
    }

    /// 路径是否已闭合。
    pub fn isClosed(&self) -> bool {
        self.closed
    }

    fn push(&mut self, segment: PathSegment) {
        self.segments.push(segment);
    }
}

impl Default for Path {
    fn default() -> Self {
        Self {
            segments: Vec::new(),
            startX: 0.0,
            startY: 0.0,
            lastX: 0.0,
            lastY: 0.0,
            closed: false,
        }
    }
}

/// 对齐 `PathEasing`：把 `Path` 变成 `y = f(x)` 的节奏曲线。
///
/// Kotlin 侧使用 `IntervalTree` 做分段查找，这里分段数量有限，直接线性查找即可。
#[derive(Clone, Debug)]
pub struct PathEasing {
    segments: Vec<PathSegment>,
    bounds: Vec<(f32, f32)>,
    valid: bool,
}

impl PathEasing {
    /// 从路径构造；路径必须在 x 轴连续且覆盖 `[0,1]`。
    pub fn new(path: Path) -> Self {
        let segments: Vec<PathSegment> = path
            .segments
            .into_iter()
            .filter(|segment| !matches!(segment, PathSegment::Move))
            .collect();
        let bounds: Vec<(f32, f32)> = segments.iter().map(|segment| segment.horizontalBounds()).collect();
        let valid = !path.closed && Self::checkCoverage(&segments, &bounds);
        Self {
            segments,
            bounds,
            valid,
        }
    }

    /// 对齐 Kotlin 初始化时的 `requirePrecondition`：路径必须连续覆盖 `[0.0, 1.0]`。
    fn checkCoverage(segments: &[PathSegment], bounds: &[(f32, f32)]) -> bool {
        if segments.is_empty() {
            return false;
        }
        let covers = |value: f32| {
            bounds
                .iter()
                .any(|(min, max)| (value - min).abs() <= FLOAT_EPSILON || (value >= *min && value <= *max))
        };
        covers(0.0) && covers(1.0)
    }

    /// 路径是否满足缓动约束，对齐 Kotlin 的 `requirePrecondition`。
    pub fn isValid(&self) -> bool {
        self.valid
    }

    /// 对齐 `PathEasing.transform`。
    pub fn transform(&self, fraction: f32) -> f32 {
        if fraction <= 0.0 {
            return 0.0;
        }
        if fraction >= 1.0 {
            return 1.0;
        }
        for (index, segment) in self.segments.iter().enumerate() {
            let (min, max) = self.bounds[index];
            if fraction < min || fraction > max {
                continue;
            }
            let t = segment.findFirstRoot(fraction);
            if t.is_nan() {
                continue;
            }
            return segment.evaluateY(t);
        }
        // 与 Kotlin 一致：找不到有效分段时退化到线性，避免 NaN 污染动画。
        fraction
    }
}
