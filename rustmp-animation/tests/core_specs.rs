//! `animation-core` 算法层单测：easing / spec / vectorized / spring 预估 / decay / fling。
//!
//! 这些用例不进入组合，纯函数式断言，对应 Kotlin 侧 `AnimationsCoreTest` 中
//! 不依赖 `ComposeRule` 的那一部分。
#![allow(non_snake_case)]

use std::rc::Rc;

use rustmp_animation::prelude::*;

/// `AnimationConstants.MillisToNanos`。
const MS: i64 = 1_000_000;

fn f32Converter() -> ConverterRef<f32> {
    Rc::new(FloatVectorConverter)
}

fn i32Converter() -> ConverterRef<i32> {
    Rc::new(IntVectorConverter)
}

fn near(actual: f32, expected: f32, tolerance: f32) -> bool {
    (actual - expected).abs() <= tolerance
}

// ---------------------------------------------------------------------------------------------
// Easing
// ---------------------------------------------------------------------------------------------

#[test]
fn easing_endpoints_are_exact() {
    for easing in [
        LINEAR_EASING,
        FAST_OUT_SLOW_IN_EASING,
        FAST_OUT_LINEAR_IN_EASING,
        LINEAR_OUT_SLOW_IN_EASING,
        EASE,
        EASE_IN,
        EASE_OUT,
        EASE_IN_OUT,
        EASE_IN_BOUNCE,
        EASE_OUT_BOUNCE,
        EASE_IN_OUT_BOUNCE,
        EASE_IN_ELASTIC,
        EASE_OUT_ELASTIC,
        EASE_IN_OUT_ELASTIC,
    ] {
        assert_eq!(easing.transform(0.0), 0.0, "{:?} at 0", easing);
        assert_eq!(easing.transform(1.0), 1.0, "{:?} at 1", easing);
    }
    // 只有 cubic-bezier 家族在 `transform` 里显式夹紧越界输入；Linear 直接透传，
    // Elastic / Bounce 按公式外推，均对齐 Kotlin 的实现。
    for easing in [
        FAST_OUT_SLOW_IN_EASING,
        FAST_OUT_LINEAR_IN_EASING,
        LINEAR_OUT_SLOW_IN_EASING,
        EASE,
        EASE_IN,
        EASE_OUT,
        EASE_IN_OUT,
    ] {
        assert_eq!(easing.transform(-1.0), 0.0, "{:?} below range", easing);
        assert_eq!(easing.transform(2.0), 1.0, "{:?} above range", easing);
    }
    assert_eq!(LINEAR_EASING.transform(-1.0), -1.0);
    assert_eq!(LINEAR_EASING.transform(2.0), 2.0);
    // Bounce 曲线在 [0,1] 内始终有界。
    for easing in [EASE_IN_BOUNCE, EASE_OUT_BOUNCE, EASE_IN_OUT_BOUNCE] {
        for step in 0..=50 {
            let value = easing.transform(step as f32 / 50.0);
            assert!(value >= -0.001 && value <= 1.001, "{:?} out of range", easing);
        }
    }
    // Elastic 按定义会过冲（与 Kotlin 一致），只要求数值有限。
    for easing in [EASE_IN_ELASTIC, EASE_OUT_ELASTIC, EASE_IN_OUT_ELASTIC] {
        for step in 0..=50 {
            assert!(easing.transform(step as f32 / 50.0).is_finite());
        }
    }
    assert!(EASE_IN_ELASTIC.transform(0.8) < 0.0);
    assert!(EASE_OUT_ELASTIC.transform(0.1) > 1.0);
}

#[test]
fn cubic_bezier_matches_linear_on_identity_curve() {
    let easing = Easing::cubicBezier(0.0, 0.0, 1.0, 1.0);
    for step in 0..=20 {
        let fraction = step as f32 / 20.0;
        assert!(
            near(easing.transform(fraction), fraction, 0.01),
            "identity bezier deviates at {fraction}: {}",
            easing.transform(fraction)
        );
    }
}

#[test]
fn duration_based_easings_are_monotonic_and_bounded() {
    // Material 的两条主力曲线在 [0,1] 上单调不减且落在 [0,1] 内。
    for easing in [FAST_OUT_SLOW_IN_EASING, LINEAR_OUT_SLOW_IN_EASING, EASE_OUT] {
        let mut previous = 0.0f32;
        for step in 0..=100 {
            let fraction = step as f32 / 100.0;
            let value = easing.transform(fraction);
            assert!(value >= -0.001 && value <= 1.001, "{:?} out of range", easing);
            assert!(value + 0.001 >= previous, "{:?} not monotonic", easing);
            previous = value;
        }
    }
    // fast-out-slow-in 前半程跑得更快：0.35 处已经接近中点。
    assert!(FAST_OUT_SLOW_IN_EASING.transform(0.35) > 0.35);
}

