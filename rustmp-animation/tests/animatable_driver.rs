//! `Animatable` / `DeferredTargetAnimation` / `InfiniteTransition` + 帧驱动单测。
//!
//! 这些用例不进入组合，直接靠 [`rustmp_animation::driver`] 逐帧推进，对应 Kotlin 侧
//! `AnimatableTest` / `SuspensionTest` 中不依赖 `ComposeRule` 的那一部分。
#![allow(non_snake_case)]

use std::cell::RefCell;
use std::rc::Rc;

use rustmp_animation::prelude::*;

/// `AnimationConstants.MillisToNanos`。
const MS: i64 = 1_000_000;

fn f32Converter() -> ConverterRef<f32> {
    Rc::new(FloatVectorConverter)
}

fn animatable(initial: f32) -> Animatable<f32> {
    Animatable::new(initial, f32Converter(), None, "test")
}

fn tweenSpec(durationMillis: i32) -> AnimationSpec<f32> {
    tween(durationMillis, 0, LINEAR_EASING)
}

/// 收集结束回执，对齐 Kotlin 的 `assertEndReason`。
fn endRecorder() -> (EndBlock<f32>, Rc<RefCell<Vec<(AnimationEndReason, f32)>>>) {
    let recorded = Rc::new(RefCell::new(Vec::new()));
    let sink = recorded.clone();
    let block = endBlock(move |result, reason| {
        sink.borrow_mut().push((reason, result.endState.value()));
    });
    (block, recorded)
}

// ---------------------------------------------------------------------------------------------
// driver
// ---------------------------------------------------------------------------------------------

#[test]
fn driver_dispatches_every_registered_callback_once_per_frame() {
    let order = Rc::new(RefCell::new(Vec::<&'static str>::new()));

    let first = {
        let sink = order.clone();
        onAnimationFrame(move |_| sink.borrow_mut().push("first"))
    };
    let second = {
        let sink = order.clone();
        onAnimationFrame(move |_| sink.borrow_mut().push("second"))
    };
    assert!(first.isActive() && second.isActive());

    animationFrame(1_000 * MS);
    assert_eq!(*order.borrow(), vec!["first", "second"]);

    // 注销后不再收到帧。
    cancelAnimationFrame(first);
    assert!(!first.isActive());
    animationFrame(2_000 * MS);
    assert_eq!(*order.borrow(), vec!["first", "second", "second"]);

    second.cancel();
    animationFrame(3_000 * MS);
    assert_eq!(*order.borrow(), vec!["first", "second", "second"]);
}

#[test]
fn driver_exposes_the_frame_time_only_inside_a_frame() {
    assert!(!rustmp_animation::driver::hasFrameClock());
    assert_eq!(currentFrameTimeNanos(), None);

    let seen = Rc::new(RefCell::new(None::<i64>));
    let sink = seen.clone();
    let handle = onAnimationFrame(move |frameTime| {
        *sink.borrow_mut() = Some(frameTime);
        assert!(rustmp_animation::driver::hasFrameClock());
    });
    let last = advanceFrames(3, 0, NANOSECONDS_PER_FRAME);
    assert_eq!(last, 3 * NANOSECONDS_PER_FRAME);
    assert_eq!(*seen.borrow(), Some(3 * NANOSECONDS_PER_FRAME));
    // 帧外没有时钟，对齐 `withFrameNanos` 返回之后的语义。
    assert_eq!(currentFrameTimeNanos(), None);
    handle.cancel();
}

// ---------------------------------------------------------------------------------------------
// Animatable
// ---------------------------------------------------------------------------------------------

#[test]
fn animatable_follows_the_spec_across_frames() {
    let animatable = animatable(0.0);
    let (onEnd, recorded) = endRecorder();
    animatable.setEndCallback(onEnd);

    let handle = animatable.animateTo(100.0, tweenSpec(1000));
    assert!(animatable.isRunning());
    assert!(animatable.hasActiveAnimation());
    assert_eq!(animatable.targetValue(), 100.0);
    // 起点值在第一帧之前保持不变。
    assert_eq!(animatable.value(), 0.0);

    // 第一帧只确定起始时间，播放时间为 0。
    advanceFrames(1, 0, NANOSECONDS_PER_FRAME);
    assert_eq!(animatable.value(), 0.0);

    // 推进到约 483ms：线性 tween 落在 48 上下。
    advanceFrames(29, 16_666_667, NANOSECONDS_PER_FRAME);
    let middle = animatable.value();
    assert!(middle > 40.0 && middle < 55.0, "middle = {middle}");
    assert!(animatable.isRunning());
    assert_eq!(recorded.borrow().len(), 0);

    // 越过 1000ms 后动画自然结束。
    advanceFrames(40, 16_666_667 * 30, NANOSECONDS_PER_FRAME);
    assert_eq!(animatable.value(), 100.0);
    assert!(!animatable.isRunning());
    assert!(!animatable.hasActiveAnimation());
    assert!(!handle.isActive());
    let events = recorded.borrow().clone();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, AnimationEndReason::Finished);
    assert_eq!(events[0].1, 100.0);
}

#[test]
fn animatable_with_zero_duration_scale_jumps_to_the_target() {
    setDurationScale(0.0);
    let animatable = animatable(10.0);
    animatable.animateTo(20.0, tweenSpec(1000));
    advanceFrames(1, 0, NANOSECONDS_PER_FRAME);
    assert_eq!(animatable.value(), 20.0);
    assert!(!animatable.isRunning());
    setDurationScale(1.0);
    assert_eq!(durationScale(), 1.0);
}

#[test]
fn animatable_frame_block_sees_each_step() {
    let animatable = animatable(0.0);
    let frames = Rc::new(RefCell::new(Vec::<f32>::new()));
    let sink = frames.clone();
    let onFrame = frameBlock(move |scope: &mut AnimationScope<f32>| {
        sink.borrow_mut().push(*scope.value());
        assert_eq!(*scope.targetValue(), 100.0);
    });
    animatable.animateToWith(100.0, tweenSpec(1000), Some(0.0), Some(onFrame));
    advanceFrames(10, 0, NANOSECONDS_PER_FRAME);

    let values = frames.borrow().clone();
    assert_eq!(values.len(), 10);
    assert_eq!(values[0], 0.0);
    assert!(values.windows(2).all(|pair| pair[1] >= pair[0]), "{values:?}");
    assert!(values[9] > 0.0);
}

#[test]
fn animatable_snap_to_cancels_the_running_animation() {
    let animatable = animatable(0.0);
    let (onEnd, recorded) = endRecorder();
    animatable.setEndCallback(onEnd);

    animatable.animateTo(100.0, tweenSpec(1000));
    advanceFrames(5, 0, NANOSECONDS_PER_FRAME);
    assert!(animatable.isRunning());

    animatable.snapTo(-7.0);
    assert_eq!(animatable.value(), -7.0);
    assert_eq!(animatable.targetValue(), -7.0);
    assert!(!animatable.isRunning());
    assert!(!animatable.hasActiveAnimation());
    let events = recorded.borrow().clone();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, AnimationEndReason::Cancelled);
}

