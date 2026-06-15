//! 对齐 `SeekableTransitionState`：可 scrub 的过渡状态机（不含 UI/Lookahead 接入）。
//!
//! `fraction` 表示从 `currentState` 到 `targetState` 的进度；`animateTo` 用
//! `Animatable<f32>` 在 0..1 上推进，并把每帧值回写到状态，供上层组合重绘。

use std::rc::Rc;

use rustmp_runtime::prelude::{mutableStateOf, MutableState};

use super::animatable::{frameBlock, Animatable, FrameBlock};
use super::easing::FAST_OUT_SLOW_IN_EASING;
use super::spec::{tween, AnimationSpec};
use super::vector::FloatVectorConverter;
use crate::driver::AnimationHandle;

/// 对齐 KMP `SeekableTransitionState<S>`。
pub struct SeekableTransitionState<S: Clone + PartialEq + 'static> {
    currentState: MutableState<S>,
    targetState: MutableState<S>,
    fraction: MutableState<f32>,
    totalDurationNanos: MutableState<i64>,
    fractionAnimatable: Animatable<f32>,
    fractionBlock: FrameBlock<f32>,
}

impl<S: Clone + PartialEq + 'static> Clone for SeekableTransitionState<S> {
    fn clone(&self) -> Self {
        Self {
            currentState: self.currentState,
            targetState: self.targetState,
            fraction: self.fraction,
            totalDurationNanos: self.totalDurationNanos,
            fractionAnimatable: self.fractionAnimatable.clone(),
            fractionBlock: self.fractionBlock.clone(),
        }
    }
}

impl<S: Clone + PartialEq + 'static> SeekableTransitionState<S> {
    pub fn new(initialState: S) -> Self {
        let fraction = mutableStateOf(0.0f32);
        let observed = fraction;
        let animatable = Animatable::new(
            0.0f32,
            Rc::new(FloatVectorConverter) as Rc<dyn crate::core::vector::TwoWayConverter<f32>>,
            Some(0.001f32),
            "SeekableTransitionState.fraction",
        );
        let block = frameBlock(move |scope: &mut super::animatable::AnimationScope<f32>| {
            observed.set(scope.value().clamp(0.0, 1.0));
        });
        Self {
            currentState: mutableStateOf(initialState.clone()),
            targetState: mutableStateOf(initialState),
            fraction,
            totalDurationNanos: mutableStateOf(0),
            fractionAnimatable: animatable,
            fractionBlock: block,
        }
    }

    pub fn currentState(&self) -> S {
        self.currentState.get()
    }

    pub fn targetState(&self) -> S {
        self.targetState.get()
    }

    /// 0..1 的过渡进度；读取登记重组依赖。
    pub fn fraction(&self) -> f32 {
        self.fraction.get()
    }

    pub fn totalDurationNanos(&self) -> i64 {
        self.totalDurationNanos.get()
    }

    pub fn setTotalDurationNanos(&self, nanos: i64) {
        self.totalDurationNanos.set(nanos.max(0));
    }

    /// 对齐 `snapTo`：立即落位到目标状态。
    pub fn snapTo(&self, targetState: S) {
        self.fractionAnimatable.stop();
        self.currentState.set(targetState.clone());
        self.targetState.set(targetState);
        self.fraction.set(0.0);
    }

    /// 对齐 `seekTo`：停在指定进度，不推进动画。
    pub fn seekTo(&self, fraction: f32, targetState: S) {
        self.fractionAnimatable.stop();
        self.targetState.set(targetState);
        self.fraction.set(fraction.clamp(0.0, 1.0));
    }

    /// 对齐 `animateTo`：从当前进度动画到目标状态（tween 规格）。
    pub fn animateTo(&self, targetState: S, durationMillis: i32) -> AnimationHandle {
        self.currentState.set(targetState.clone());
        self.targetState.set(targetState);
        let spec: AnimationSpec<f32> = tween(durationMillis.max(0), 0, FAST_OUT_SLOW_IN_EASING);
        self.fractionAnimatable.snapTo(0.0);
        self.fractionAnimatable.animateToWith(
            1.0,
            spec,
            None,
            Some(self.fractionBlock.clone()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn seek_and_snap_update_states_and_fraction() {
        let _context = ComposeContext::new();
        let state = SeekableTransitionState::new("a");
        assert_eq!(state.currentState(), "a");
        assert_eq!(state.targetState(), "a");
        assert_eq!(state.fraction(), 0.0);

        state.seekTo(0.75, "b");
        assert_eq!(state.targetState(), "b");
        assert!((state.fraction() - 0.75).abs() < 0.001);

        state.setTotalDurationNanos(300_000_000);
        assert_eq!(state.totalDurationNanos(), 300_000_000);

        state.snapTo("c");
        assert_eq!(state.currentState(), "c");
        assert_eq!(state.targetState(), "c");
        assert_eq!(state.fraction(), 0.0);
    }
}