#[test]
fn easing_from_fn_wraps_custom_curve() {
    let easing = Easing::fromFn(|fraction| fraction * fraction);
    assert!(near(easing.transform(0.5), 0.25, 1e-6));
    assert_eq!(easing.transform(0.0), 0.0);
    assert_eq!(easing.transform(1.0), 1.0);
}

#[test]
fn path_easing_requires_open_covering_curve() {
    let mut line = Path::new();
    line.moveTo(0.0, 0.0).lineTo(1.0, 1.0);
    let easing = PathEasing::new(line.clone());
    assert!(easing.isValid());
    assert!(near(easing.transform(0.5), 0.5, 0.01));

    // 闭合路径不能当作缓动曲线，对齐 Kotlin 的 requirePrecondition。
    let mut closed = Path::new();
    closed.moveTo(0.0, 0.0).lineTo(1.0, 1.0).close();
    assert!(closed.isClosed());
    assert!(!PathEasing::new(closed).isValid());

    // 通过 `Easing::fromPath` 走同一条路径。
    let viaEasing = Easing::fromPath(line);
    assert!(near(viaEasing.transform(0.25), 0.25, 0.01));
}

// ---------------------------------------------------------------------------------------------
// AnimationSpec -> Animation
// ---------------------------------------------------------------------------------------------

#[test]
fn tween_is_linear_and_bounded_by_duration() {
    let spec: AnimationSpec<f32> = tween(1000, 0, LINEAR_EASING);
    let animation = TargetBasedAnimation::new(&spec, f32Converter(), 0.0, 100.0, None);

    assert_eq!(animation.durationNanos(), 1000 * MS);
    assert_eq!(animation.durationMillis(), 1000);
    assert!(!animation.isInfinite());
    assert_eq!(animation.targetValue(), 100.0);
    assert_eq!(animation.getValueFromNanos(0), 0.0);
    assert!(near(animation.getValueFromNanos(250 * MS), 25.0, 1e-3));
    assert!(near(animation.getValueFromNanos(500 * MS), 50.0, 1e-3));
    // 终点之后恒等于目标值（`isFinishedFromNanos` 走 target 分支）。
    assert!(animation.isFinishedFromNanos(1000 * MS));
    assert_eq!(animation.getValueFromNanos(1500 * MS), 100.0);
    assert_eq!(animation.getValueFromNanos(1000 * MS), 100.0);
}

#[test]
fn tween_delay_holds_initial_value_and_extends_duration() {
    let spec: AnimationSpec<f32> = tween(200, 100, LINEAR_EASING);
    let animation = TargetBasedAnimation::new(&spec, f32Converter(), 10.0, 20.0, None);

    assert_eq!(animation.durationNanos(), 300 * MS);
    assert_eq!(animation.getValueFromNanos(50 * MS), 10.0);
    assert_eq!(animation.getValueFromNanos(100 * MS), 10.0);
    assert!(near(animation.getValueFromNanos(200 * MS), 15.0, 1e-3));
    assert_eq!(animation.getValueFromNanos(300 * MS), 20.0);
}

#[test]
fn tween_velocity_is_finite_difference_of_the_curve() {
    // 0 -> 100 用时 1000ms：线性速度 = 100/1s = 100 单位/秒。
    let spec: AnimationSpec<f32> = tween(1000, 0, LINEAR_EASING);
    let animation = TargetBasedAnimation::new(&spec, f32Converter(), 0.0, 100.0, None);
    let velocity = animation.getVelocityFromNanos(500 * MS);
    assert!(near(velocity, 100.0, 1.0), "velocity = {velocity}");
    // 播放时间为 0 时保留初始速度，对齐 `FloatTweenSpec.getVelocityFromNanos`。
    assert!(near(animation.getVelocityFromNanos(0), 0.0, 1e-6));
}

#[test]
fn snap_jumps_at_delay() {
    let spec: AnimationSpec<f32> = snap(0);
    let animation = TargetBasedAnimation::new(&spec, f32Converter(), 3.0, 9.0, None);
    assert_eq!(animation.durationNanos(), 0);
    assert_eq!(animation.getValueFromNanos(0), 9.0);

    let delayed: AnimationSpec<f32> = snap(120);
    let animation = TargetBasedAnimation::new(&delayed, f32Converter(), 3.0, 9.0, None);
    assert_eq!(animation.durationNanos(), 120 * MS);
    assert_eq!(animation.getValueFromNanos(119 * MS), 3.0);
    assert_eq!(animation.getValueFromNanos(120 * MS), 9.0);
}