#[test]
fn animatable_stop_keeps_the_value_and_clears_the_velocity() {
    let animatable = animatable(0.0);
    animatable.animateTo(100.0, tweenSpec(1000));
    advanceFrames(10, 0, NANOSECONDS_PER_FRAME);
    let stopped = animatable.value();
    assert!(stopped > 0.0 && stopped < 100.0, "stopped = {stopped}");
    assert!(animatable.velocity() > 0.0);

    animatable.stop();
    assert_eq!(animatable.value(), stopped);
    assert_eq!(animatable.velocity(), 0.0);
    assert_eq!(animatable.velocityVector().value(), 0.0);
    assert!(!animatable.isRunning());
    // stop 之后不再有帧回调。
    advanceFrames(10, 1_000_000_000_000, NANOSECONDS_PER_FRAME);
    assert_eq!(animatable.value(), stopped);
}

#[test]
fn animatable_interrupt_keeps_the_momentum() {
    let animatable = animatable(0.0);
    animatable.animateTo(100.0, tweenSpec(1000));
    advanceFrames(10, 0, NANOSECONDS_PER_FRAME);
    let value = animatable.value();
    let velocity = animatable.velocity();
    assert!(velocity > 50.0, "velocity = {velocity}");

    animatable.interrupt();
    assert_eq!(animatable.value(), value);
    assert_eq!(animatable.velocity(), velocity);
    assert!(!animatable.isRunning());
    assert!(!animatable.hasActiveAnimation());

    // 打断后继续跑弹簧，动量作为初始速度被带入。
    let spec = spring::<f32>(DAMPING_RATIO_NO_BOUNCY, STIFFNESS_MEDIUM, None);
    animatable.animateToWith(100.0, spec, None, None);
    assert!(animatable.isRunning());
    advanceFrames(5, 10 * NANOSECONDS_PER_FRAME, NANOSECONDS_PER_FRAME);
    assert!(animatable.value() >= value, "momentum was lost");
}

