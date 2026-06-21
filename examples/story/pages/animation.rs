//! Animation 演示页（对齐 compose-rs story `page_animation` 的 9 个演示，逐一同源移植）：
//! 1 Tween · 2 SpringSimulation · 3 CurvedAnimation · 4 AnimatedValue · 5 Fling ·
//! 6 TweenSequence · 7 Interval+Reverse · 8 Spring Presets · 9 Easing Showcase。
//!
//! 数学辅助（`animBall` / `springValue` / `easing` 26 条 / `sequenceValue` /
//! `intervalMap` / `nextRand`）与 `AnimCtrl` 控制器均与 compose-rs 同源移植。
//! 帧驱动范式：`disposableEffect` 注册持久 `onAnimationFrame` 回调 → 每帧写 `tick`
//! 状态触发重组（必须被卡片读取）→ `requestAnimFrameAfter` 维持帧率；停止条件满足
//! 即停驱，页面切走时子作用域 effect 被 dispose。绘制直接用 `DrawCmd`（圆用 `Path`）。

use std::time::Instant;

use rustmp::animation::driver::{frameInterval, onAnimationFrame, requestAnimFrameAfter};
use rustmp::runtime::prelude::disposableEffect;

use crate::common::*;
use crate::prelude::*;
use examples::story_i18n::tr;

// ══════════════════════════ 数学 / 绘制辅助（与 compose-rs 同源）══════════════════════════

// `fillCircle` 提升到 common 供多页共用。

/// 立体感小球：投影 + 球体 + 高光（compose-rs `anim_ball` 同源）。
fn animBall(x: f32, y: f32, r: f32, col: Color) {
    fillCircle(x + 1.5, y + 2.0, r, [0.0, 0.0, 0.0, 0.15]);
    fillCircle(x, y, r, col);
    fillCircle(x - r * 0.25, y - r * 0.3, r * 0.35, [1.0, 1.0, 1.0, 0.35]);
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> Color {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, 1.0]
}

