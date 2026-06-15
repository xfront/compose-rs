//! 组合层动画验证：`Transition` / `animate*AsState` / `AnimatedVisibility` /
//! `Crossfade` / `AnimatedContent`。
//!
//! 这些入口都必须在组合上下文中调用（内部用 `remember` / `DisposableEffect` 保存跨帧
//! 状态），因此统一走 `ComposeContext::recompose` + 固定调用点进入；帧推进用
//! [`rustmp_animation::driver::animationFrame`]（本文件的 [`tick`] 助手），对齐「调用方
//! 按帧推进」的帧驱动模型。
//!
//! 所有规格都用 [`STEP`]（100ms）等步长推进，且首帧只确定过渡的起始时间
//! （playTime == 0），因此连续 `n` 帧后的播放时间恰为 `(n - 1) * 100ms`，
//! 断言可以取精确值。

#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rustmp_animation::prelude::*;
use rustmp_runtime::prelude::{composable, rustmp_call, ComposeContext, Composer, MutableState, WindowId};

const MS: i64 = 1_000_000;
/// 首个帧时间戳，避开 0（`UNSPECIFIED_TIME` 的语义边界）。
const FRAME_START: i64 = 1_000_000_000;
/// 逐帧步长。
const STEP: i64 = 100 * MS;

/// 组合窗口夹具：析构时销毁窗口，顺带清掉本线程在册的帧回调。
struct Harness {
    context: ComposeContext,
    window: WindowId,
    frameClock: Rc<Cell<i64>>,
}

impl Harness {
    fn new() -> Self {
        setDurationScale(1.0);
        let context = ComposeContext::new();
        let window = context.createWindow();
        Self { context, window, frameClock: Rc::new(Cell::new(FRAME_START)) }
    }

    fn state<T: 'static>(&self, value: T) -> MutableState<T> {
        self.context.createState(value)
    }

    fn run(&self, content: impl FnOnce(&mut Composer)) {
        self.context.recompose(self.window, content);
    }

    /// 连续推进 `count` 帧；首帧只确定过渡的起始时间，故播放时间为 `(count - 1) * STEP`。
    fn tick(&self, count: usize) {
        for _ in 0..count {
            let value = self.frameClock.get();
            self.frameClock.set(value + STEP);
            animationFrame(value);
        }
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.context.destroyWindow(self.window);
    }
}

fn near(actual: f32, expected: f32, tolerance: f32) -> bool {
    (actual - expected).abs() <= tolerance
}

// ---------------------------------------------------------------- Transition

struct TransitionHandles {
    transition: Transition<i32>,
    alpha: TransitionAnimationState<i32, f32>,
    counter: TransitionAnimationState<i32, i32>,
}

impl Clone for TransitionHandles {
    fn clone(&self) -> Self {
        Self {
            transition: self.transition.clone(),
            alpha: self.alpha.clone(),
            counter: self.counter.clone(),
        }
    }
}

type TransitionOut = Rc<RefCell<Option<TransitionHandles>>>;

#[composable]
fn TransitionProbe(target: MutableState<i32>, out: TransitionOut) {
    let value = composer.read(target);
    let transition = updateTransition(value, Some("probe"));
    let alpha = transition.animateFloat(
        |_| tween::<f32>(500, 0, LINEAR_EASING),
        "alpha",
        |state| *state as f32,
    );
    let counter = transition.animateInt(
        |_| tween::<i32>(500, 0, LINEAR_EASING),
        "counter",
        |state| *state,
    );
    *out.borrow_mut() = Some(TransitionHandles {
        transition,
        alpha,
        counter,
    });
}

fn call_transition_probe(target: MutableState<i32>, out: TransitionOut) {
    rustmp_call!(TransitionProbe, target, out);
}

/// 当前值快照：`(current, target, alpha, counter, isRunning)`。
fn read(handles: &TransitionHandles) -> (i32, i32, f32, i32, bool) {
    (
        handles.transition.currentState(),
        handles.transition.targetState(),
        handles.alpha.value(),
        handles.counter.value(),
        handles.transition.isRunning(),
    )
}

