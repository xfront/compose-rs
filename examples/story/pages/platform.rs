//! Platform 组：Video / Navigation 3 / Windows & Modal。
//!
//! 这三页复用 `main` 里已创建的引擎句柄（`env.video` / `env.nav` / `env.navStack`）。
//! 视频与导航的指针事件由 `ShellComponent`（desktop `WindowEventComponent`）在对应页可见时
//! 转发给各自引擎；多窗口 / 模态按钮经 `onClick` 登记，命中后投递 `postAppAction` 触发副作用。

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use rustmp::animation::driver::{onAnimationFrame, requestAnimFrameAfter};
use rustmp::material3::estimateTextWidth;
use rustmp::runtime::prelude::{delay, disposableEffect, spawn};

use crate::common::*;
use crate::prelude::*;
use examples::story_i18n::tr;
use rustmp::extra::{DialogSceneStrategy, SinglePaneSceneStrategy};

pub(crate) fn page_video(env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();

    groupBox(x, y, w, 132.0, "Mock backend · autoplay");
    drawText(
        "Click the stage to play / pause · hover reveals controls (pointer events route to VideoUi).",
        x + 16.0,
        y + 44.0,
        12.5,
        scheme.onSurfaceVariant,
    );

    let vw = (w - 32.0).min(520.0);
    let vh = vw * 9.0 / 16.0;
    let vy = y + 148.0;
    VideoPlayerWidget(Modifier::new().offset(x + 16.0, vy).size(vw, vh), env.video.clone(), true, None);
}

pub(crate) fn page_nav3(env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();

    groupBox(x, y, w, 76.0, "NavDisplay back stack");
    drawText(
        "Press D push detail · A push dialog · Esc back / dismiss · click scrim to dismiss.",
        x + 16.0,
        y + 44.0,
        12.5,
        scheme.onSurfaceVariant,
    );

    let provider_ui = env.nav.clone();
    NavDisplay(env.navStack, x + 16.0, y + 92.0, w - 32.0, (_h - 104.0).max(220.0))
        .entry_provider(move |route| match route {
            Route::Home => {
                let ui = provider_ui.clone();
                NavEntry::new(Route::Home, move |_: &Route| {
                    let (sx, sy, sw, sh) = ui.stage();
                    Panel(Modifier::new().offset(sx, sy).size(sw, sh), 14.0, scheme.surfaceContainerLow);
                    drawText(&tr("Home"), sx + 24.0, sy + 28.0, 26.0, scheme.primary);
                    drawText(&tr("Press D to open a detail page."), sx + 24.0, sy + 72.0, 14.0, scheme.onSurfaceVariant);
                })
            }
            Route::Detail(id) => {
                let id = *id;
                let ui = provider_ui.clone();
                NavEntry::new(Route::Detail(id), move |_: &Route| {
                    let (sx, sy, sw, sh) = ui.stage();
                    Panel(Modifier::new().offset(sx, sy).size(sw, sh), 14.0, scheme.surfaceContainerLow);
                    drawText(&format!("Detail #{id}"), sx + 24.0, sy + 28.0, 26.0, scheme.tertiary);
                    drawText(&tr("Press D for the next detail, Esc to go back."), sx + 24.0, sy + 72.0, 14.0, scheme.onSurfaceVariant);
                })
            }
            Route::AlertDialog => {
                let ui = provider_ui.clone();
                NavEntry::new(Route::AlertDialog, move |_: &Route| {
                    let (px, py, _pw, _ph) = ui.panelRect();
                    drawText(&tr("Confirm?"), px + 20.0, py + 24.0, 22.0, scheme.onSurface);
                    drawText(&tr("Inline dialog overlay · Esc / scrim to dismiss."), px + 20.0, py + 64.0, 13.5, scheme.onSurfaceVariant);
                })
                .metadata(dialog_metadata(DialogProperties::default()))
            }
        })
        .scene_strategies(vec![
            DialogSceneStrategy::<Route>(),
            SinglePaneSceneStrategy::<Route>(),
        ])
        .transition(NavTransition::slide_from_end())
        .pop_transition(NavTransition::slide_from_start())
        .ui(env.nav.clone())
        .show();
}