fn easeInOutCubic(t: f32) -> f32 {
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

fn easeInOutBack(t: f32) -> f32 {
    let c2 = 1.70158 * 1.525;
    if t < 0.5 {
        ((2.0 * t).powi(2) * ((c2 + 1.0) * 2.0 * t - c2)) / 2.0
    } else {
        ((2.0 * t - 2.0).powi(2) * ((c2 + 1.0) * (t * 2.0 - 2.0) + c2) + 2.0) / 2.0
    }
}

/// 弹簧仿真解析解（目标 1、初值 0、初速 0）：x'' = k(1-x) - c·x'。
fn springValue(t: f32, k: f32, c: f32) -> f32 {
    let disc = c * c - 4.0 * k;
    if disc.abs() < 1e-3 {
        let a = c / 2.0;
        1.0 - (-a * t).exp() * (1.0 + a * t)
    } else if disc > 0.0 {
        let s = disc.sqrt();
        let r1 = (-c + s) / 2.0;
        let r2 = (-c - s) / 2.0;
        1.0 - (r2 * (r1 * t).exp() - r1 * (r2 * t).exp()) / (r2 - r1)
    } else {
        let s = (-disc).sqrt();
        1.0 - (-c * t / 2.0).exp() * ((s * t / 2.0).cos() + (c / s) * (s * t / 2.0).sin())
    }
}

/// LCG 伪随机（0..1），种子挂在 `MutableState`（非全局变量）。
fn nextRand(seed: &MutableState<u64>) -> f32 {
    let s = seed.get().wrapping_add(1);
    seed.set(s);
    let x = s
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    (x >> 33) as f32 / (u32::MAX as f32)
}

/// 26 条缓动曲线（`Easing` 枚举 25 条 + `Spring`），与 compose-rs `EASINGS` 同表。
const EASINGS: [(&str, u8); 26] = [
    ("Linear", 0),
    ("EaseInQuad", 1),
    ("EaseOutQuad", 2),
    ("EaseInOutQuad", 3),
    ("EaseInCubic", 4),
    ("EaseOutCubic", 5),
    ("EaseInOutCubic", 6),
    ("EaseInQuart", 7),
    ("EaseOutQuart", 8),
    ("EaseInOutQuart", 9),
    ("EaseInQuint", 10),
    ("EaseOutQuint", 11),
    ("EaseInOutQuint", 12),
    ("EaseInSine", 13),
    ("EaseOutSine", 14),
    ("EaseInOutSine", 15),
    ("EaseInExpo", 16),
    ("EaseOutExpo", 17),
    ("EaseInOutExpo", 18),
    ("EaseInCirc", 19),
    ("EaseOutCirc", 20),
    ("EaseInOutCirc", 21),
    ("EaseInBack", 22),
    ("EaseOutBack", 23),
    ("EaseInOutBack", 24),
    ("Spring", 25),
];

/// 26 条缓动曲线实现（compose-rs `easing` 同源移植）。
fn easing(kind: u8, t: f32) -> f32 {
    match kind {
        0 => t,
        1 => t * t,
        2 => t * (2.0 - t),
        3 => {
            if t < 0.5 {
                2.0 * t * t
            } else {
                -1.0 + (4.0 - 2.0 * t) * t
            }
        }
        4 => t * t * t,
        5 => {
            let t = t - 1.0;
            t * t * t + 1.0
        }
        6 => {
            if t < 0.5 {
                4.0 * t * t * t
            } else {
                let t = t - 1.0;
                4.0 * t * t * t + 1.0
            }
        }
        7 => t * t * t * t,
        8 => {
            let t = t - 1.0;
            1.0 - t * t * t * t
        }
        9 => {
            if t < 0.5 {
                8.0 * t * t * t * t
            } else {
                let t = t - 1.0;
                1.0 - 8.0 * t * t * t * t
            }
        }
        10 => t * t * t * t * t,
        11 => {
            let t = t - 1.0;
            1.0 + t * t * t * t * t
        }
        12 => {
            if t < 0.5 {
                16.0 * t * t * t * t * t
            } else {
                let t = t - 1.0;
                1.0 + 16.0 * t * t * t * t * t
            }
        }
        13 => 1.0 - (t * std::f32::consts::FRAC_PI_2).cos(),
        14 => (t * std::f32::consts::FRAC_PI_2).sin(),
        15 => 0.5 * (1.0 - (std::f32::consts::PI * t).cos()),
        16 => {
            if t == 0.0 {
                0.0
            } else {
                2.0f32.powf(10.0 * (t - 1.0))
            }
        }
        17 => {
            if (t - 1.0).abs() < f32::EPSILON {
                1.0
            } else {
                1.0 - 2.0f32.powf(-10.0 * t)
            }
        }
        18 => {
            if t == 0.0 {
                return 0.0;
            }
            if (t - 1.0).abs() < f32::EPSILON {
                return 1.0;
            }
            if t < 0.5 {
                0.5 * 2.0f32.powf(20.0 * t - 10.0)
            } else {
                1.0 - 0.5 * 2.0f32.powf(-20.0 * t + 10.0)
            }
        }
        19 => 1.0 - (1.0 - t * t).sqrt(),
        20 => (1.0 - (t - 1.0) * (t - 1.0)).sqrt(),
        21 => {
            if t < 0.5 {
                0.5 * (1.0 - (1.0 - 4.0 * t * t).sqrt())
            } else {
                0.5 * ((1.0 - (-2.0 * t + 2.0).powi(2)).sqrt() + 1.0)
            }
        }
        22 => {
            let c1 = 1.70158;
            let c3 = c1 + 1.0;
            c3 * t * t * t - c1 * t * t
        }
        23 => {
            let c1 = 1.70158;
            let c3 = c1 + 1.0;
            let t = t - 1.0;
            1.0 + c3 * t * t * t + c1 * t * t
        }
        24 => {
            let c1 = 1.70158;
            let c2 = c1 * 1.525;
            if t < 0.5 {
                0.5 * ((2.0 * t).powi(2) * ((c2 + 1.0) * 2.0 * t - c2))
            } else {
                let t = t - 1.0;
                0.5 * ((2.0 * t).powi(2) * ((c2 + 1.0) * 2.0 * t + c2) + 2.0)
            }
        }
        _ => {
            // Spring：过冲后回弹
            let c4 = std::f32::consts::PI / 3.0;
            if t == 0.0 {
                return 0.0;
            }
            if (t - 1.0).abs() < f32::EPSILON {
                return 1.0;
            }
            2.0f32.powf(-10.0 * t) * ((t * 10.0 - 0.75) * c4).sin() + 1.0
        }
    }
}

/// `Interval::map`：全局进度 → 区间内局部缓动进度（compose-rs 同源）。
fn intervalMap(t: f32, begin: f32, end: f32, kind: u8) -> f32 {
    if t <= begin {
        return 0.0;
    }
    if t >= end {
        return 1.0;
    }
    let local = ((t - begin) / (end - begin)).clamp(0.0, 1.0);
    easing(kind, local)
}

/// `TweenSequence::value_at`：多阶段等权路径插值（compose-rs 同源）。
fn sequenceValue(t: f32, segs: &[(f32, f32, u8)]) -> f32 {
    let n = segs.len();
    if n == 0 {
        return 0.0;
    }
    let mut acc = 0.0;
    for &(from, to, kind) in segs.iter() {
        let end = acc + 1.0 / n as f32;
        if t <= end {
            let local = ((t - acc) / (end - acc)).clamp(0.0, 1.0);
            return from + (to - from) * easing(kind, local);
        }
        acc = end;
    }
    segs.last().map(|&(_, to, _)| to).unwrap_or(0.0)
}

/// 多阶段颜色插值：每段 `lerp3`（compose-rs `sequence_color` 同源）。
fn sequenceColor(t: f32, segs: &[([f32; 3], [f32; 3])]) -> Color {
    let n = segs.len();
    if n == 0 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let mut acc = 0.0;
    for &(from, to) in segs.iter() {
        let end = acc + 1.0 / n as f32;
        if t <= end {
            let local = ((t - acc) / (end - acc)).clamp(0.0, 1.0);
            return lerp3(from, to, local);
        }
        acc = end;
    }
    lerp3(segs[0].0, segs[0].1, 0.0)
}

/// 简易动画控制器（compose-rs `AnimCtrl` 同源移植）。
///
/// progress 0→1，支持循环 / 暂停 / 恢复 / 重置；时间源用 `Instant`。
#[derive(Clone, Copy)]
struct AnimCtrl {
    /// 起始时刻（`None` = 未开始 / 已重置）
    start: MutableState<Option<Instant>>,
    /// 暂停累计时长（秒）
    pausedTotal: MutableState<f32>,
    /// 暂停起始时刻（`Some` = 处于暂停）
    pausedAt: MutableState<Option<Instant>>,
    /// 初速度（fling 用）
    velocity: MutableState<f32>,
    /// 单轮时长（秒）
    duration: f32,
    /// 是否循环播放
    looping: bool,
}

impl AnimCtrl {
    /// `autostart` = true 时组合即开始播放（循环演示无需点按钮就动起来）。
    fn new(duration: f32, looping: bool, autostart: bool) -> Self {
        Self {
            start: remember(move || mutableStateOf(autostart.then(Instant::now))),
            pausedTotal: remember(|| mutableStateOf(0.0_f32)),
            pausedAt: remember(|| mutableStateOf(None)),
            velocity: remember(|| mutableStateOf(0.0_f32)),
            duration,
            looping,
        }
    }

    /// 从头开始播放。
    fn start(&self) {
        self.start.set(Some(Instant::now()));
        self.pausedTotal.set(0.0);
        self.pausedAt.set(None);
    }

    /// 以给定初速度重新发射（fling）。
    fn launch(&self, velocity: f32) {
        self.velocity.set(velocity);
        self.start();
    }

    /// 当前初速度（fling 用）。
    fn velocity(&self) -> f32 {
        self.velocity.get()
    }

    /// 已播放时长（秒，已扣除暂停）。
    fn elapsed(&self) -> f32 {
        let Some(t0) = self.start.get() else {
            return 0.0;
        };
        let mut e = t0.elapsed().as_secs_f32() - self.pausedTotal.get();
        if let Some(p) = self.pausedAt.get() {
            e -= p.elapsed().as_secs_f32();
        }
        e.max(0.0)
    }

    /// 归一化进度 0..1（循环时取小数部分）。
    fn progress(&self) -> f32 {
        if self.duration <= 0.0 {
            return 1.0;
        }
        let t = self.elapsed() / self.duration;
        if self.looping {
            t.fract()
        } else {
            t.min(1.0)
        }
    }

    /// 是否仍在推进（决定是否继续请求帧）。
    fn active(&self) -> bool {
        if self.start.get().is_none() || self.pausedAt.get().is_some() {
            return false;
        }
        self.looping || self.elapsed() < self.duration
    }
}

/// 组合期裁剪画布区，返回后须配对 `restoreClip`。
struct CanvasClip(f32, f32, f32, f32);

impl CanvasClip {
    fn begin(x: f32, y: f32, w: f32, h: f32) -> Self {
        currentComposer().clipRect(x, y, w, h);
        Self(x, y, w, h)
    }
}

impl Drop for CanvasClip {
    fn drop(&mut self) {
        currentComposer().restoreClip();
    }
}

/// 演示卡片统一布局：画布区 + 标题由 groupBox 承载 + 底部一行按钮。
/// 返回画布矩形 `(cx, cyTop, cw, ch)`（与 compose-rs anim_card 的 Canvas 等价）。
fn demoCanvas(x: f32, y: f32, w: f32, cardH: f32) -> (f32, f32, f32, f32) {
    (x + 16.0, y + 42.0, w - 32.0, cardH - 96.0)
}

fn demoButton(label: &str, x: f32, y: f32, action: impl Fn() + 'static) {
    FilledButton(
        x,
        y,
        160.0,
        30.0,
        tr(label),
        true,
        pointerInteraction(false, false),
        Modifier::new().click(action),
    );
}

// ══════════════════════════ 帧驱动 ══════════════════════════

/// 帧驱动辅助：`run` 为 true 期间持续请求续帧，并把经过时间写入 `tick`。
///
/// 关键：`tick` 必须被卡片读取（重组依赖），否则帧回调写了没人读的状态，
/// 页面不会重组、画面静止。`stopAfter` 到时自动 `run.set(false)` 停驱。
#[composable]
fn useFrameTicker(
    run: MutableState<bool>,
    tick: MutableState<f32>,
    start: MutableState<Option<Instant>>,
    stopAfter: Option<f32>,
    autoRestart: bool,
) {
    // 目标 90fps（随显示器刷新率对齐）：帧率不妥协，靠「每演示独立 restart group」降每帧重组成本。
    disposableEffect(&[1], move || {
        requestAnimFrameAfter(frameInterval());
        let handle = onAnimationFrame(move |_now| {
            if run.get() {
                let elapsed = start.get().map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
                if let Some(limit) = stopAfter {
                    if elapsed >= limit {
                        if autoRestart {
                            // 自动循环：重置起点继续播放，页面全程保持动起来。
                            start.set(Some(Instant::now()));
                            tick.set(0.0);
                            requestAnimFrameAfter(frameInterval());
                        } else {
                            run.set(false);
                        }
                        return;
                    }
                }
                tick.set(elapsed);
                requestAnimFrameAfter(frameInterval());
            }
        });
        Box::new(move || handle.cancel())
    });
}

type BallState = (f32, f32, f32, [f32; 3]);

/// 把当前插值落为新起点并随机新目标（demo4 的点击与自动续播共用）。
fn randomizeBall(
    cur: MutableState<BallState>,
    tgt: MutableState<BallState>,
    t0: MutableState<Option<Instant>>,
    seed: MutableState<u64>,
) {
    let elapsed = t0.get().map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.6);
    let progress = easeInOutCubic((elapsed / 0.5).min(1.0));
    let (cfx, ccy, ccs, ccc) = cur.get();
    let (nfx, ncy, ncs, ncc) = tgt.get();
    cur.set((
        cfx + (nfx - cfx) * progress,
        ccy + (ncy - ccy) * progress,
        ccs + (ncs - ccs) * progress,
        [
            ccc[0] + (ncc[0] - ccc[0]) * progress,
            ccc[1] + (ncc[1] - ccc[1]) * progress,
            ccc[2] + (ncc[2] - ccc[2]) * progress,
        ],
    ));
    tgt.set((
        0.05 + nextRand(&seed) * 0.9,
        15.0 + nextRand(&seed) * 35.0,
        10.0 + nextRand(&seed) * 14.0,
        [
            0.15 + nextRand(&seed) * 0.85,
            0.15 + nextRand(&seed) * 0.85,
            0.15 + nextRand(&seed) * 0.85,
        ],
    ));
    t0.set(Some(Instant::now()));
}