#[test]
fn spring_converges_and_reports_finite_duration() {
    let spec: AnimationSpec<f32> = spring(DAMPING_RATIO_NO_BOUNCY, STIFFNESS_MEDIUM, None);
    let animation = TargetBasedAnimation::new(&spec, f32Converter(), 0.0, 100.0, None);

    assert_eq!(animation.getValueFromNanos(0), 0.0);
    assert!(animation.durationNanos() > 0);
    // 无碰撞弹簧不越过终点，且最终停在目标值。
    let mut previous = 0.0f32;
    for step in 0..=20 {
        let value = animation.getValueFromNanos(step * animation.durationNanos() / 20);
        assert!(value <= 100.0 + 1e-3, "overshoot: {value}");
        assert!(value + 1e-3 >= previous);
        previous = value;
    }
    assert!(near(animation.getValueFromNanos(animation.durationNanos()), 100.0, 1.0));
    // 弹簧的末速度按定义为 0。
    assert_eq!(animation.animationSpec().getEndVelocity(
        &AnimationVector1D(0.0),
        &AnimationVector1D(100.0),
        &AnimationVector1D(0.0),
    ).value(), 0.0);
}

#[test]
fn spring_with_zero_damping_never_settles() {
    // 对齐 `estimateAnimationDuration*` 的 `dampingRatio == 0` 分支。
    let millis = estimateAnimationDurationMillis(STIFFNESS_MEDIUM, 0.0, 0.0, 100.0, 1e-2);
    assert_eq!(millis, MAX_LONG_MILLIS);
    let nanos = estimateAnimationDurationNanos(STIFFNESS_MEDIUM, 0.0, 0.0, 100.0, 1e-2);
    assert_eq!(nanos, MAX_LONG_MILLIS * MS);

    // 位移与速度均为 0 时无需时间即已静止。
    let settled = estimateAnimationDurationMillis(STIFFNESS_MEDIUM, 1.0, 0.0, 0.0, 1e-2);
    assert_eq!(settled, 0);
}

#[test]
fn spring_duration_grows_with_distance_and_loosens_with_stiffness() {
    let soft = estimateAnimationDurationMillis(STIFFNESS_LOW, DAMPING_RATIO_NO_BOUNCY, 0.0, 100.0, 1e-2);
    let stiff = estimateAnimationDurationMillis(STIFFNESS_HIGH, DAMPING_RATIO_NO_BOUNCY, 0.0, 100.0, 1e-2);
    assert!(stiff < soft, "stiff={stiff} soft={soft}");

    let short = estimateAnimationDurationMillis(STIFFNESS_MEDIUM, DAMPING_RATIO_NO_BOUNCY, 0.0, 10.0, 1e-2);
    let long = estimateAnimationDurationMillis(STIFFNESS_MEDIUM, DAMPING_RATIO_NO_BOUNCY, 0.0, 1000.0, 1e-2);
    assert!(short < long, "short={short} long={long}");

    // 质量版本与 stiffness/dampingRatio 版本在 mass=1 时一致。
    let viaMass = estimateAnimationDurationMillisWithMass(
        STIFFNESS_MEDIUM as f64,
        2.0 * (STIFFNESS_MEDIUM as f64).sqrt(),
        1.0,
        0.0,
        100.0,
        1e-2,
    );
    let viaRatio = estimateAnimationDurationMillisF64(STIFFNESS_MEDIUM as f64, 1.0, 0.0, 100.0, 1e-2);
    assert!((viaMass - viaRatio).abs() <= 1, "{viaMass} vs {viaRatio}");
}

#[test]
fn keyframes_hit_declared_values() {
    let spec: AnimationSpec<f32> = keyframes::<f32>()
        .withDuration(1000)
        .valueAt(50.0, 500)
        .valueAt(100.0, 1000)
        .build();
    let animation = TargetBasedAnimation::new(&spec, f32Converter(), 0.0, 100.0, None);

    assert_eq!(animation.durationNanos(), 1000 * MS);
    assert!(near(animation.getValueFromNanos(0), 0.0, 1e-3));
    assert!(near(animation.getValueFromNanos(500 * MS), 50.0, 1e-2));
    assert!(near(animation.getValueFromNanos(250 * MS), 25.0, 1e-2));
    assert!(near(animation.getValueFromNanos(1000 * MS), 100.0, 1e-2));
}

