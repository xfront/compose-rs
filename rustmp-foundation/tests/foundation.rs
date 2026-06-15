//! Foundation 算法层的对外 API 验证（对齐 androidx.compose.foundation）。

use rustmp_foundation::{
    calculateDistanceToDesiredSnapPosition, calculateFinalOffset, calculateNewCurrentPage,
    calculatePagesOffsets, pagerSnapDistanceAtMost, DecayFlingBehavior, ExponentialDecay,
    FinalSnappingItem, Interval, MutableIntervalList, MutatePriority, MutatorMutex, PageInfo,
    PageSize, PagerSnapDistance, ScrollState, ScrollableState, SnapPosition, VelocityTracker1D,
};
use rustmp_runtime::prelude::*;

#[test]
fn snap_and_pager_algorithms_are_public() {
    assert_eq!(SnapPosition::Center.position(200, 100, 0, 0, 0, 1), 50);
    assert_eq!(
        calculateDistanceToDesiredSnapPosition(200, 0, 0, 100, 80, 0, SnapPosition::Center, 1),
        30.0
    );
    assert_eq!(
        calculateFinalOffset(FinalSnappingItem::ClosestItem, -20.0, 8.0),
        8.0
    );

    let pages = [
        PageInfo { index: 0, offset: -120, size: 120 },
        PageInfo { index: 1, offset: 0, size: 120 },
        PageInfo { index: 2, offset: 120, size: 120 },
    ];
    let current = calculateNewCurrentPage(120, &pages, 0, 0, 120, SnapPosition::Start, 3);
    assert_eq!(current.map(|page| page.index), Some(1));
    assert_eq!(calculatePagesOffsets(2, 120, 8, 0, false).len(), 2);
    assert_eq!(PageSize::Fill.calculateMainAxisPageSize(320, 8), 320);
    assert_eq!(
        pagerSnapDistanceAtMost(1).calculateTargetPage(4, 9, 0.0, 120, 0),
        5
    );
}

#[test]
fn interval_list_is_public() {
    let mut list = MutableIntervalList::new();
    list.addInterval(3, "a");
    list.addInterval(2, "b");
    let interval: &Interval<&str> = list.get(3);
    assert_eq!(interval.value, "b");
    let mut seen = Vec::new();
    list.forEach(0, 4, |item| seen.push(item.value));
    assert_eq!(seen, vec!["a", "b"]);
}

#[test]
fn velocity_tracker_is_public() {
    let mut tracker = VelocityTracker1D::new(true);
    tracker.addDataPoint(0, 10.0);
    tracker.addDataPoint(16, 10.0);
    assert!((tracker.calculateVelocity(f32::MAX) - 625.0).abs() < 1.0);
}

#[test]
fn mutator_mutex_priority_is_public() {
    let mutex = MutatorMutex::new();
    let result = mutex.mutate(MutatePriority::UserInput, |guard| {
        assert!(guard.isActive());
        Ok(42)
    });
    assert_eq!(result, Ok(42));
}

#[test]
fn scroll_state_integrates_with_runtime_states() {
    let _context = ComposeContext::new();
    let value = mutableStateOf(0.0_f32);
    let max_value = mutableStateOf(200.0_f32);
    let scrolling = mutableStateOf(false);
    let last_direction = mutableStateOf(None);
    let scroll = ScrollState::new(value, max_value, scrolling, last_direction);

    assert_eq!(scroll.dispatchRawDelta(150.0), 150.0);
    assert_eq!(scroll.value(), 150.0);
    assert!(scroll.canScrollForward());
    assert!(scroll.lastScrolledForward());

    let raw = ScrollableState::new(value, max_value, scrolling, last_direction);
    let decay = ExponentialDecay::default();
    assert_eq!(raw.calculateFlingDistance(500.0, &DecayFlingBehavior, &decay), 250.0);
}