/// demo4 专用：0.7s 缓动完成后自动随机新目标，全程保持动起来。
#[composable]
fn useImplicitTicker(
    t0: MutableState<Option<Instant>>,
    tick: MutableState<f32>,
    cur: MutableState<BallState>,
    tgt: MutableState<BallState>,
    seed: MutableState<u64>,
) {
    disposableEffect(&[1], move || {
        requestAnimFrameAfter(frameInterval());
        let handle = onAnimationFrame(move |_now| {
            let elapsed = t0.get().map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.6);
            if elapsed >= 0.7 {
                randomizeBall(cur, tgt, t0, seed);
            }
            tick.set(t0.get().map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0));
            requestAnimFrameAfter(frameInterval());
        });
        Box::new(move || handle.cancel())
    });
}

/// demo5 专用：惯性停止后自动换挡重抛（0.5 / 1.5 / 3.0 轮换），全程动起来。
#[composable]
fn useFlingTicker(ctrl: AnimCtrl, tick: MutableState<f32>) {
    disposableEffect(&[1], move || {
        requestAnimFrameAfter(frameInterval());
        let handle = onAnimationFrame(move |_| {
            if !ctrl.active() {
                const SPEEDS: [f32; 3] = [0.5, 1.5, 3.0];
                let v = SPEEDS[(tick.get() as usize) % SPEEDS.len()];
                ctrl.launch(v);
            }
            tick.set(tick.get() + 1.0);
            requestAnimFrameAfter(frameInterval());
        });
        Box::new(move || handle.cancel())
    });
}