#[test]
fn transition_ramps_children_across_frames() {
    let harness = Harness::new();
    let target = harness.state(0_i32);
    let out: TransitionOut = Rc::new(RefCell::new(None));

    harness.run(|_| call_transition_probe(target, out.clone()));
    let handles = out.borrow().clone().expect("handles");
    assert_eq!(read(&handles), (0, 0, 0.0, 0, false), "起始应完全静止");

    harness.context.setState(target, 100_i32);
    harness.run(|_| call_transition_probe(target, out.clone()));
    // 组合期只换目标值，不推进播放时间。
    assert_eq!(read(&handles), (0, 100, 0.0, 0, false));
    assert_eq!(handles.alpha.targetValue(), 100.0);
    // 首次组合时 target == initial，规格没被换掉（默认 spring 时长为 0）；
    // 换目标之后才是 `tween(500)`。
    assert_eq!(handles.alpha.durationNanos(), 500 * MS);
    assert!(!handles.alpha.isFinished());

    // 第 1 帧只确定起始时间。
    harness.tick(1);
    assert_eq!(read(&handles), (0, 100, 0.0, 0, true));

    // 之后每帧播放时间 +100ms，线性规格可直接按比例算。
    harness.tick(1);
    let (_, _, alpha, counter, _) = read(&handles);
    assert!(near(alpha, 20.0, 1e-4), "alpha {alpha}");
    assert_eq!(counter, 20);

    harness.tick(1);
    assert!(near(read(&handles).2, 40.0, 1e-4), "alpha {}", read(&handles).2);
    harness.tick(1);
    assert!(near(read(&handles).2, 60.0, 1e-4), "alpha {}", read(&handles).2);
    harness.tick(1);
    assert!(near(read(&handles).2, 80.0, 1e-4), "alpha {}", read(&handles).2);

    // 播放时间抵达 500ms：动画结束，过渡回到静止且 current 追平 target。
    harness.tick(1);
    assert_eq!(read(&handles), (100, 100, 100.0, 100, false));
    assert!(handles.alpha.isFinished());
    assert_eq!(handles.transition.playTimeNanos(), 0);
}

#[test]
fn transition_interrupt_keeps_the_previous_value() {
    let harness = Harness::new();
    let target = harness.state(0_i32);
    let out: TransitionOut = Rc::new(RefCell::new(None));

    harness.run(|_| call_transition_probe(target, out.clone()));
    let handles = out.borrow().clone().expect("handles");

    harness.context.setState(target, 100_i32);
    harness.run(|_| call_transition_probe(target, out.clone()));
    harness.tick(3);
    let interrupted = read(&handles).2;
    assert!(near(interrupted, 40.0, 1e-4), "alpha {interrupted}");

    // 中途改目标：新的动画从当前值起步，而不是跳回 0。
    harness.context.setState(target, 0_i32);
    harness.run(|_| call_transition_probe(target, out.clone()));
    assert!(near(handles.alpha.value(), interrupted, 1e-4));
    assert_eq!(handles.alpha.targetValue(), 0.0);

    // 没跑完的 tween 会被换成 spring `interruptionSpec`，播放时间继续从过渡起点累计，
    // 因此只断言「单调下降 → 最终收敛」，不按线性比例预测。
    let mut previous = handles.alpha.value();
    for _ in 0..12 {
        harness.tick(1);
        let value = handles.alpha.value();
        assert!(value <= previous + 1e-5, "alpha 应单调下降：{previous} -> {value}");
        previous = value;
    }
    assert!(near(handles.alpha.value(), 0.0, 1e-4), "alpha {}", handles.alpha.value());
    assert_eq!(handles.transition.currentState(), 0);
    assert!(!handles.transition.isRunning());
}

#[test]
fn transition_duration_scale_zero_completes_in_one_frame() {
    setDurationScale(0.0);
    let harness = Harness::new();
    // `Harness::new` 会把比例复位为 1，这里再显式关闭动画。
    setDurationScale(0.0);
    let target = harness.state(0_i32);
    let out: TransitionOut = Rc::new(RefCell::new(None));

    harness.run(|_| call_transition_probe(target, out.clone()));
    let handles = out.borrow().clone().expect("handles");

    harness.context.setState(target, 100_i32);
    harness.run(|_| call_transition_probe(target, out.clone()));
    harness.tick(1);

    assert_eq!(read(&handles), (100, 100, 100.0, 100, false));
}