#[test]
fn keyframes_honour_per_segment_easing() {
    // 关键帧上的 easing 作用于「从该帧开始」的那一段，
    // 对齐 Kotlin 的 `keyframeAt(timeMin)?.easing ?: defaultEasing` 取法。
    let linear: AnimationSpec<f32> = keyframes::<f32>()
        .withDuration(1000)
        .valueAt(50.0, 500)
        .valueAt(100.0, 1000)
        .build();
    let eased: AnimationSpec<f32> = keyframes::<f32>()
        .withDuration(1000)
        .valueAtWithEasing(50.0, 500, EASE_IN)
        .valueAt(100.0, 1000)
        .build();
    let linearAnimation = TargetBasedAnimation::new(&linear, f32Converter(), 0.0, 100.0, None);
    let easedAnimation = TargetBasedAnimation::new(&eased, f32Converter(), 0.0, 100.0, None);

    // 首段用默认线性，两者一致。
    assert!(near(linearAnimation.getValueFromNanos(250 * MS), 25.0, 1e-2));
    assert!(near(easedAnimation.getValueFromNanos(250 * MS), 25.0, 1e-2));
    // 次段用 EASE_IN：中点落后于线性值 75。
    let linearAt750 = linearAnimation.getValueFromNanos(750 * MS);
    let easedAt750 = easedAnimation.getValueFromNanos(750 * MS);
    assert!(near(linearAt750, 75.0, 1e-2), "linear = {linearAt750}");
    assert!(
        easedAt750 > 50.0 && easedAt750 < linearAt750,
        "eased = {easedAt750}"
    );
    // 命中声明帧时直接返回声明值。
    assert!(near(easedAnimation.getValueFromNanos(500 * MS), 50.0, 1e-6));
}

#[test]
fn keyframes_with_spline_passes_through_all_anchors() {
    let spec: AnimationSpec<f32> = keyframes::<f32>()
        .withDuration(900)
        .valueAt(10.0, 0)
        .valueAt(80.0, 300)
        .valueAt(20.0, 600)
        .valueAt(10.0, 900)
        .buildSpline(None);
    let animation = TargetBasedAnimation::new(&spec, f32Converter(), 10.0, 10.0, None);
    assert!(near(animation.getValueFromNanos(300 * MS), 80.0, 1.0));
    assert!(near(animation.getValueFromNanos(600 * MS), 20.0, 1.0));
    assert!(near(animation.getValueFromNanos(900 * MS), 10.0, 1.0));
}

#[test]
fn repeatable_counts_iterations() {
    let inner: AnimationSpec<f32> = tween(100, 0, LINEAR_EASING);
    let spec = repeatable(3, inner, RepeatMode::Restart, StartOffset::default());
    let animation = TargetBasedAnimation::new(&spec, f32Converter(), 0.0, 100.0, None);

    assert_eq!(animation.durationNanos(), 300 * MS);
    // 每轮结束回到起点重新开始。
    assert!(near(animation.getValueFromNanos(99 * MS), 99.0, 1.5));
    assert!(near(animation.getValueFromNanos(150 * MS), 50.0, 1.5));
    assert!(near(animation.getValueFromNanos(250 * MS), 50.0, 1.5));
}

#[test]
fn repeatable_reverse_folds_the_playback() {
    let spec: AnimationSpec<f32> = repeatable(
        2,
        tween(200, 0, LINEAR_EASING),
        RepeatMode::Reverse,
        StartOffset::default(),
    );
    let animation = TargetBasedAnimation::new(&spec, f32Converter(), 0.0, 100.0, None);
    assert_eq!(animation.durationNanos(), 400 * MS);
    // 第二轮是反向播放：t=300ms 落在反向的中点。
    assert!(near(animation.getValueFromNanos(300 * MS), 50.0, 1.5));
    assert!(near(animation.getValueFromNanos(200 * MS), 100.0, 1.5));
}

#[test]
fn repeatable_start_offset_delays_or_fast_forwards() {
    let delayed: AnimationSpec<f32> = repeatable(
        2,
        tween(100, 0, LINEAR_EASING),
        RepeatMode::Restart,
        StartOffset::new(50, StartOffsetType::Delay),
    );
    let animation = TargetBasedAnimation::new(&delayed, f32Converter(), 0.0, 100.0, None);
    // 总时长 = 2 * 100 - (-50)
    assert_eq!(animation.durationNanos(), 250 * MS);
    assert!(near(animation.getValueFromNanos(25 * MS), 0.0, 1e-3));

    let forwarded: AnimationSpec<f32> = repeatable(
        2,
        tween(100, 0, LINEAR_EASING),
        RepeatMode::Restart,
        StartOffset::new(50, StartOffsetType::FastForward),
    );
    let animation = TargetBasedAnimation::new(&forwarded, f32Converter(), 0.0, 100.0, None);
    assert_eq!(animation.durationNanos(), 150 * MS);
    assert!(near(animation.getValueFromNanos(0), 50.0, 1.5));
}