/// demo8 专用：一轮播完停 `pauseSecs` 后自动重放，全程动起来。
#[composable]
fn useRelaunchTicker(ctrl: AnimCtrl, tick: MutableState<f32>, pauseSecs: f32) {
    disposableEffect(&[1], move || {
        requestAnimFrameAfter(frameInterval());
        let handle = onAnimationFrame(move |_| {
            if ctrl.elapsed() >= ctrl.duration + pauseSecs {
                ctrl.start();
            }
            tick.set(tick.get() + 1.0);
            requestAnimFrameAfter(frameInterval());
        });
        Box::new(move || handle.cancel())
    });
}

/// `AnimCtrl` 版帧驱动：控制器仍在推进时每帧写 `tick` 触发重组并请求续帧；
/// 停止后停驱（点击按钮重新 `start` / `launch` 时需补一次 kick）。
#[composable]
fn useCtrlTicker(ctrl: AnimCtrl, tick: MutableState<f32>) {
    // 目标 90fps（随显示器刷新率对齐）。
    disposableEffect(&[1], move || {
        requestAnimFrameAfter(frameInterval());
        let handle = onAnimationFrame(move |_now| {
            if ctrl.active() {
                tick.set(tick.get() + 1.0);
                requestAnimFrameAfter(frameInterval());
            }
        });
        Box::new(move || handle.cancel())
    });
}

// ══════════════════════════ 页面 ══════════════════════════

/// 卡片高度常量（页面排版游标用；卡片本体在各 `anim*` 组合函数内）。
const TWEEN_CARD_H: f32 = 186.0;
const SPRING_CARD_H: f32 = 196.0;
const CURVES_CARD_H: f32 = 206.0;
const VALUE_CARD_H: f32 = 176.0;
const FLING_CARD_H: f32 = 156.0;
const SEQUENCE_CARD_H: f32 = 176.0;
const STAGGERED_CARD_H: f32 = 176.0;
const PRESETS_CARD_H: f32 = 206.0;
const EASING_CARD_H: f32 = 12.0 * 26.0 + 20.0 + 96.0;