/// 规格与目标值都按 segment 取值：反向过渡改用 `snap`，可以断言「一帧到位」。
#[composable]
fn SegmentProbe(
    target: MutableState<i32>,
    out: TransitionOut,
    segments: Rc<RefCell<Vec<(i32, i32)>>>,
) {
    let value = composer.read(target);
    let transition = updateTransition(value, Some("segment"));
    let recorded = segments.clone();
    let alpha = transition.animateFloat(
        move |segment| {
            recorded.borrow_mut().push((segment.initialState, segment.targetState));
            if segment.initialState <= segment.targetState {
                tween::<f32>(500, 0, LINEAR_EASING)
            } else {
                snap::<f32>(0)
            }
        },
        "alpha",
        |state| *state as f32,
    );
    let counter = transition.animateInt(|_| tween::<i32>(500, 0, LINEAR_EASING), "c", |s| *s);
    *out.borrow_mut() = Some(TransitionHandles {
        transition,
        alpha,
        counter,
    });
}

fn call_segment_probe(
    target: MutableState<i32>,
    out: TransitionOut,
    segments: Rc<RefCell<Vec<(i32, i32)>>>,
) {
    rustmp_call!(SegmentProbe, target, out, segments);
}

#[test]
fn transition_specs_receive_the_current_segment() {
    let harness = Harness::new();
    let target = harness.state(0_i32);
    let out: TransitionOut = Rc::new(RefCell::new(None));
    let segments: Rc<RefCell<Vec<(i32, i32)>>> = Rc::new(RefCell::new(Vec::new()));

    harness.run(|_| call_segment_probe(target, out.clone(), segments.clone()));
    assert_eq!(segments.borrow().as_slice(), [(0, 0)]);

    harness.context.setState(target, 100_i32);
    harness.run(|_| call_segment_probe(target, out.clone(), segments.clone()));
    let handles = out.borrow().clone().expect("handles");
    assert_eq!(*segments.borrow().last().expect("segment"), (0, 100));
    harness.tick(2);
    assert!(
        near(handles.alpha.value(), 20.0, 1e-4),
        "alpha {}",
        handles.alpha.value()
    );

    // 先把进入动画跑完：否则反向切换会命中「中断换规格」，自定义的 `snap` 不生效。
    harness.tick(4);
    assert!(
        near(handles.alpha.value(), 100.0, 1e-4),
        "alpha {}",
        handles.alpha.value()
    );
    assert!(handles.alpha.isFinished());

    // 反向：segment 变成 (100, 0)，规格切到 snap，首帧就落在目标值上。
    harness.context.setState(target, 0_i32);
    harness.run(|_| call_segment_probe(target, out.clone(), segments.clone()));
    assert_eq!(*segments.borrow().last().expect("segment"), (100, 0));
    harness.tick(1);
    assert!(
        near(handles.alpha.value(), 0.0, 1e-4),
        "alpha {}",
        handles.alpha.value()
    );
    assert!(handles.alpha.isFinished());
    // `counter` 仍按 500ms 线性跑，所以整个过渡还没结束：`currentState` 只有在全
    // 部子动画完成后才会翻到目标值。
    assert_eq!(handles.transition.targetState(), 0);
    assert!(handles.transition.isRunning());
    harness.tick(5);
    assert_eq!(handles.counter.value(), 0);
    assert_eq!(handles.transition.currentState(), 0);
    assert!(!handles.transition.isRunning());
}

// ------------------------------------------------------------ 子过渡

struct ChildHandles {
    parent: Transition<i32>,
    child: Transition<bool>,
    childAlpha: TransitionAnimationState<bool, f32>,
}

impl Clone for ChildHandles {
    fn clone(&self) -> Self {
        Self {
            parent: self.parent.clone(),
            child: self.child.clone(),
            childAlpha: self.childAlpha.clone(),
        }
    }
}

type ChildOut = Rc<RefCell<Option<ChildHandles>>>;

#[composable]
fn ChildProbe(target: MutableState<i32>, out: ChildOut) {
    let value = composer.read(target);
    let parent = updateTransition(value, Some("parent"));
    let child: Transition<bool> = parent.createChildTransitionKeyed("child", &[], |state| *state >= 50);
    let childAlpha = child.animateFloat(
        |_| tween::<f32>(500, 0, LINEAR_EASING),
        "childAlpha",
        |state| if *state { 1.0 } else { 0.0 },
    );
    *out.borrow_mut() = Some(ChildHandles {
        parent,
        child,
        childAlpha,
    });
}