#[test]
fn infinite_repeatable_never_finishes() {
    let spec: AnimationSpec<f32> = infiniteRepeatable(
        tween(100, 0, LINEAR_EASING),
        RepeatMode::Restart,
        StartOffset::default(),
    );
    assert!(spec.isInfinite());
    let animation = TargetBasedAnimation::new(&spec, f32Converter(), 0.0, 100.0, None);
    assert!(animation.isInfinite());
    // 无限动画不会因为播放时间超过某个时长而被判结束。
    assert!(!animation.isFinishedFromNanos(10_000 * MS));
    assert!(near(animation.getValueFromNanos(1050 * MS), 50.0, 1.5));

    // 0 时长的内层规格会被拒绝，对齐 Kotlin 的 init 断言。
    let result = std::panic::catch_unwind(|| {
        let zero: AnimationSpec<f32> = tween(0, 0, LINEAR_EASING);
        let _ = infiniteRepeatable(zero, RepeatMode::Restart, StartOffset::default());
    });
    assert!(result.is_err());
}

#[test]
fn delayed_wraps_any_spec() {
    let spec: AnimationSpec<f32> = delayed(tween(100, 0, LINEAR_EASING), 400 * MS);
    let animation = TargetBasedAnimation::new(&spec, f32Converter(), 0.0, 100.0, None);
    assert_eq!(animation.durationNanos(), 500 * MS);
    assert_eq!(animation.getValueFromNanos(300 * MS), 0.0);
    assert!(near(animation.getValueFromNanos(450 * MS), 50.0, 1.5));
}

#[test]
fn interruption_aware_spec_exposes_the_interrupt_curve() {
    let spec: AnimationSpec<f32> = interruptionAware(
        tween(1000, 0, LINEAR_EASING),
        spring::<f32>(DAMPING_RATIO_NO_BOUNCY, STIFFNESS_HIGH, None),
    );
    assert!(!spec.isInfinite());
    let interruption = spec.interruptionSpec().expect("an interruption spec");
    match interruption {
        AnimationSpec::Spring(inner) => {
            assert_eq!(inner.dampingRatio, DAMPING_RATIO_NO_BOUNCY);
            assert_eq!(inner.stiffness, STIFFNESS_HIGH);
        }
        _ => panic!("expected the spring interruption spec"),
    }
    // `defaultInterruptionSpec` 是不带 self 的关联函数：兜底永远是默认弹簧。
    match AnimationSpec::<f32>::defaultInterruptionSpec() {
        AnimationSpec::Spring(inner) => {
            assert_eq!(inner.dampingRatio, SpringSpec::<f32>::default().dampingRatio);
            assert_eq!(inner.stiffness, SpringSpec::<f32>::default().stiffness);
        }
        _ => panic!("the default interruption spec must be a spring"),
    }
    // 非打断规格读不到 `interruptionSpec`。
    let plain: AnimationSpec<f32> = tween(100, 0, LINEAR_EASING);
    assert!(plain.interruptionSpec().is_none());
}

#[test]
fn arc_spec_bends_the_path_without_overshoot() {
    // 二维向量的弧线运动：端点精确，中点位于线段上方（ARC_ABOVE）。
    let converter = Rc::new(OffsetVectorConverter);
    let spec: AnimationSpec<Offset> = arc(ARC_ABOVE, 1000, 0, LINEAR_EASING);
    let animation = TargetBasedAnimation::new(
        &spec,
        converter,
        Offset::new(0.0, 0.0),
        Offset::new(100.0, 100.0),
        None,
    );
    assert_eq!(animation.durationNanos(), 1000 * MS);
    let start = animation.getValueFromNanos(0);
    let mid = animation.getValueFromNanos(500 * MS);
    let end = animation.getValueFromNanos(1000 * MS);
    assert!(near(start.x, 0.0, 1e-3) && near(start.y, 0.0, 1e-3), "{start:?}");
    assert!(near(end.x, 100.0, 0.5) && near(end.y, 100.0, 0.5), "{end:?}");
    assert!(mid.x.is_finite() && mid.y.is_finite());
    assert!(mid.x > 0.0 && mid.x < 100.0, "mid.x = {}", mid.x);
    // ARC_ABOVE：屏幕坐标 y 向下，弧线落在 y=x 直线「上方」即 y 更小。
    assert!(mid.y + 1e-3 <= mid.x, "arc not above the diagonal: {mid:?}");
    // ARC_BELOW 与 ARC_LINEAR 分别给出对称的两侧与纯线性。
    let below = TargetBasedAnimation::new(
        &arc::<Offset>(ARC_BELOW, 1000, 0, LINEAR_EASING),
        Rc::new(OffsetVectorConverter),
        Offset::new(0.0, 0.0),
        Offset::new(100.0, 100.0),
        None,
    )
    .getValueFromNanos(500 * MS);
    assert!(below.y >= mid.x - 1e-3 && below.y > mid.y, "below = {below:?}");
    let straight = TargetBasedAnimation::new(
        &arc::<Offset>(ARC_LINEAR, 1000, 0, LINEAR_EASING),
        Rc::new(OffsetVectorConverter),
        Offset::new(0.0, 0.0),
        Offset::new(100.0, 100.0),
        None,
    )
    .getValueFromNanos(500 * MS);
    assert!(near(straight.x, 50.0, 1.0) && near(straight.y, 50.0, 1.0), "{straight:?}");
}