#[composable]
pub(crate) fn page_animation(_env: &PageEnv, rect: DockRect) {
    let (x, y0, w, _h) = rect;
    const CARD_GAP: f32 = 16.0;
    // 每个演示是独立 restart group：动画中的卡每帧重算，静止的卡走缓存重放，
    // 这是 90fps 下控制 CPU 的关键（tick 只标脏读它的那张卡）。
    let mut y = y0;
    animTween(x, y, w);
    y += TWEEN_CARD_H + CARD_GAP;

    animSpring(x, y, w);
    y += SPRING_CARD_H + CARD_GAP;

    animCurves(x, y, w);
    y += CURVES_CARD_H + CARD_GAP;

    animValue(x, y, w);
    y += VALUE_CARD_H + CARD_GAP;

    animFling(x, y, w);
    y += FLING_CARD_H + CARD_GAP;

    animSequence(x, y, w);
    y += SEQUENCE_CARD_H + CARD_GAP;

    animStaggered(x, y, w);
    y += STAGGERED_CARD_H + CARD_GAP;

    animPresets(x, y, w);
    y += PRESETS_CARD_H + CARD_GAP;

    animEasing(x, y, w);

}

/// ── 1 · Tween ──
#[composable]
fn animTween(x: f32, y: f32, w: f32) {
    let scheme = currentColorScheme();
     // 画布 90 + 卡片装饰 96
    let t0 = remember(|| mutableStateOf(Some(Instant::now())));
    let run = remember(|| mutableStateOf(true));
    let tick = remember(|| mutableStateOf(0.0_f32));
    useFrameTicker(run, tick, t0, None, false);
    let caption = tr("1 · Tween — one controller drives position + color + size");
    groupBox(x, y, w, TWEEN_CARD_H, &caption);
    let (cx, cy, cw, ch) = demoCanvas(x, y, w, TWEEN_CARD_H);
    let e = tick.get();

    let t = easeInOutCubic((e % 2.5) / 2.5);
    let _clip = CanvasClip::begin(cx, cy, cw, ch);
    let bx = cx + 20.0 + t * (cw - 40.0);
    let col = lerp3([0.25, 0.55, 1.0], [1.0, 0.35, 0.2], t);
    let r = 10.0 + 14.0 * t;
    for i in (1..=3).rev() {
        let gt = (t - i as f32 * 0.04).max(0.0);
        let gx = cx + 20.0 + gt * (cw - 40.0);
        let gr = r * (1.0 - i as f32 * 0.15);
        fillCircle(gx, cy + ch / 2.0, gr, [col[0], col[1], col[2], 0.12 - i as f32 * 0.03]);
    }
    animBall(bx, cy + ch / 2.0, r, col);
    fillRect(cx + 10.0, cy + ch - 6.0, cw - 20.0, 3.0, [0.0, 0.0, 0.0, 0.06]);
    fillRect(cx + 10.0, cy + ch - 6.0, (cw - 20.0) * t, 3.0, col);
    drop(_clip);
    demoButton("Start Tween", x + 16.0, y + TWEEN_CARD_H - 44.0, move || {
        t0.set(Some(Instant::now()));
        run.set(true);
        requestAnimFrameAfter(frameInterval());
    });
}

/// ── 2 · Spring ──
#[composable]
fn animSpring(x: f32, y: f32, w: f32) {
    let scheme = currentColorScheme();
    
    let t0 = remember(|| mutableStateOf(None));
    let run = remember(|| mutableStateOf(false));
    let tick = remember(|| mutableStateOf(0.0_f32));
    useFrameTicker(run, tick, t0, Some(6.0), true);
    let caption = tr("2 · SpringSimulation — underdamped / critical / overdamped");
    groupBox(x, y, w, SPRING_CARD_H, &caption);
    let (cx, cy, cw, ch) = demoCanvas(x, y, w, SPRING_CARD_H);
    let _ = tick.get();
    let e = t0.get().map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
    let _clip = CanvasClip::begin(cx, cy, cw, ch);
    let x0 = cx + 24.0;
    let x1 = cx + cw - 90.0;
    let springs: [(&str, f32, [f32; 3], f32); 3] = [
        ("Under", 22.0, [0.2, 0.75, 0.35], 6.0),
        ("Critical", 48.0, [0.25, 0.55, 1.0], 22.0),
        ("Over", 74.0, [0.95, 0.55, 0.15], 55.0),
    ];
    for (label, ry, rgb, damping) in springs {
        fillRect(x0, cy + ry - 0.5, x1 - x0, 1.0, [0.0, 0.0, 0.0, 0.05]);
        let val = springValue(e, 120.0, damping);
        animBall(x0 + val * (x1 - x0), cy + ry, 7.0, lerp3(rgb, rgb, 0.0));
        drawText(label, x1 + 8.0, cy + ry + 4.0, 10.0, scheme.onSurfaceVariant);
    }
    drop(_clip);
    demoButton("Release Spring", x + 16.0, y + SPRING_CARD_H - 44.0, move || {
        t0.set(Some(Instant::now()));
        run.set(true);
        requestAnimFrameAfter(frameInterval());
    });
}