#[test]
fn animatable_restarting_cancels_the_previous_animation() {
    let animatable = animatable(0.0);
    let (onEnd, recorded) = endRecorder();
    animatable.setEndCallback(onEnd);

    animatable.animateTo(100.0, tweenSpec(1000));
    advanceFrames(5, 0, NANOSECONDS_PER_FRAME);
    animatable.animateTo(-50.0, tweenSpec(100));
    let events = recorded.borrow().clone();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, AnimationEndReason::Cancelled);
    assert_eq!(animatable.targetValue(), -50.0);

    advanceFrames(20, 5 * NANOSECONDS_PER_FRAME, NANOSECONDS_PER_FRAME);
    assert_eq!(animatable.value(), -50.0);
    let events = recorded.borrow().clone();
    assert_eq!(events.len(), 2);
    assert_eq!(events[1].0, AnimationEndReason::Finished);
}

#[test]
fn animatable_bounds_reached_ends_the_animation_early() {
    let animatable = animatable(0.0);
    let (onEnd, recorded) = endRecorder();
    animatable.setEndCallback(onEnd);
    animatable.updateBounds(Some(-1000.0), Some(50.0));
    assert_eq!(animatable.lowerBound(), Some(-1000.0));
    assert_eq!(animatable.upperBound(), Some(50.0));

    animatable.animateTo(100.0, tweenSpec(1000));
    advanceFrames(40, 0, NANOSECONDS_PER_FRAME);
    assert_eq!(animatable.value(), 50.0);
    assert!(!animatable.isRunning());
    let events = recorded.borrow().clone();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, AnimationEndReason::BoundReached);
    assert_eq!(events[0].1, 50.0);

    // 空闲状态下收紧边界会立刻夹紧当前值。
    animatable.updateBounds(None, Some(20.0));
    assert_eq!(animatable.value(), 20.0);
}

#[test]
fn animatable_snap_to_respects_the_bounds() {
    let animatable = animatable(0.0);
    animatable.updateBounds(Some(0.0), Some(10.0));
    animatable.snapTo(100.0);
    assert_eq!(animatable.value(), 10.0);
    animatable.snapTo(-5.0);
    assert_eq!(animatable.value(), 0.0);
}

#[test]
fn animatable_rejects_inverted_bounds() {
    let animatable = animatable(0.0);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        animatable.updateBounds(Some(10.0), Some(5.0));
    }));
    assert!(result.is_err());
}

#[test]
fn animatable_finish_now_jumps_to_the_end_of_the_current_animation() {
    let animatable = animatable(0.0);
    let (onEnd, recorded) = endRecorder();
    animatable.setEndCallback(onEnd);
    animatable.animateTo(80.0, tweenSpec(1000));
    advanceFrames(3, 0, NANOSECONDS_PER_FRAME);
    assert!(animatable.value() < 80.0);

    animatable.finishNow();
    assert_eq!(animatable.value(), 80.0);
    assert!(!animatable.isRunning());
    let events = recorded.borrow().clone();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].0, AnimationEndReason::Finished);
}

#[test]
fn animatable_as_state_tracks_the_value() {
    let animatable = animatable(0.0);
    let state = animatable.asState();
    assert_eq!(state.get(), 0.0);
    animatable.animateTo(100.0, tweenSpec(100));
    advanceFrames(10, 0, NANOSECONDS_PER_FRAME);
    assert_eq!(state.get(), animatable.value());
    assert!(state.get() > 0.0);
}

#[test]
fn animatable_decay_glides_until_it_settles() {
    let animatable = animatable(0.0);
    let (onEnd, recorded) = endRecorder();
    animatable.setEndCallback(onEnd);

    let handle = animatable.animateDecay(2000.0, exponentialDecayDefaults());
    assert!(animatable.isRunning());
    advanceFrames(5, 0, NANOSECONDS_PER_FRAME);
    let first = animatable.value();
    assert!(first > 0.0, "value = {first}");
    assert!(animatable.targetValue() > first);

    advanceFrames(200, 5 * NANOSECONDS_PER_FRAME, NANOSECONDS_PER_FRAME);
    let settled = animatable.value();
    assert!(settled >= first);
    if animatable.isRunning() {
        animatable.finishNow();
    }
    assert!(!animatable.isRunning());
    assert!(!handle.isActive());
    assert!(
        (animatable.value() - animatable.targetValue()).abs() <= 1.0,
        "value = {}, target = {}",
        animatable.value(),
        animatable.targetValue()
    );
    let events = recorded.borrow().clone();
    assert_eq!(events.last().map(|event| event.0), Some(AnimationEndReason::Finished));
}