#[test]
fn vectorized_specs_are_reusable_across_dimensions() {
    let converter = Rc::new(RectVectorConverter);
    let spec: AnimationSpec<Rect> = tween(500, 0, LINEAR_EASING);
    let animation = TargetBasedAnimation::new(
        &spec,
        converter,
        Rect::new(0.0, 0.0, 10.0, 20.0),
        Rect::new(100.0, 200.0, 110.0, 220.0),
        None,
    );
    let value = animation.getValueFromNanos(250 * MS);
    assert!(near(value.left, 50.0, 0.5), "left = {}", value.left);
    assert!(near(value.top, 100.0, 0.5));
    // 宽度/高度差保持不变。
    assert!(near(value.width(), 10.0, 1.0));
    assert!(near(value.height(), 20.0, 1.0));
}

#[test]
fn int_converter_rounds_vector_values() {
    let spec: AnimationSpec<i32> = tween(1000, 0, LINEAR_EASING);
    let animation = TargetBasedAnimation::new(&spec, i32Converter(), 0, 10, None);
    assert_eq!(animation.getValueFromNanos(500 * MS), 5);
    assert_eq!(animation.getValueFromNanos(300 * MS), 3);
}

// ---------------------------------------------------------------------------------------------
// Vectorized helpers
// ---------------------------------------------------------------------------------------------

#[test]
fn clamp_play_time_helpers_match_kotlin() {
    assert_eq!(clampPlayTimeMillis(1200, 200, 500), 500);
    assert_eq!(clampPlayTimeMillis(100, 200, 500), 0);
    assert_eq!(clampPlayTimeMillis(400, 200, 500), 200);
    assert_eq!(clampPlayTimeNanos(400 * MS, 200, 500), 200 * MS);
    assert_eq!(clampPlayTimeNanos(0, 0, 0), 0);
}

#[test]
fn vectorized_tween_reports_duration_based_metadata() {
    let spec = VectorizedTweenSpec::new(300, 50, FAST_OUT_SLOW_IN_EASING);
    assert!(spec.isDurationBased());
    assert_eq!(spec.durationMillis(), 300);
    assert_eq!(spec.delayMillis(), 50);
    assert!(!spec.isInfinite());

    let initial = AnimationVector1D(0.0);
    let target = AnimationVector1D(1.0);
    let velocity = AnimationVector1D(0.0);
    assert_eq!(spec.getDurationNanos(&initial, &target, &velocity), 350 * MS);
    assert_eq!(spec.getDurationMillis(&initial, &target, &velocity), 350);
    // 延迟期间保持起点。
    assert_eq!(spec.getValueFromNanos(20 * MS, &initial, &target, &velocity).value(), 0.0);
}

#[test]
fn animation_vectors_lerp_and_clamp_componentwise() {
    let a = AnimationVector2D(0.0, 10.0);
    let b = AnimationVector2D(100.0, -10.0);
    let mid = a.lerp(&b, 0.5);
    assert_eq!(mid.dimens(), 2);
    assert!(near(mid.v1(), 50.0, 1e-4));
    assert!(near(mid.v2(), 0.0, 1e-4));

    let lower = AnimationVector2D(10.0, 10.0);
    let upper = AnimationVector2D(20.0, 20.0);
    let clamped = b.clampBetween(&lower, &upper);
    assert_eq!(clamped.v1(), 20.0);
    assert_eq!(clamped.v2(), 10.0);
    assert!(!b.allWithin(&lower, &upper));
    assert!(clamped.allWithin(&lower, &upper));

    let mut single = AnimationVector1D(5.0);
    single.set(0, 7.0);
    assert_eq!(single.value(), 7.0);
    single.reset();
    assert_eq!(single.value(), 0.0);
}