/// ── 3 · Curves ──
#[composable]
fn animCurves(x: f32, y: f32, w: f32) {
    let scheme = currentColorScheme();
    
    let t0 = remember(|| mutableStateOf(Some(Instant::now())));
    let run = remember(|| mutableStateOf(true));
    let tick = remember(|| mutableStateOf(0.0_f32));
    useFrameTicker(run, tick, t0, None, false);
    let caption = tr("3 · CurvedAnimation — same controller, four different curves");
    groupBox(x, y, w, CURVES_CARD_H, &caption);
    let (cx, cy, cw, ch) = demoCanvas(x, y, w, CURVES_CARD_H);
    let e = tick.get();
    let t = (e % 2.0) / 2.0;
    let _clip = CanvasClip::begin(cx, cy, cw, ch);
    let rowH = (ch - 10.0) / 4.0;
    let x0 = cx + 16.0;
    let x1 = cx + cw - 100.0;
    let curves: [(&str, [f32; 3], u8); 4] = [
        ("Linear", [0.6, 0.6, 0.6], 0),
        ("EaseIn", [0.9, 0.3, 0.3], 1),
        ("EaseOut", [0.3, 0.6, 0.9], 2),
        ("EaseInOutBack", [0.85, 0.4, 0.9], 3),
    ];
    for (i, (label, rgb, kind)) in curves.into_iter().enumerate() {
        let ry = cy + 12.0 + rowH * i as f32 + rowH / 2.0;
        let prog = match kind {
            1 => t * t * t,
            2 => 1.0 - (1.0 - t).powi(3),
            3 => easeInOutBack(t),
            _ => t,
        };
        let bx = x0 + prog * (x1 - x0);
        fillRect(x0, ry - 0.5, x1 - x0, 1.0, [0.0, 0.0, 0.0, 0.04]);
        animBall(bx, ry, 7.0, lerp3(rgb, rgb, 0.0));
        drawText(label, x1 + 8.0, ry + 4.0, 10.0, scheme.onSurfaceVariant);
    }
    drop(_clip);
    demoButton("Start Curves", x + 16.0, y + CURVES_CARD_H - 44.0, move || {
        t0.set(Some(Instant::now()));
        run.set(true);
        requestAnimFrameAfter(frameInterval());
    });
}

/// ── 4 · Value ──
#[composable]
fn animValue(x: f32, y: f32, w: f32) {
    let scheme = currentColorScheme();
    
    type BallState = (f32, f32, f32, [f32; 3]);
    let cur = remember(|| mutableStateOf((0.2_f32, 30.0_f32, 12.0_f32, [0.2, 0.6, 1.0])));
    let tgt = remember(|| mutableStateOf((0.2_f32, 30.0_f32, 12.0_f32, [0.2, 0.6, 1.0])));
    let t0 = remember(|| mutableStateOf(None));
    let tick = remember(|| mutableStateOf(0.0_f32));
    let seed = remember(|| mutableStateOf(1_u64));
    useImplicitTicker(t0, tick, cur, tgt, seed);
    let caption = tr("4 · AnimatedValue — implicit animation (click to randomize)");
    groupBox(x, y, w, VALUE_CARD_H, &caption);
    let (cx, cy, cw, ch) = demoCanvas(x, y, w, VALUE_CARD_H);
    let _ = tick.get();
    let (fx, ballCy, cs, cc) = cur.get();
    let (tfx, ty, ts, tc) = tgt.get();
    let e = t0.get().map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.6);
    let te = easeInOutCubic((e / 0.5).min(1.0));
    let _clip = CanvasClip::begin(cx, cy, cw, ch);
    let bx = cx + 20.0 + (fx + (tfx - fx) * te) * (cw - 40.0);
    let by = cy + (ballCy + (ty - ballCy) * te).min(ch - 20.0);
    let r = cs + (ts - cs) * te;
    let col = lerp3(cc, tc, te);
    fillRect(bx, cy + 4.0, 1.0, ch - 8.0, [0.0, 0.0, 0.0, 0.08]);
    fillRect(cx + 10.0, by, cw - 20.0, 1.0, [0.0, 0.0, 0.0, 0.08]);
    animBall(bx, by, r, col);
    drop(_clip);
    demoButton("Randomize Target", x + 16.0, y + VALUE_CARD_H - 44.0, move || {
        // 中途点击：把当前插值落为新起点，动画从当前位置续跑（对齐 compose-rs）。
        randomizeBall(cur, tgt, t0, seed);
        requestAnimFrameAfter(frameInterval());
    });
}

/// ── 5 · Fling ──
#[composable]
fn animFling(x: f32, y: f32, w: f32) {
    let scheme = currentColorScheme();
    
    let ctrl = AnimCtrl::new(3.0, false, false);
    let tick = remember(|| mutableStateOf(0.0_f32));
    useCtrlTicker(ctrl, tick);
    let caption = tr("5 · Animation::fling — inertial motion");
    groupBox(x, y, w, FLING_CARD_H, &caption);
    let (cx, cy, cw, ch) = demoCanvas(x, y, w, FLING_CARD_H);
    let _ = tick.get();
    let elapsed = ctrl.elapsed();
    let vel = ctrl.velocity();
    let _clip = CanvasClip::begin(cx, cy, cw, ch);
    let trackY = cy + ch / 2.0;
    fillRRect(cx + 15.0, trackY - 2.0, cw - 30.0, 4.0, 2.0, [0.0, 0.0, 0.0, 0.06]);
    // 摩擦衰减：位移 = v·(1−e^(−friction·t)) / friction
    let friction = 1.8_f32;
    let decay = (-friction * elapsed).exp();
    let displacement = vel * (1.0 - decay) / friction;
    let lo = cx + 15.0;
    let hi = (cx + cw - 15.0).max(lo);
    let pos = (cx + 20.0 + displacement * cw * 0.3).clamp(lo, hi);
    animBall(pos, trackY, 10.0, [0.55, 0.3, 0.9, 1.0]);
    drop(_clip);
    demoButton("Slow Fling", x + 16.0, y + FLING_CARD_H - 44.0, move || {
        ctrl.launch(0.5);
        requestAnimFrameAfter(frameInterval());
    });
    demoButton("Medium Fling", x + 186.0, y + FLING_CARD_H - 44.0, move || {
        ctrl.launch(1.5);
        requestAnimFrameAfter(frameInterval());
    });
    demoButton("Fast Fling", x + 356.0, y + FLING_CARD_H - 44.0, move || {
        ctrl.launch(3.0);
        requestAnimFrameAfter(frameInterval());
    });
}

