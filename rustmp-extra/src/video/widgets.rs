//! 视频控件层：画面 / 控制条 / 播放器 / 自动隐藏叠放控件（对齐参考 widgets 层）。
//!
//! rustmp 的 UI 模型是绝对坐标参数式（对齐 `DockArea` / material3 `Surface`），
//! 交互经 `VideoUi` 会话的 `PointerRouter` 区域表分发，绘制直接 emit `DrawCmd`：
//!
//! - [`Video`]：画面（常驻帧回调 + `DrawCmd::Image` 跟帧）；
//! - [`VideoControls`]：传输控制条（播放/暂停、开头、±5s、进度条、静音、音量、时间）；
//! - [`VideoPlayer`]：画面 480×270 + 控制条 40 高（常显）；
//! - [`VideoControlsOverlay`]：半透明深底叠放样式（`VideoPlayerWidget` 内置件）；
//! - [`VideoPlayerWidget`]：画面 + 底部叠放控制条（自动隐藏 / 淡入淡出 / 自定义控件）。

use rustmp_ui::Modifier;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use rustmp_animation::driver::{
    onAnimationFrame, requestAnimFrameAfter, AnimationHandle,
};
use rustmp_animation::prelude::{
    animateFloatAsStateWith, tween, FAST_OUT_SLOW_IN_EASING,
};
use rustmp_foundation::{PointerRect, PointerRegion};
use rustmp_material3::estimateTextWidth;
use rustmp_runtime::effects::disposableEffect;
use rustmp_runtime::prelude::*;
use rustmp_runtime::runtime::{DrawCmd, Composer};

use super::controller::VideoPlayerController;
use super::ui::{
    rg, VideoUi, BTN_BACK5, BTN_END, BTN_FORWARD5, BTN_MUTE, BTN_REWIND, BTN_TOGGLE, BTN_VOL_DOWN,
    BTN_VOL_UP, RG_PROGRESS, RG_STAGE,
};

/// 控制条静止多久后自动隐藏（对齐参考 `STAGE_HIDE_DELAY_SECS` / rui `STAGE_HIDE_DELAY_S`）。
pub const STAGE_HIDE_DELAY_SECS: f32 = 2.0;
/// 控制条淡入淡出时长（对齐 AnimatedOpacity 的常见 200ms）。
pub const STAGE_FADE_SECS: f32 = 0.2;

/// 控制条内容高 / 叠放底高 / 播放器画面尺寸（对齐参考布局：画面上、控制条下）。
const CONTROLS_H: f32 = 40.0;
const OVERLAY_H: f32 = 44.0;
const PLAYER_W: f32 = 480.0;
const PLAYER_H: f32 = 270.0;
const TEXT_SIZE: f32 = 12.0;

/// 控制条画布底色（对齐参考 `Color::rgb(0.04, 0.05, 0.08)`）。
const COLOR_SURFACE: [f32; 4] = [0.04, 0.05, 0.08, 1.0];

/// 自定义播放控件构造器：收到「当前是否显示」，在播放器作用域里 emit 任意控件树
/// （对齐参考 `VideoControlsBuilder`）。传 `None` = 用 [`VideoControlsOverlay`]。
pub type VideoControlsBuilder = Rc<dyn Fn(bool)>;

/// 颜色加透明度。
fn withAlpha(c: [f32; 4], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], c[3] * a]
}

// ── 绘制原语（DrawCmd 只有 Rect/RRect/Text/Image；本地 trait 满足孤儿规则）──

trait DrawExt {
    fn fillRect(&self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]);
    fn fillRRect(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: [f32; 4]);
    fn drawText(&self, x: f32, y: f32, text: &str, size: f32, color: [f32; 4]);
}

impl DrawExt for Composer {
    fn fillRect(&self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.draw(DrawCmd::Rect { x, y, width: w, height: h, color });
    }

    fn fillRRect(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: [f32; 4]) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.draw(DrawCmd::RRect {
            x,
            y,
            width: w,
            height: h,
            radius: radius.min(w / 2.0).min(h / 2.0),
            color,
        });
    }

    fn drawText(&self, x: f32, y: f32, text: &str, size: f32, color: [f32; 4]) {
        if text.is_empty() {
            return;
        }
        self.draw(DrawCmd::Text { x, y, text: text.to_string(), size, color });
    }
}

// ── 画面 ────────────────────────────────────────────────────────────────────