#[test]
fn converters_round_trip_for_every_geometry_type() {
    let rect = Rect::new(1.0, 2.0, 5.0, 7.0);
    let vector = RectVectorConverter.convertToVector(&rect);
    assert_eq!(vector.dimens(), 4);
    assert_eq!(RectVectorConverter.convertFromVector(&vector), rect);

    let size = IntSize::new(3, 4);
    let vector = IntSizeVectorConverter.convertToVector(&size);
    assert_eq!(IntSizeVectorConverter.convertFromVector(&vector), size);

    let offset = IntOffset::new(-2, 6);
    let vector = IntOffsetVectorConverter.convertToVector(&offset);
    assert_eq!(IntOffsetVectorConverter.convertFromVector(&vector), offset);

    let point = Offset::new(1.5, -3.25);
    let vector = OffsetVectorConverter.convertToVector(&point);
    assert!(near(vector.x(), 1.5, 1e-6) && near(vector.y(), -3.25, 1e-6));
}

// ---------------------------------------------------------------------------------------------
// SpringSimulation / Decay / Fling
// ---------------------------------------------------------------------------------------------

#[test]
fn spring_simulation_settles_on_final_position() {
    let simulation = SpringSimulation::new(100.0)
        .withStiffness(STIFFNESS_MEDIUM)
        .withDampingRatio(DAMPING_RATIO_NO_BOUNCY);

    // 位移/速度全 0 时保持静止。
    let rest = simulation.updateValuesNanos(100.0, 0.0, 16_666_667);
    assert!(near(rest.value, 100.0, 1e-3), "rest = {rest:?}");
    assert!(near(rest.velocity, 0.0, 1e-3));

    // 从 0 出发，长时间后收敛到静止位置。
    let mut displacement = 0.0f32;
    let mut velocity = 0.0f32;
    for _ in 0..600 {
        let motion = simulation.updateValuesNanos(displacement, velocity, NANOSECONDS_PER_FRAME);
        displacement = motion.value;
        velocity = motion.velocity;
    }
    assert!(near(displacement, 100.0, 0.5), "displacement = {displacement}");
    assert!(near(velocity, 0.0, 1.0));
    assert_eq!(simulation.stiffness(), STIFFNESS_MEDIUM);
    assert!(simulation.getAcceleration(0.0, 0.0) > 0.0);
}

#[test]
fn spring_simulation_rejects_non_positive_stiffness() {
    let mut simulation = SpringSimulation::new(0.0);
    let result = std::panic::catch_unwind(move || simulation.setStiffness(0.0));
    assert!(result.is_err());
}

#[test]
fn exponential_decay_moves_with_the_velocity_sign() {
    let spec: DecayAnimationSpec<f32> = exponentialDecayDefaults();
    let animation = DecayAnimation::new(&spec, f32Converter(), 0.0, AnimationVector1D(1000.0));

    assert!(animation.targetValue() > 0.0);
    assert!(animation.durationNanos() > 0);
    assert!(!animation.isInfinite());
    assert!(near(animation.getValueFromNanos(0), 0.0, 1e-3));
    // 单调递增地趋近终点。
    let quarter = animation.getValueFromNanos(animation.durationNanos() / 4);
    let half = animation.getValueFromNanos(animation.durationNanos() / 2);
    assert!(quarter < half && half <= animation.targetValue() + 1.0);
    // 反向速度则反向滑行。
    let backwards = DecayAnimation::new(&spec, f32Converter(), 0.0, AnimationVector1D(-1000.0));
    assert!(backwards.targetValue() < 0.0);
}

#[test]
fn decay_target_value_matches_calculate_target_value() {
    let spec: DecayAnimationSpec<f32> = exponentialDecay(1.0, DEFAULT_DECAY_ABS_VELOCITY_THRESHOLD);
    let byAnimation =
        DecayAnimation::new(&spec, f32Converter(), 25.0, AnimationVector1D(800.0)).targetValue();
    let bySpec = spec.calculateTargetValue(f32Converter().as_ref(), &25.0, &800.0);
    assert!(near(byAnimation, bySpec, 1.0), "{byAnimation} vs {bySpec}");
}

#[test]
fn spline_decay_spec_is_usable_as_animation_spec_target() {
    let density = Density::new(3.0, 1.0);
    let spec: DecayAnimationSpec<f32> = splineBasedDecay(density);
    let animation = DecayAnimation::new(&spec, f32Converter(), 0.0, AnimationVector1D(2000.0));
    assert!(animation.durationNanos() > 0);
    assert!(animation.targetValue() > 0.0);
    // 速度低于阈值时几乎不动。
    let idle = DecayAnimation::new(&spec, f32Converter(), 0.0, AnimationVector1D(0.0));
    assert!(near(idle.targetValue(), 0.0, 1.0));
}