pub(crate) fn page_windows(_env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let composer = currentComposer();
    let scheme = currentColorScheme();

    groupBox(x, y, w, 240.0, "Multi-window & modal");
    drawText(
        "rustmp opens real system windows sharing one ComposeContext / runtime.",
        x + 16.0,
        y + 44.0,
        13.0,
        scheme.onSurface,
    );

    // 两个视觉按钮 + 命中登记（点击投递 postAppAction 触发副作用）。
    let bx = x + 16.0;
    let by = y + 76.0;
    FilledButton(Modifier::new().click(StoryActions::openExtra).then(Modifier::new().offset(bx, by).size(220.0, 44.0)), "Open extra window".into(), true, pointerInteraction(false, false));

    let mx = bx + 236.0;
    if mx + 220.0 < x + w {
        OutlinedButton(Modifier::new().click(StoryActions::openModal).then(Modifier::new().offset(mx, by).size(220.0, 44.0)), "Open modal dialog".into(), true, pointerInteraction(false, false));
    }
    drawText(
        "Extra window: non-modal, input not blocked.  Modal: parent ignores keyboard while open.",
        bx,
        by + 64.0,
        12.0,
        scheme.onSurfaceVariant,
    );
    drawText(&tr("Shortcuts: N open extra · M open modal · Esc close."), bx, by + 90.0, 12.0, scheme.onSurfaceVariant);
}

// ══════════════════════════ Async ══════════════════════════

/// 状态徽标（对齐 compose-rs `status_pill`）。
fn statusPill(text: &str, x: f32, y: f32, bg: Color, fg: Color) {
    let width = estimateTextWidth(text, 11.0) + 20.0;
    fillRRect(x - width, y, width, 22.0, 11.0, bg);
    drawText(text, x - width + 10.0, y + 5.0, 11.0, fg);
}

/// 异步任务的步骤行：圆点（待办 / 进行中 / 完成）+ 名称 + 状态（对齐 compose-rs `async_step`）。
#[composable]
fn asyncStep(label: &str, state: u8, x: f32, y: f32, w: f32) {
    let scheme = currentColorScheme();
    let (dot, statusColor) = match state {
        0 => (scheme.outlineVariant, scheme.onSurfaceVariant),
        1 => (scheme.primary, scheme.primary),
        _ => (scheme.primary, scheme.onSurfaceVariant),
    };
    let status = match state {
        0 => tr("waiting"),
        1 => tr("running"),
        _ => tr("done"),
    };
    let cy = y + 9.0;
    match state {
        2 => {
            fillCircle(x + 8.0, cy, 7.0, dot);
            drawText("✓", x + 4.5, y + 4.0, 9.0, scheme.onPrimary);
        }
        1 => {
            fillCircle(x + 8.0, cy, 7.0, [dot[0], dot[1], dot[2], 0.25]);
            fillCircle(x + 8.0, cy, 5.0, dot);
        }
        _ => {
            fillCircle(x + 8.0, cy, 5.0, dot);
        }
    }
    drawText(label, x + 22.0, y + 4.0, 12.0, scheme.onSurface);
    drawText(&status, x + w - 70.0, y + 4.0, 11.0, statusColor);
}