fn call_child_probe(target: MutableState<i32>, out: ChildOut) {
    rustmp_call!(ChildProbe, target, out);
}

#[test]
fn child_transition_shares_the_parent_play_time() {
    let harness = Harness::new();
    let target = harness.state(0_i32);
    let out: ChildOut = Rc::new(RefCell::new(None));

    harness.run(|_| call_child_probe(target, out.clone()));
    let handles = out.borrow().clone().expect("handles");
    assert_eq!(handles.child.currentState(), false);
    assert_eq!(handles.child.targetState(), false);
    assert!(near(handles.childAlpha.value(), 0.0, 1e-6));

    harness.context.setState(target, 100_i32);
    harness.run(|_| call_child_probe(target, out.clone()));
    assert_eq!(handles.child.targetState(), true);
    assert_eq!(handles.child.currentState(), false);

    // 子过渡不拥有自己的起始时间：播放时间完全来自父过渡（目标在过渡启动前就改了，
    // 因此子动画的播放时间等于父过渡的播放时间）。
    harness.tick(3);
    assert!(
        near(handles.childAlpha.value(), 40.0 / 100.0, 1e-4),
        "child {}",
        handles.childAlpha.value()
    );
    assert_eq!(handles.child.currentState(), false);

    harness.tick(3);
    assert!(near(handles.childAlpha.value(), 1.0, 1e-4));
    assert_eq!(handles.child.currentState(), true);
    assert_eq!(handles.parent.currentState(), 100);
    assert!(!handles.parent.isRunning());
}

// --------------------------------------------------- animate*AsState

type AsStateOut = Rc<RefCell<Option<AnimateAsState<f32>>>>;

#[composable]
fn AsStateProbe(
    target: MutableState<f32>,
    out: AsStateOut,
    finished: Rc<RefCell<Vec<f32>>>,
) {
    let value = composer.read(target);
    let listener: FinishedListener<f32> = {
        let finished = finished.clone();
        Rc::new(move |value| finished.borrow_mut().push(value))
    };
    let state = animateFloatAsStateWith(
        value,
        tween::<f32>(500, 0, LINEAR_EASING),
        None,
        "probe",
        Some(listener),
    );
    *out.borrow_mut() = Some(state);
}

fn call_as_state_probe(
    target: MutableState<f32>,
    out: AsStateOut,
    finished: Rc<RefCell<Vec<f32>>>,
) {
    rustmp_call!(AsStateProbe, target, out, finished);
}

#[test]
fn animate_float_as_state_ramps_and_reports_finished() {
    let harness = Harness::new();
    let target = harness.state(0.0_f32);
    let out: AsStateOut = Rc::new(RefCell::new(None));
    let finished: Rc<RefCell<Vec<f32>>> = Rc::new(RefCell::new(Vec::new()));

    harness.run(|_| call_as_state_probe(target, out.clone(), finished.clone()));
    let state = out.borrow().clone().expect("state");
    assert!(near(state.value(), 0.0, 1e-6));
    assert!(!state.isRunning());

    harness.context.setState(target, 100.0_f32);
    harness.run(|_| call_as_state_probe(target, out.clone(), finished.clone()));
    // 新目标在 `SideEffect` 阶段写入，因此组合结束时动画已经启动。
    assert!(state.isRunning());
    assert!(near(state.value(), 0.0, 1e-6));
    assert!(near(state.targetValue(), 100.0, 1e-6));

    harness.tick(3);
    assert!(near(state.value(), 40.0, 1e-4), "value {}", state.value());

    harness.tick(3);
    assert!(near(state.value(), 100.0, 1e-4), "value {}", state.value());
    assert!(!state.isRunning());
    assert_eq!(finished.borrow().as_slice(), [100.0]);

    // 目标不变时重复组合不应重启动画。
    harness.run(|_| call_as_state_probe(target, out.clone(), finished.clone()));
    assert!(!state.isRunning());
    assert_eq!(finished.borrow().len(), 1);
}

// ------------------------------------------------------ AnimatedVisibility

#[derive(Clone, Debug, PartialEq)]
struct VisibilitySnapshot {
    composed: bool,
    contentCalled: bool,
    current: EnterExitState,
    target: EnterExitState,
    alpha: Option<f32>,
    exitFinished: bool,
}