/// ── 6 · Sequence ──
#[composable]
fn animSequence(x: f32, y: f32, w: f32) {
    let scheme = currentColorScheme();
    
    let ctrl = AnimCtrl::new(3.0, true, true);
    let tick = remember(|| mutableStateOf(0.0_f32));
    useCtrlTicker(ctrl, tick);
    let caption = tr("6 · TweenSequence — multi-stage path (right→down←left↑up)");
    groupBox(x, y, w, SEQUENCE_CARD_H, &caption);
    let (cx, cy, cw, ch) = demoCanvas(x, y, w, SEQUENCE_CARD_H);
    let _ = tick.get();
    let t = ctrl.progress();
    let segsX: [(f32, f32, u8); 4] = [
        (40.0, 260.0, 5),
        (260.0, 260.0, 0),
        (260.0, 40.0, 5),
        (40.0, 40.0, 0),
    ];
    let segsY: [(f32, f32, u8); 4] = [
        (20.0, 20.0, 0),
        (20.0, 55.0, 5),
        (55.0, 55.0, 0),
        (55.0, 20.0, 5),
    ];
    let cols: [([f32; 3], [f32; 3]); 4] = [
        ([0.25, 0.55, 1.0], [0.2, 0.8, 0.4]),
        ([0.2, 0.8, 0.4], [1.0, 0.6, 0.1]),
        ([1.0, 0.6, 0.1], [0.7, 0.3, 0.9]),
        ([0.7, 0.3, 0.9], [0.25, 0.55, 1.0]),
    ];
    let bx = sequenceValue(t, &segsX);
    let by = sequenceValue(t, &segsY);
    let col = sequenceColor(t, &cols);
    let seg = ((t * 4.0) as i32).clamp(0, 3) as usize;
    let labels = [tr("Move Right"), tr("Move Down"), tr("Move Left"), tr("Move Up")];
    let _clip = CanvasClip::begin(cx, cy, cw, ch);
    fillRect(cx + 39.0, cy + 19.0, 222.0, 37.0, [0.0, 0.0, 0.0, 0.06]);
    fillCircle(cx + bx, cy + by, 14.0, [col[0], col[1], col[2], 0.15]);
    animBall(cx + bx, cy + by, 9.0, col);
    drawText(labels[seg].as_str(), cx + cw - 100.0, cy + ch / 2.0 + 4.0, 10.0, scheme.onSurfaceVariant);
    fillRRect(cx + 10.0, cy + ch - 6.0, cw - 20.0, 3.0, 1.5, [0.0, 0.0, 0.0, 0.06]);
    fillRRect(cx + 10.0, cy + ch - 6.0, (cw - 20.0) * t, 3.0, 1.5, col);
    drop(_clip);
    demoButton("Start Sequence", x + 16.0, y + SEQUENCE_CARD_H - 44.0, move || {
        ctrl.start();
        requestAnimFrameAfter(frameInterval());
    });
}

/// ── 7 · Staggered ──
#[composable]
fn animStaggered(x: f32, y: f32, w: f32) {
    let scheme = currentColorScheme();
    
    let ctrl = AnimCtrl::new(2.5, true, true);
    let tick = remember(|| mutableStateOf(0.0_f32));
    useCtrlTicker(ctrl, tick);
    let caption = tr("7 · Interval + ReverseAnimation — staggered properties from one controller");
    groupBox(x, y, w, STAGGERED_CARD_H, &caption);
    let (cx, cy, cw, ch) = demoCanvas(x, y, w, STAGGERED_CARD_H);
    let _ = tick.get();
    let raw = ctrl.progress();
    let opacity = intervalMap(raw, 0.0, 0.3, 5);
    let scale = 0.5 + 0.5 * intervalMap(raw, 0.2, 0.7, 24);
    let slide = intervalMap(raw, 0.5, 1.0, 6);
    // ReverseAnimation：进度反转 1.0 → 0.0
    let rev = 1.0 - raw;
    let _clip = CanvasClip::begin(cx, cy, cw, ch);
    let x0Bar = cx + 30.0;
    let x1Bar = cx + cw - 80.0;
    let span = x1Bar - x0Bar;
    let intervals: [(f32, f32, [f32; 3], &str); 3] = [
        (0.0, 0.3, [0.2, 0.7, 0.4], "Opacity"),
        (0.2, 0.7, [0.9, 0.4, 0.2], "Scale"),
        (0.5, 1.0, [0.3, 0.5, 0.95], "Slide"),
    ];
    for (i, (begin, end, col, label)) in intervals.into_iter().enumerate() {
        let barY = cy + 8.0 + 14.0 * i as f32;
        fillRRect(x0Bar, barY, span, 6.0, 3.0, [0.0, 0.0, 0.0, 0.04]);
        fillRRect(x0Bar + begin * span, barY, (end - begin) * span, 6.0, 3.0, [col[0], col[1], col[2], 0.3]);
        fillCircle(x0Bar + raw * span, barY + 3.0, 4.0, [col[0], col[1], col[2], 1.0]);
        drawText(label, x1Bar + 6.0, barY + 5.0, 9.0, scheme.onSurfaceVariant);
    }
    let ballY = cy + ch - 18.0;
    let slideX = cx + 30.0 + 200.0 * slide;
    fillCircle(slideX, ballY, 12.0 * scale, [0.25, 0.55, 1.0, opacity * 0.2]);
    fillCircle(slideX, ballY, 8.0 * scale, [0.25, 0.55, 1.0, opacity]);
    drawText(&format!("{:.1}", rev), cx + cw - 60.0, ballY + 4.0, 11.0, scheme.onSurfaceVariant);
    drop(_clip);
    demoButton("Start Staggered", x + 16.0, y + STAGGERED_CARD_H - 44.0, move || {
        ctrl.start();
        requestAnimFrameAfter(frameInterval());
    });
}