/// 视频画面：常驻帧回调驱动控制器取帧，每趟组合 emit `DrawCmd::Image` 跟帧显示。
///
/// `(x, y, w, h)` 为画面矩形；当前帧按矩形拉伸铺满（对齐参考 Canvas 的 `b.image`）。
#[allow(non_snake_case)]
#[composable]
pub fn Video(modifier: Modifier, controller: VideoPlayerController) {
    let (x, y) = modifier.offsetValue();
    let w = modifier.fixedWidth().unwrap_or(0.0);
    let h = modifier.fixedHeight().unwrap_or(0.0);

    let _ = composer.addNode("video");
    videoFramePump(controller.clone());
    // 登记对 value 的依赖：帧回调 syncValue 写 value → 本组合随帧重跑 → 画面跟帧。
    let _ = composer.read(controller.valueState());
    composer.fillRect(x, y, w, h, COLOR_SURFACE);
    let slot = controller.frameSlot();
    if slot.id != 0 && slot.w > 0 && slot.h > 0 {
        composer.draw(DrawCmd::Image { x, y, width: w, height: h, image_id: slot.id });
    }
}

/// 注册**一个**持久帧驱动：只取帧，不在回调里续订。
///
/// 对齐 compose-rs `Video` 的 `remember { add_frame_driver } + on_dispose remove`：
/// 续帧由 `onFrame` → `requestAnimFrames` 表达，暂停后自然停止。
fn videoFramePump(controller: VideoPlayerController) {
    disposableEffect(&[0], move || {
        struct Pump {
            active: Cell<bool>,
            handle: RefCell<Option<AnimationHandle>>,
        }
        let st = Rc::new(Pump { active: Cell::new(true), handle: RefCell::new(None) });
        let s = st.clone();
        let c = controller.clone();
        let handle = onAnimationFrame(move |_now: i64| {
            if s.active.get() {
                let _ = c.onFrame();
            }
        });
        *st.handle.borrow_mut() = Some(handle);
        // 页面首次组合时控制器可能已经在播放：立刻泵一次，onFrame 会续帧。
        let _ = controller.onFrame();
        let st2 = st.clone();
        Box::new(move || {
            st2.active.set(false);
            if let Some(h) = st2.handle.borrow_mut().take() {
                h.cancel();
            }
        }) as Box<dyn FnOnce()>
    });
}

// ── 控制条 ──────────────────────────────────────────────────────────────────

/// 控制条图标按钮：圆角底 + 文本符号，悬停高亮（对齐参考 TextButton 的语义位）。
fn iconButton(
    ui: &VideoUi,
    c: &mut Composer,
    action: u64,
    rect: (f32, f32, f32, f32),
    label: &str,
    alpha: f32,
) {
    let (bx, by, bw, bh) = rect;
    if bw <= 0.0 {
        return;
    }
    let hot = ui.hotButton() == action;
    let base: [f32; 4] = if hot { [0.30, 0.34, 0.42, 1.0] } else { [0.18, 0.20, 0.26, 1.0] };
    c.fillRRect(bx, by, bw, bh, 6.0, withAlpha(base, alpha));
    let fg = withAlpha([0.92, 0.94, 0.98, 1.0], alpha);
    let tw = estimateTextWidth(label, TEXT_SIZE);
    c.drawText(bx + (bw - tw) / 2.0, by + (bh - TEXT_SIZE) / 2.0, label, TEXT_SIZE, fg);
    ui.pushRegion(PointerRegion::new(rg(super::ui::RG_BUTTON, action), rect).withZ(1));
}

/// 可点击进度条：轨道 + 播放进度；点击按比例 seek（对齐参考 `VideoProgress`）。
fn renderProgress(ui: &VideoUi, c: &mut Composer, x: f32, y: f32, w: f32, h: f32) {
    let v = ui.valueState().peek();
    let dur = v.duration_us;
    let pos = v.position_us;
    let r = h * 0.5;
    c.fillRRect(x, y, w, h, r, [0.35, 0.38, 0.45, 1.0]);
    if dur > 0 {
        let ratio = ((pos as f64 / dur as f64).clamp(0.0, 1.0)) as f32;
        if ratio > 0.0 {
            c.fillRRect(x, y, (w * ratio).max(h), h, r, [0.26, 0.55, 0.92, 1.0]);
        }
    }
    ui.setProgressRect((x, y, w, h));
    // 命中区略放大（细条难点中），但不越过相邻按钮的 6px 间隙。
    let rect: PointerRect = (x - 4.0, y - 4.0, w + 8.0, h + 8.0);
    ui.pushRegion(PointerRegion::new(rg(RG_PROGRESS, 0), rect).withZ(1));
}