type VisibilityOut = Rc<RefCell<Vec<VisibilitySnapshot>>>;

#[composable]
fn VisibilityProbe(visible: MutableState<bool>, out: VisibilityOut) {
    let value = composer.read(visible);
    let enter = fadeIn(tween::<f32>(500, 0, LINEAR_EASING), 0.0);
    let exit = fadeOut(tween::<f32>(500, 0, LINEAR_EASING), 0.0);
    let called = Rc::new(Cell::new(false));
    let alpha: Rc<RefCell<Option<f32>>> = Rc::new(RefCell::new(None));

    let scope = AnimatedVisibilityOf(value, enter, exit, "vis", {
        let called = called.clone();
        let alpha = alpha.clone();
        move |scope: &AnimatedVisibilityScope, handle: &EnterExitHandle| {
            called.set(true);
            let transform = handle.transform(IntSize::new(10, 10), None);
            *alpha.borrow_mut() = Some(transform.alpha);
            let _ = scope;
        }
    });

    out.borrow_mut().push(VisibilitySnapshot {
        composed: scope.is_some(),
        contentCalled: called.get(),
        current: scope
            .as_ref()
            .map(|value| value.transition().currentState())
            .unwrap_or(EnterExitState::PreEnter),
        target: scope
            .as_ref()
            .map(|value| value.transition().targetState())
            .unwrap_or(EnterExitState::PreEnter),
        alpha: alpha.borrow().clone(),
        exitFinished: scope.as_ref().is_some_and(|value| value.exitFinished()),
    });
}

fn call_visibility_probe(visible: MutableState<bool>, out: VisibilityOut) {
    rustmp_call!(VisibilityProbe, visible, out);
}

fn last_visibility(out: &VisibilityOut) -> VisibilitySnapshot {
    out.borrow().last().cloned().expect("snapshot")
}

#[test]
fn animated_visibility_runs_enter_then_exit() {
    let harness = Harness::new();
    let visible = harness.state(false);
    let out: VisibilityOut = Rc::new(RefCell::new(Vec::new()));

    // 初始不可见：既没有作用域也不执行内容。
    harness.run(|_| call_visibility_probe(visible, out.clone()));
    assert_eq!(
        last_visibility(&out),
        VisibilitySnapshot {
            composed: false,
            contentCalled: false,
            current: EnterExitState::PreEnter,
            target: EnterExitState::PreEnter,
            alpha: None,
            exitFinished: false,
        }
    );

    harness.context.setState(visible, true);
    harness.run(|_| call_visibility_probe(visible, out.clone()));
    let entered = last_visibility(&out);
    assert!(entered.composed && entered.contentCalled);
    assert_eq!(entered.current, EnterExitState::PreEnter);
    assert_eq!(entered.target, EnterExitState::Visible);
    assert!(near(entered.alpha.expect("alpha"), 0.0, 1e-6));

    // 进入：播放时间 200ms 时线性走到 0.4。
    harness.tick(3);
    harness.run(|_| call_visibility_probe(visible, out.clone()));
    let mid = last_visibility(&out);
    assert!(near(mid.alpha.expect("alpha"), 0.4, 1e-4), "alpha {:?}", mid.alpha);

    // 播放时间抵达 500ms：进入完成，current 变成 Visible。
    harness.tick(3);
    harness.run(|_| call_visibility_probe(visible, out.clone()));
    let shown = last_visibility(&out);
    assert_eq!(shown.current, EnterExitState::Visible);
    assert!(near(shown.alpha.expect("alpha"), 1.0, 1e-4), "alpha {:?}", shown.alpha);
    assert!(!shown.exitFinished);

    // 退出：目标切到 PostExit，alpha 反向回落。
    harness.context.setState(visible, false);
    harness.run(|_| call_visibility_probe(visible, out.clone()));
    let exiting = last_visibility(&out);
    assert!(exiting.contentCalled);
    assert_eq!(exiting.current, EnterExitState::Visible);
    assert_eq!(exiting.target, EnterExitState::PostExit);
    assert!(near(exiting.alpha.expect("alpha"), 1.0, 1e-4));

    // 退出也是 500ms 线性：播放时间 200ms 时 alpha 为 0.6。
    harness.tick(3);
    harness.run(|_| call_visibility_probe(visible, out.clone()));
    let midExit = last_visibility(&out);
    assert!(
        near(midExit.alpha.expect("alpha"), 0.6, 1e-4),
        "alpha {:?}",
        midExit.alpha
    );

    // 退出结束：内容完全离开组合（对齐 Kotlin：`shouldCompose` 不再成立，整组销毁）。
    harness.tick(3);
    harness.run(|_| call_visibility_probe(visible, out.clone()));
    let disposed = last_visibility(&out);
    assert!(!disposed.composed, "退出完成后不再产出作用域");
    assert!(!disposed.contentCalled, "退出完成后不应再渲染内容");
    assert_eq!(disposed.alpha, None);
}