// ---------------------------------------------------------------------------------------------
// DeferredTargetAnimation
// ---------------------------------------------------------------------------------------------

#[test]
fn deferred_target_animation_applies_the_first_target_at_once() {
    let deferred = DeferredTargetAnimation::new(f32Converter());
    assert!(deferred.isIdle());
    assert_eq!(deferred.value(), None);
    assert_eq!(deferred.pendingTarget(), None);

    let applied = deferred.updateTarget(30.0, tweenSpec(1000));
    // 首个目标即初始值，不会播放动画，对齐 Kotlin 的懒建 `Animatable`。
    assert_eq!(applied, 30.0);
    assert_eq!(deferred.value(), Some(30.0));
    assert_eq!(deferred.target(), Some(30.0));
    assert_eq!(deferred.pendingTarget(), Some(30.0));
    assert!(deferred.isIdle());
}

#[test]
fn deferred_target_animation_animates_later_targets() {
    let deferred = DeferredTargetAnimation::new(f32Converter());
    deferred.updateTarget(0.0, tweenSpec(1000));
    let animatable = deferred.animatable().expect("animatable created on first target");

    let value = deferred.updateTarget(100.0, tweenSpec(1000));
    assert_eq!(value, 0.0);
    assert!(!deferred.isIdle());
    assert!(animatable.isRunning());

    advanceFrames(80, 0, NANOSECONDS_PER_FRAME);
    assert_eq!(deferred.value(), Some(100.0));
    assert!(deferred.isIdle());

    // 重复设置同一目标不会重启动画。
    deferred.updateTarget(100.0, tweenSpec(1000));
    assert!(deferred.isIdle());

    deferred.updateTarget(200.0, tweenSpec(1000));
    assert!(!deferred.isIdle());
    deferred.cancel();
    assert!(deferred.isIdle());
}

// ---------------------------------------------------------------------------------------------
// InfiniteTransition
// ---------------------------------------------------------------------------------------------

#[test]
fn infinite_transition_loops_until_it_is_removed() {
    let transition = InfiniteTransition::new("pulse");
    assert_eq!(transition.label(), "pulse");
    let spec = infiniteRepeatable(
        tween::<f32>(1000, 0, LINEAR_EASING),
        RepeatMode::Restart,
        StartOffset::default(),
    );
    let state = InfiniteAnimationState::new(
        &transition,
        0.0,
        1.0,
        f32Converter(),
        spec,
        "alpha",
    );
    transition.addAnimation(state.node());
    assert_eq!(transition.animations().len(), 1);
    assert!(transition.isRunning());

    // 首帧把播放时间基准对齐到 0。
    transition.onFrame(0);
    assert_eq!(state.value(), 0.0);
    transition.onFrame(500 * MS);
    assert!((state.value() - 0.5).abs() < 1e-3, "value = {}", state.value());
    // 无限规格不会结束：第二轮从头开始。
    transition.onFrame(1500 * MS);
    assert!((state.value() - 0.5).abs() < 1e-3, "value = {}", state.value());
    assert!(!state.isFinished());
    assert!(transition.isRunning());

    transition.removeAnimation(state.token());
    assert!(transition.animations().is_empty());
}

#[test]
fn infinite_transition_skip_to_end_restarts_on_the_next_frame() {
    let transition = InfiniteTransition::new("blink");
    let spec = infiniteRepeatable(
        tween::<f32>(1000, 0, LINEAR_EASING),
        RepeatMode::Restart,
        StartOffset::default(),
    );
    let state = InfiniteAnimationState::new(&transition, 0.0, 1.0, f32Converter(), spec, "t");
    transition.addAnimation(state.node());
    transition.onFrame(400 * MS);
    assert!((state.value() - 0.4).abs() < 1e-3);

    // durationScale == 0 的等价路径：直接跳到终点，下一帧重新计时。
    state.skipToEnd();
    assert_eq!(state.value(), 1.0);
    transition.onFrame(500 * MS);
    assert_eq!(state.value(), 0.0);
    transition.onFrame(900 * MS);
    assert!((state.value() - 0.4).abs() < 1e-3, "value = {}", state.value());

    state.updateValues(0.0, 2.0, tweenSpec(1000));
    assert!(state.sameInitial(&0.0) && state.sameTarget(&2.0));
    assert!(!state.sameTarget(&1.0));
    transition.onFrame(1400 * MS);
    // 换成非无限规格后跑完即停。
    transition.onFrame(3000 * MS);
    assert!(state.isFinished());
    assert!(!transition.isRunning());
}