/// 传输控制条渲染：播放/暂停、开头、±5s、进度条、结尾、静音、音量±、时间文本。
/// `alpha` 用于叠放样式的淡入淡出（裸 [`VideoControls`] 恒为 1.0）。
fn renderControls(ui: &VideoUi, c: &mut Composer, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let v = ui.valueState().peek();
    let bh = (h - 8.0).clamp(20.0, 36.0);
    let by = y + (h - bh) / 2.0;
    let gap = 6.0;
    let btn_w = |label: &str| estimateTextWidth(label, TEXT_SIZE) + 20.0;

    let labels_left = [
        (if v.is_playing { "暂停" } else { "播放" }, BTN_TOGGLE),
        ("开头", BTN_REWIND),
        ("-5s", BTN_BACK5),
    ];
    let labels_right = [
        ("+5s", BTN_FORWARD5),
        ("结尾", BTN_END),
        (if v.volume <= 0.0 { "取消静音" } else { "静音" }, BTN_MUTE),
        ("音量-", BTN_VOL_DOWN),
        ("音量+", BTN_VOL_UP),
    ];
    let right_total: f32 = labels_right.iter().map(|(l, _)| btn_w(l) + gap).sum();
    let secs = |us: i64| (us.max(0) as f64) / 1_000_000.0;
    let time_text = format!(
        "{:.1}/{:.1}s{}",
        secs(v.position_us),
        secs(v.duration_us),
        if v.error_description.is_some() { " [错误]" } else { "" }
    );
    let time_w = 118.0_f32;

    let mut cx = x + 8.0;
    for (label, action) in labels_left {
        let bw = btn_w(label);
        iconButton(ui, c, action, (cx, by, bw, bh), label, alpha);
        cx += bw + gap;
    }

    // 进度条占中间弹性宽度。
    let px = cx;
    let pw = (x + w - 8.0 - time_w - right_total - px).max(60.0);
    renderProgress(ui, c, px, y + h / 2.0 - 4.0, pw, 8.0);
    cx = px + pw + gap;

    for (label, action) in labels_right {
        let bw = btn_w(label);
        iconButton(ui, c, action, (cx, by, bw, bh), label, alpha);
        cx += bw + gap;
    }

    // 时间文本（含错误标记）。
    c.drawText(
        cx,
        y + (h - TEXT_SIZE) / 2.0,
        &time_text,
        TEXT_SIZE,
        withAlpha([0.85, 0.88, 0.95, 1.0], alpha),
    );
}

/// 传输控制条：独立组合入口（裸用时自管区域表提交；控制条常显）。
#[allow(non_snake_case)]
#[composable]
pub fn VideoControls(modifier: Modifier, ui: VideoUi) {
    let (x, y) = modifier.offsetValue();
    let w = modifier.fixedWidth().unwrap_or(0.0);
    let h = modifier.fixedHeight().unwrap_or(0.0);

    let _ = composer.addNode("video_controls");
    ui.beginFrame();
    ui.ensureStates();
    // 依赖登记：帧回调写 value → 控制条随帧重组（进度/时间/按钮标签跟随）。
    let _ = composer.read(ui.valueState());
    renderControls(&ui, &mut composer, x, y, w, h, 1.0);
    ui.commitFrame();
}

// ── 播放器 ──────────────────────────────────────────────────────────────────

/// 画面 + 控制条的组合播放器（控制条摆在画面**下方**，常显；对齐参考 `VideoPlayer`）。
#[allow(non_snake_case)]
#[composable]
pub fn VideoPlayer(modifier: Modifier, ui: VideoUi) {
    let (x, y) = modifier.offsetValue();
    let w = modifier.fixedWidth().unwrap_or(0.0);
    let h = modifier.fixedHeight().unwrap_or(0.0);

    let _ = composer.addNode("video_player");
    Video(Modifier::new().offset(x, y).size(PLAYER_W.min(w), PLAYER_H.min(h.max(CONTROLS_H))), ui.controller());
    VideoControls(Modifier::new().offset(x, y + PLAYER_H.min(h.max(CONTROLS_H))).size(w.max(PLAYER_W), CONTROLS_H), ui);
}

/// 内置控制条的**叠放**样式：半透明深底 + 暗色字形，压在任意画面上都读得清
/// （对齐参考 `VideoControlsOverlay`：不吃主题，固定走暗色调色板）。
/// `alpha` 为淡入淡出因子（由 [`VideoPlayerWidget`] 传入）。
#[allow(non_snake_case)]
#[composable]
pub fn VideoControlsOverlay(modifier: Modifier, ui: VideoUi, alpha: f32) {
    let (x, y) = modifier.offsetValue();
    let w = modifier.fixedWidth().unwrap_or(0.0);

    let _ = composer.addNode("video_controls_overlay");
    if alpha > 0.003 {
        composer.fillRRect(x, y, w, OVERLAY_H, 0.0, [0.0, 0.0, 0.0, 0.55 * alpha]);
        // 内容区 padding ltrb(8, 2, 8, 2)，控制条 40 高。
        renderControls(&ui, &mut composer, x + 8.0, y + 2.0, w - 16.0, CONTROLS_H, alpha);
    }
}