#[test]
fn animated_visibility_animate_enter_exit_creates_extra_handles() {
    let harness = Harness::new();
    let visible = harness.state(true);
    let out: VisibilityOut = Rc::new(RefCell::new(Vec::new()));

    #[composable]
    fn NestedProbe(visible: MutableState<bool>, out: VisibilityOut) {
        let value = composer.read(visible);
        let enter = fadeIn(tween::<f32>(500, 0, LINEAR_EASING), 0.0);
        let exit = fadeOut(tween::<f32>(500, 0, LINEAR_EASING), 0.0);
        AnimatedVisibilityOf(value, enter.clone(), exit.clone(), "outer", move |scope, _| {
            let child = scope.animateEnterExit(enter, exit, "child");
            // 子句柄与内置句柄共享同一个 EnterExit 过渡，因此初始 alpha 一致。
            let transform = child.transform(IntSize::new(8, 8), None);
            let builtin = scope.builtinHandle().expect("builtin handle");
            let builtinTransform = builtin.transform(IntSize::new(8, 8), None);
            out.borrow_mut().push(VisibilitySnapshot {
                composed: true,
                contentCalled: true,
                current: scope.transition().currentState(),
                target: scope.transition().targetState(),
                alpha: Some(transform.alpha),
                exitFinished: near(builtinTransform.alpha, transform.alpha, 1e-6),
            });
        });
    }

    fn call_nested(visible: MutableState<bool>, out: VisibilityOut) {
        rustmp_call!(NestedProbe, visible, out);
    }

    harness.run(|_| call_nested(visible, out.clone()));
    let snapshot = last_visibility(&out);
    assert_eq!(snapshot.current, EnterExitState::PreEnter);
    assert_eq!(snapshot.target, EnterExitState::Visible);
    assert!(near(snapshot.alpha.expect("alpha"), 0.0, 1e-6));
    assert!(snapshot.exitFinished, "两路 alpha 应保持一致");

    harness.tick(6);
    harness.run(|_| call_nested(visible, out.clone()));
    let settled = last_visibility(&out);
    assert_eq!(settled.current, EnterExitState::Visible);
    assert!(near(settled.alpha.expect("alpha"), 1.0, 1e-4));
}

// ------------------------------------------------------------------ Crossfade

type CrossfadeOut = Rc<RefCell<Option<Crossfade<i32>>>>;

#[composable]
fn CrossfadeProbe(target: MutableState<i32>, out: CrossfadeOut) {
    let value = composer.read(target);
    let crossfade = Crossfade(value, tween::<f32>(500, 0, LINEAR_EASING), "cross");
    *out.borrow_mut() = Some(crossfade);
}

fn call_crossfade_probe(target: MutableState<i32>, out: CrossfadeOut) {
    rustmp_call!(CrossfadeProbe, target, out);
}

/// 便于断言的条目投影：`(state, alpha)`。
fn crossfade_entries(out: &CrossfadeOut) -> Vec<(i32, f32)> {
    out.borrow()
        .as_ref()
        .expect("crossfade")
        .entries()
        .into_iter()
        .map(|entry| (entry.state, entry.alpha))
        .collect()
}