#[test]
fn fling_calculator_grows_with_velocity() {
    let calculator = FlingCalculator::withDensity(Density::new(2.75, 1.0));
    let slow = calculator.flingInfo(1000.0);
    let fast = calculator.flingInfo(8000.0);

    assert!(fast.duration > slow.duration);
    assert!(fast.distance > slow.distance);
    assert!(slow.duration > 0);
    // `distance` 不带符号（对齐 Kotlin），符号在 `position` 里按速度施加。
    let backwards = calculator.flingInfo(-1000.0);
    assert!(backwards.distance > 0.0);
    assert!(near(backwards.distance, slow.distance, 1e-3));
    assert_eq!(backwards.duration, slow.duration);
    assert!(backwards.positionFromNanos(slow.duration / 2) < 0.0);
    assert!(slow.positionFromNanos(slow.duration / 2) > 0.0);
}

#[test]
fn fling_info_position_and_velocity_progress_monotonically() {
    let calculator = FlingCalculator::withDensity(Density::identity());
    let info = calculator.flingInfo(4000.0);

    assert!(info.positionFromNanos(0).abs() <= info.distance.abs() * 1e-3 + 1e-3);
    let middle = info.positionFromNanos(info.duration / 2);
    let end = info.positionFromNanos(info.duration);
    assert!(middle > 0.0 && middle < end, "middle = {middle}, end = {end}");
    // 速度随时间衰减。
    assert!(info.velocityFromNanos(0) > info.velocityFromNanos(info.duration / 2));
    // 毫秒/纳秒两套入口一致。
    assert!(near(info.position(info.duration / MS), end, 1.0));
}

#[test]
fn default_specs_match_kotlin_constants() {
    assert_eq!(DEFAULT_DURATION_MILLIS, 300);
    assert_eq!(STIFFNESS_HIGH, 10_000.0);
    assert_eq!(STIFFNESS_MEDIUM, 1_500.0);
    assert_eq!(STIFFNESS_MEDIUM_LOW, 400.0);
    assert_eq!(STIFFNESS_LOW, 200.0);
    assert_eq!(STIFFNESS_VERY_LOW, 50.0);
    assert_eq!(DAMPING_RATIO_HIGH_BOUNCY, 0.2);
    assert_eq!(DAMPING_RATIO_MEDIUM_BOUNCY, 0.5);
    assert_eq!(DAMPING_RATIO_LOW_BOUNCY, 0.75);
    assert_eq!(DAMPING_RATIO_NO_BOUNCY, 1.0);
    assert_eq!(PX_VISIBILITY_THRESHOLD, 1.0);
    assert_eq!(DP_VISIBILITY_THRESHOLD, 0.4);
    assert_eq!(INT_VISIBILITY_THRESHOLD, 1.0);
    assert_eq!(FLOAT_VISIBILITY_THRESHOLD, 0.01);
    assert_eq!(COLOR_VISIBILITY_THRESHOLD, 1e-6);

    // 默认规格是 tween()，弹簧默认是 NoBouncy/Medium。
    match tweenDefaults::<f32>() {
        AnimationSpec::Tween(spec) => {
            assert_eq!(spec.durationMillis, DEFAULT_DURATION_MILLIS);
            assert_eq!(spec.delay, 0);
            assert_eq!(spec.easing, FAST_OUT_SLOW_IN_EASING);
        }
        other => panic!("unexpected default tween spec: {}", specKind(&other)),
    }
    match springDefaults::<f32>() {
        AnimationSpec::Spring(spec) => {
            assert_eq!(spec.dampingRatio, DAMPING_RATIO_NO_BOUNCY);
            assert_eq!(spec.stiffness, STIFFNESS_MEDIUM);
            assert!(spec.visibilityThreshold.is_none());
        }
        other => panic!("unexpected default spring spec: {}", specKind(&other)),
    }
}

/// `AnimationSpec` 没有 `Debug`，失败信息里只报变体名。
fn specKind<T: Clone + 'static>(spec: &AnimationSpec<T>) -> &'static str {
    match spec {
        AnimationSpec::Tween(_) => "Tween",
        AnimationSpec::Spring(_) => "Spring",
        AnimationSpec::Snap(_) => "Snap",
        AnimationSpec::Keyframes(_) => "Keyframes",
        AnimationSpec::KeyframesWithSpline(_) => "KeyframesWithSpline",
        AnimationSpec::Arc(_) => "Arc",
        AnimationSpec::Repeatable(_) => "Repeatable",
        AnimationSpec::InfiniteRepeatable(_) => "InfiniteRepeatable",
        AnimationSpec::InterruptionAware(_) => "InterruptionAware",
        AnimationSpec::Delayed(_) => "Delayed",
        AnimationSpec::Custom(_) => "Custom",
    }
}