/// 显形后 [`STAGE_HIDE_DELAY_SECS`] 秒无交互则收起。
///
/// 对齐 compose-rs：单个持久回调 + `requestAnimFrameAfter` 定点唤醒，
/// 不每帧自注册，空闲不占用 60fps。
fn stageAutoHide(seq: u64, show: bool, ui: VideoUi) {
    disposableEffect(&[seq, show as u64], move || {
        if !show {
            return Box::new(|| {}) as Box<dyn FnOnce()>;
        }
        struct Timer {
            active: Cell<bool>,
            handle: RefCell<Option<AnimationHandle>>,
        }
        let st = Rc::new(Timer { active: Cell::new(true), handle: RefCell::new(None) });
        let start = Instant::now();
        let s = st.clone();
        let u = ui.clone();
        let handle = onAnimationFrame(move |_now: i64| {
            if !s.active.get() {
                return;
            }
            let elapsed = start.elapsed().as_secs_f32();
            if elapsed >= STAGE_HIDE_DELAY_SECS {
                u.setCollapsed(true);
                s.active.set(false);
                return;
            }
            requestAnimFrameAfter(STAGE_HIDE_DELAY_SECS - elapsed);
        });
        *st.handle.borrow_mut() = Some(handle);
        requestAnimFrameAfter(STAGE_HIDE_DELAY_SECS);
        let st2 = st.clone();
        Box::new(move || {
            st2.active.set(false);
            if let Some(h) = st2.handle.borrow_mut().take() {
                h.cancel();
            }
        }) as Box<dyn FnOnce()>
    });
}

/// 画面 + **底部内置播放控件（自动隐藏）**的播放器，控制条可整体替换
/// （对齐参考 `VideoPlayerWidget`）。
///
/// - 舞台尺寸由 `(x, y, w, h)` 决定；画面铺满舞台，控制条贴舞台底边；
///   显隐只动透明度与命中，不会平移其它内容；
/// - 点画面切换播放/暂停并让控制条重新显形；
/// - 鼠标移入即显形；静止 [`STAGE_HIDE_DELAY_SECS`] 秒或移出画面自动隐藏
///   （隐藏 = alpha 0 + 不注册命中区，点击穿透到画面）；
/// - `auto_hide = false` ⇒ 控制条常显；未就绪（还没打开文件）时也常显；
/// - `controls` 传 `Some(builder)` 整体替换控制条，builder 收到「当前是否显示」。
#[allow(non_snake_case)]
#[composable]
pub fn VideoPlayerWidget(modifier: Modifier, ui: VideoUi, auto_hide: bool, controls: Option<VideoControlsBuilder>) {
    let (x, y) = modifier.offsetValue();
    let w = modifier.fixedWidth().unwrap_or(0.0);
    let h = modifier.fixedHeight().unwrap_or(0.0);

    let _ = composer.addNode("video_player_widget");
    ui.beginFrame();
    ui.setAutoHide(auto_hide);
    ui.ensureStates();
    let v = composer.read(ui.valueState());
    let ready = v.is_initialized && v.error_description.is_none();
    let collapsed = ui.collapsed();
    let show = !ready || !auto_hide || !collapsed;
    let seq = ui.syncShowSeq(show);
    if auto_hide {
        stageAutoHide(seq, show, ui.clone());
    }

    // 底层：画面铺满舞台（STAGE 区域在末尾统一注册，兜底点击与悬停）。
    Video(Modifier::new().offset(x, y).size(w, h), ui.controller());
    let surface: PointerRect = (x, y, w, h);

    // 上层：控制条淡入淡出（对齐参考 animate_float_as_state + alpha/no_hit）。
    let t = animateFloatAsStateWith(
        if show { 1.0 } else { 0.0 },
        tween((STAGE_FADE_SECS * 1000.0).round() as i32, 0, FAST_OUT_SLOW_IN_EASING),
        None,
        "stage_fade",
        None,
    )
    .value();
    if t > 0.003 {
        match controls {
            Some(builder) => builder(show),
            None => VideoControlsOverlay(Modifier::new().offset(x, y + h - OVERLAY_H).width(w), ui.clone(), t),
        }
    }

    // 舞台兜底区域（最后注册；点击切换播放/暂停、悬停显形/移出收起；
    // 按钮/进度条 z=1 优先命中）。
    ui.pushRegion(PointerRegion::new(rg(RG_STAGE, 0), surface));
    ui.commitFrame();
}