#[test]
fn crossfade_keeps_both_entries_while_transitioning() {
    let harness = Harness::new();
    let target = harness.state(0_i32);
    let out: CrossfadeOut = Rc::new(RefCell::new(None));

    harness.run(|_| call_crossfade_probe(target, out.clone()));
    assert_eq!(crossfade_entries(&out), [(0, 1.0)]);

    harness.context.setState(target, 1_i32);
    harness.run(|_| call_crossfade_probe(target, out.clone()));
    let entries = crossfade_entries(&out);
    assert_eq!(entries.len(), 2, "过渡期应同时保留新旧状态");
    assert_eq!(entries[0].0, 0);
    assert_eq!(entries[1].0, 1);
    assert!(near(entries[0].1, 1.0, 1e-6));
    assert!(near(entries[1].1, 0.0, 1e-6));

    harness.tick(3);
    harness.run(|_| call_crossfade_probe(target, out.clone()));
    let entries = crossfade_entries(&out);
    assert_eq!(entries.len(), 2);
    assert!(near(entries[0].1, 0.6, 1e-4), "old {:?}", entries[0].1);
    assert!(near(entries[1].1, 0.4, 1e-4), "new {:?}", entries[1].1);
    assert!(near(entries[0].1 + entries[1].1, 1.0, 1e-4), "alpha 应互补");

    harness.tick(3);
    harness.run(|_| call_crossfade_probe(target, out.clone()));
    assert_eq!(crossfade_entries(&out).len(), 1);
    assert_eq!(crossfade_entries(&out), [(1, 1.0)], "结束后只留目标状态");

    // 句柄被摘掉，过渡回到空闲。
    let crossfade = out.borrow().clone().expect("crossfade");
    assert!(!crossfade.transition().isRunning());
}

// ----------------------------------------------------------- AnimatedContent

type ContentOut = Rc<RefCell<Option<AnimatedContent<i32>>>>;

#[composable]
fn ContentProbe(
    target: MutableState<i32>,
    out: ContentOut,
    rendered: Rc<RefCell<Vec<i32>>>,
) {
    let value = composer.read(target);
    let recorded = rendered.clone();
    let container = AnimatedContentWith(
        value,
        |_| {
            // 无 `SizeTransform`：容器全程处于观察模式，只验证条目生命周期。
            ContentTransform::new(
                fadeIn(snap::<f32>(0), 0.0),
                fadeOut(snap::<f32>(0), 0.0),
                0.0,
                None,
            )
        },
        Alignment::Center,
        |state: &i32| *state as u64,
        "content",
        move |scope: &AnimatedContentScope, state: &i32, _| {
            recorded.borrow_mut().push(*state);
            // 回报该状态的内容尺寸，供容器尺寸动画使用。
            scope.setTargetSize(IntSize::new(10 + *state * 20, 20));
        },
    );
    container.measure(IntSize::new(40, 20));
    *out.borrow_mut() = Some(container);
}

fn call_content_probe(
    target: MutableState<i32>,
    out: ContentOut,
    rendered: Rc<RefCell<Vec<i32>>>,
) {
    rustmp_call!(ContentProbe, target, out, rendered);
}

fn content_entries(out: &ContentOut) -> Vec<(i32, bool, bool, bool)> {
    out.borrow()
        .as_ref()
        .expect("container")
        .entries()
        .into_iter()
        .map(|entry| (entry.state, entry.composed, entry.handle.is_some(), entry.isTarget))
        .collect()
}

#[test]
fn animated_content_swaps_entries_and_measures_the_container() {
    let harness = Harness::new();
    let target = harness.state(0_i32);
    let out: ContentOut = Rc::new(RefCell::new(None));
    let rendered: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

    harness.run(|_| call_content_probe(target, out.clone(), rendered.clone()));
    assert_eq!(rendered.borrow().as_slice(), [0]);
    assert_eq!(content_entries(&out), [(0, true, true, true)]);
    let container = out.borrow().clone().expect("container");
    assert_eq!(container.size(), IntSize::new(40, 20), "空闲时为观察模式");
    assert!(!container.clip());
    assert_eq!(container.currentlyVisible(), vec![0]);

    harness.context.setState(target, 1_i32);
    harness.run(|_| call_content_probe(target, out.clone(), rendered.clone()));
    // 过渡期两个状态都要渲染，目标状态排在最后（`rendered` 跟重组累积）。
    assert_eq!(rendered.borrow().as_slice(), [0, 0, 1]);
    assert_eq!(
        content_entries(&out),
        [(0, true, true, false), (1, true, true, true)]
    );
    assert_eq!(container.currentlyVisible(), vec![0, 1]);

    // enter/exit 都是 snap 且没有尺寸动画，一帧之后退出组即销毁。
    harness.tick(2);
    harness.run(|_| call_content_probe(target, out.clone(), rendered.clone()));
    assert_eq!(rendered.borrow().last().copied(), Some(1));
    let entries = content_entries(&out);
    assert_eq!(entries.len(), 1, "退出完成后只保留目标状态");
    assert_eq!(entries[0], (1, true, true, true));
    assert_eq!(container.currentlyVisible(), vec![1]);
    assert_eq!(container.transition().currentState(), 1);
}