/// Async：帧驱动模拟任务 + 真实协程（对齐 compose-rs story `page_async`）。
///
/// 真实协程经 `runtime::coroutines` 的 `spawn` + `delay`：Future 在主线程 poll，
/// await 之后直接写 `MutableState`；外部执行器（tokio / async-std，feature 接入）
/// 只负责定时。模拟任务走帧驱动状态机：只有运行中才请求续帧，结束即停驱。
#[composable]
pub(crate) fn page_async(_env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();

    // ── 状态机：0 = idle / 1 = running / 2 = done ──
    let phase = remember(|| mutableStateOf(0_u8));
    let prog = remember(|| mutableStateOf(0.0_f32));
    let spin = remember(|| mutableStateOf(0.0_f32));
    let coroutines = remember(|| mutableStateOf(0_u32));

    // 组合期注册一次：只有运行中才请求续帧（结束即停驱，保持空闲休眠）。
    disposableEffect(&[1], move || {
        let last = Rc::new(RefCell::new(0_i64));
        requestAnimFrameAfter(0.02);
        let handle = onAnimationFrame(move |now| {
            let delta = {
                let mut marker = last.borrow_mut();
                if *marker == 0 {
                    *marker = now;
                    0.0
                } else {
                    let d = ((now - *marker) as f32 / 1e9).min(0.1);
                    *marker = now;
                    d
                }
            };
            if phase.get() == 1 {
                spin.set((spin.get() + delta * 1.6) % 1.0);
                let next = (prog.get() + delta * 0.85).min(1.0);
                prog.set(next);
                if next >= 1.0 {
                    phase.set(2);
                }
                requestAnimFrameAfter(0.02);
            }
        });
        Box::new(move || handle.cancel())
    });

    let p = prog.get();
    let running = phase.get() == 1;
    let done = phase.get() == 2;

    // ── 真实协程：`spawn` + `delay`（按 feature 走 tokio / async-std / 默认帧时钟）──
    groupBox(x, y, w, 96.0, &tr("Async · frame-driven simulation + real coroutines"));
    FilledButton(Modifier::new().click(move || {
            spawn(async move {
                delay(Duration::from_millis(1200)).await;
                coroutines.set(coroutines.get() + 1);
            });
        }).then(Modifier::new().offset(x + 16.0, y + 44.0).size(224.0, 36.0)), tr("Run coroutine sleep(1.2s)"), true, pointerInteraction(false, false));
    drawText(
        &format!("{}: {}", tr("Coroutines done"), coroutines.get()),
        x + 256.0,
        y + 58.0,
        12.5,
        scheme.onSurfaceVariant,
    );

    // ── 同步任务模拟卡片 ──
    let cardY = y + 116.0;
    let cardH = 344.0;
    groupBox(x, cardY, w, cardH, &tr("Workspace sync"));
    drawText(&tr("Workspace sync"), x + 16.0, cardY + 48.0, 15.0, scheme.onSurface);
    let statusLine = if done {
        tr("同步完成 · 1,284 条记录已更新")
    } else if running {
        tr("正在拉取远端变更…")
    } else {
        tr("等待开始 · 预计 1.2s")
    };
    drawText(&statusLine, x + 16.0, cardY + 70.0, 12.0, scheme.onSurfaceVariant);
    // 右侧：运行中的 Spinner + 状态徽标。
    if running {
        Spinner(Modifier::new().offset(x + w - 186.0, cardY + 40.0).size(22.0, 22.0), spin.get());
    }
    let pillX = x + w - 44.0;
    let pillY = cardY + 42.0;
    if done {
        statusPill("DONE", pillX, pillY, scheme.secondaryContainer, scheme.onSecondaryContainer);
    } else if running {
        statusPill("RUNNING", pillX, pillY, scheme.primaryContainer, scheme.onPrimaryContainer);
    } else {
        statusPill("IDLE", pillX, pillY, scheme.surfaceContainerHighest, scheme.onSurfaceVariant);
    }

    LinearProgressIndicator(Modifier::new().offset(x + 16.0, cardY + 100.0).width(w - 32.0), Some(p));
    drawText(
        &if done { tr("全部完成") } else { tr("同步进度") },
        x + 16.0,
        cardY + 126.0,
        11.0,
        scheme.onSurfaceVariant,
    );
    let percent = format!("{:.0}%", p * 100.0);
    drawText(&percent, x + w - 52.0, cardY + 126.0, 11.0, scheme.primary);
    fillRect(x + 16.0, cardY + 142.0, w - 32.0, 1.0, scheme.outlineVariant);

    let stepX = x + 24.0;
    let stepW = w - 48.0;
    let stepState = |threshold: f32| if done { 2_u8 } else if p > threshold || running { 1 } else { 0 };
    asyncStep(&tr("Connect to workspace"), if done { 2 } else if running { 1 } else { 0 }, stepX, cardY + 156.0, stepW);
    asyncStep(&tr("Fetch remote records"), stepState(0.30), stepX, cardY + 184.0, stepW);
    asyncStep(&tr("Merge local changes"), stepState(0.65), stepX, cardY + 212.0, stepW);
    asyncStep(&tr("Write index"), if done { 2 } else if p > 0.92 && running { 1 } else { 0 }, stepX, cardY + 240.0, stepW);

    FilledButton(Modifier::new().click(move || {
            prog.set(0.0);
            phase.set(1);
            requestAnimFrameAfter(0.02);
        }).then(Modifier::new().offset(x + 16.0, cardY + cardH - 56.0).size(160.0, 36.0)), if done { tr("Run again") } else { tr("Run task") }, true, pointerInteraction(false, false));
    OutlinedButton(Modifier::new().click(move || {
            prog.set(0.0);
            phase.set(0);
        }).then(Modifier::new().offset(x + 190.0, cardY + cardH - 56.0).size(120.0, 36.0)), tr("Reset"), true, pointerInteraction(false, false));
}