/// ── 8 · Presets ──
#[composable]
fn animPresets(x: f32, y: f32, w: f32) {
    let scheme = currentColorScheme();
    
    // (名称, 刚度 k, 阻尼 c, 颜色) —— 质量均为 1（`SpringPreset`）
    const PRESETS: [(&str, f32, f32, [f32; 3]); 5] = [
        ("Default", 100.0, 10.0, [0.25, 0.55, 1.0]),
        ("Stiff", 180.0, 26.0, [0.9, 0.35, 0.2]),
        ("Bouncy", 120.0, 8.0, [0.85, 0.4, 0.9]),
        ("Smooth", 150.0, 24.5, [0.2, 0.75, 0.4]),
        ("Gentle", 80.0, 14.0, [1.0, 0.65, 0.1]),
    ];
    let ctrl = AnimCtrl::new(4.0, false, false);
    let tick = remember(|| mutableStateOf(0.0_f32));
    useRelaunchTicker(ctrl, tick, 0.8);
    let caption = tr("8 · Spring Presets — Default / Stiff / Bouncy / Smooth / Gentle");
    groupBox(x, y, w, PRESETS_CARD_H, &caption);
    let (cx, cy, cw, ch) = demoCanvas(x, y, w, PRESETS_CARD_H);
    let _ = tick.get();
    let elapsed = ctrl.elapsed();
    let running = elapsed < 4.0;
    let _clip = CanvasClip::begin(cx, cy, cw, ch);
    let x0 = cx + 24.0;
    let x1 = cx + cw - 90.0;
    let rowH = (ch - 10.0) / PRESETS.len() as f32;
    for (i, (name, k, damp, rgb)) in PRESETS.into_iter().enumerate() {
        let ry = cy + 12.0 + rowH * i as f32 + rowH / 2.0;
        let val = if running { springValue(elapsed, k, damp) } else { 0.0 };
        let bx = x0 + val * (x1 - x0);
        fillRect(x0, ry - 0.5, x1 - x0, 1.0, [0.0, 0.0, 0.0, 0.04]);
        animBall(bx, ry, 6.0, [rgb[0], rgb[1], rgb[2], 1.0]);
        drawText(name, x1 + 8.0, ry + 4.0, 10.0, scheme.onSurfaceVariant);
    }
    drop(_clip);
    demoButton("Release Springs", x + 16.0, y + PRESETS_CARD_H - 44.0, move || {
        ctrl.start();
        requestAnimFrameAfter(frameInterval());
    });
}

/// ── 9 · Easing ──
#[composable]
fn animEasing(x: f32, y: f32, w: f32) {
    let scheme = currentColorScheme();
    let ctrl = AnimCtrl::new(3.0, true, true);
    let tick = remember(|| mutableStateOf(0.0_f32));
    useCtrlTicker(ctrl, tick);
    let caption = tr("9 · Easing Showcase — all 25 easing curves");
    
    groupBox(x, y, w, EASING_CARD_H, &caption);
    let (cx, cy, cw, ch) = demoCanvas(x, y, w, EASING_CARD_H);
    let _ = tick.get();
    let raw = ctrl.progress();
    let _clip = CanvasClip::begin(cx, cy, cw, ch);
    let x0 = cx + 16.0;
    let x1 = cx + cw - 130.0;
    for (i, (label, kind)) in EASINGS.into_iter().enumerate() {
        let ry = cy + 10.0 + 12.0 * i as f32 + 6.0;
        fillRect(x0, ry - 0.5, x1 - x0, 1.0, [0.0, 0.0, 0.0, 0.03]);
        drawText(label, x1 + 6.0, ry + 3.0, 8.0, scheme.onSurfaceVariant);
        let prog = easing(kind, raw);
        fillCircle(x0 + prog * (x1 - x0), ry, 3.5, [0.3, 0.6, 0.9, 1.0]);
    }
    drop(_clip);
    demoButton("Start Easing", x + 16.0, y + EASING_CARD_H - 44.0, move || {
        ctrl.start();
        requestAnimFrameAfter(frameInterval());
    });
}