#[test]
fn animated_content_size_transform_clips_when_asked() {
    let harness = Harness::new();
    let target = harness.state(0_i32);
    let out: ContentOut = Rc::new(RefCell::new(None));
    let rendered: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));

    #[composable]
    fn ClippingProbe(
        target: MutableState<i32>,
        out: ContentOut,
        rendered: Rc<RefCell<Vec<i32>>>,
    ) {
        let value = composer.read(target);
        let recorded = rendered.clone();
        let container = AnimatedContentWith(
            value,
            |_| {
                ContentTransform::new(
                    fadeIn(snap::<f32>(0), 0.0),
                    fadeOut(snap::<f32>(0), 0.0),
                    1.5,
                    Some(SizeTransform::new(true, |_, _| {
                        tween::<IntSize>(500, 0, LINEAR_EASING)
                    })),
                )
            },
            Alignment::Center,
            |state: &i32| *state as u64,
            "clipping",
            move |scope: &AnimatedContentScope, state: &i32, _| {
                recorded.borrow_mut().push(*state);
                scope.setTargetSize(IntSize::new(30, 12));
            },
        );
        container.measure(IntSize::new(40, 20));
        *out.borrow_mut() = Some(container);
    }

    fn call_clipping(
        target: MutableState<i32>,
        out: ContentOut,
        rendered: Rc<RefCell<Vec<i32>>>,
    ) {
        rustmp_call!(ClippingProbe, target, out, rendered);
    }

    harness.run(|_| call_clipping(target, out.clone(), rendered.clone()));
    let container = out.borrow().clone().expect("container");
    // 空闲时不启用尺寸动画，因此不裁剪。
    assert!(!container.clip());
    assert_eq!(container.size(), IntSize::new(40, 20));
    assert_eq!(container.scope().animatedSize(), None);

    harness.context.setState(target, 2_i32);
    harness.run(|_| call_clipping(target, out.clone(), rendered.clone()));
    assert!(container.clip(), "带 SizeTransform 的过渡应裁剪到动画边界");
    assert_eq!(container.entries()[0].zIndex, 1.5);
    // 尺寸动画从上一次观察到的尺寸起步。
    assert_eq!(
        container.scope().animatedSize(),
        Some(IntSize::new(40, 20)),
        "过渡启动前尺寸不变"
    );

    // 播放时间 200ms：40x20 → 30x12 线性走到 (36, 16.8)，`IntSize` 转换器四舍五入。
    harness.tick(3);
    harness.run(|_| call_clipping(target, out.clone(), rendered.clone()));
    assert_eq!(
        container.scope().animatedSize(),
        Some(IntSize::new(36, 17)),
        "animatedSize {:?}",
        container.scope().animatedSize()
    );
    assert_eq!(
        container.size(),
        IntSize::new(36, 17),
        "measure 应同步写回容器尺寸"
    );

    // 播放时间 300ms：线性走到 (34, 15.2)，`IntSize` 转换器四舍五入。
    harness.tick(1);
    harness.run(|_| call_clipping(target, out.clone(), rendered.clone()));
    assert_eq!(
        container.scope().animatedSize(),
        Some(IntSize::new(34, 15)),
        "animatedSize {:?}",
        container.scope().animatedSize()
    );

    // 播放时间 500ms：尺寸动画抵达目标，过渡随之结束。
    harness.tick(2);
    harness.run(|_| call_clipping(target, out.clone(), rendered.clone()));
    assert_eq!(container.transition().currentState(), 2);
    // 过渡结束后回到观察模式：不再裁剪，容器尺寸为内容的自然尺寸。
    assert!(!container.clip());
    assert_eq!(container.scope().animatedSize(), None);
    assert_eq!(container.size(), IntSize::new(40, 20));
}
