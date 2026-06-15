//! `rustmp_foundation::pointer` 指针路由层的纯逻辑测试。

use rustmp_foundation::{
    PointerButton, PointerEvent, PointerRegion, PointerRouter, POINTER_DRAG_SLOP,
};

/// 事件简写：过滤出某类事件。
fn events_of(events: &[PointerEvent], name: &str) -> Vec<PointerEvent> {
    events
        .iter()
        .copied()
        .filter(|e| match (e, name) {
            (PointerEvent::Click { .. }, "click") => true,
            (PointerEvent::ContextClick { .. }, "ctx") => true,
            (PointerEvent::DragStart { .. }, "start") => true,
            (PointerEvent::DragMove { .. }, "move") => true,
            (PointerEvent::DragEnd { .. }, "end") => true,
            (PointerEvent::DragCancel { .. }, "cancel") => true,
            (PointerEvent::HoverEnter { .. }, "enter") => true,
            (PointerEvent::HoverExit { .. }, "exit") => true,
            _ => false,
        })
        .collect()
}

#[test]
fn hit_test_prefers_higher_z_then_later_registration() {
    let mut router = PointerRouter::new();
    router.setRegions(vec![
        PointerRegion::new(1, (0.0, 0.0, 100.0, 100.0)),
        PointerRegion::new(2, (0.0, 0.0, 100.0, 100.0)),
        PointerRegion::new(3, (10.0, 10.0, 50.0, 50.0)).withZ(5),
        // 禁用区域不命中。
        PointerRegion::new(4, (0.0, 0.0, 100.0, 100.0)).withZ(9).withEnabled(false),
    ]);
    // z=5 的区域 3 优先。
    assert_eq!(router.hitTest(20.0, 20.0), Some(3));
    // 区域 3 外：同层后注册的区域 2 优先。
    assert_eq!(router.hitTest(5.0, 5.0), Some(2));
    // 全部之外无命中。
    assert_eq!(router.hitTest(200.0, 200.0), None);
    // 矩形右/下边界开区间。
    router.setRegions(vec![PointerRegion::new(1, (0.0, 0.0, 10.0, 10.0))]);
    assert_eq!(router.hitTest(10.0, 5.0), None);
    assert_eq!(router.hitTest(9.9, 5.0), Some(1));
}

#[test]
fn left_click_below_slop_produces_click() {
    let mut router = PointerRouter::new();
    router.setRegions(vec![PointerRegion::new(7, (0.0, 0.0, 50.0, 50.0))]);
    assert!(router.pointerDown(PointerButton::Left, 10.0, 10.0).is_empty());
    // 位移小于阈值的按住移动不产出事件。
    let mid = router.pointerMove(14.0, 12.0);
    assert!(mid.is_empty());
    // 原位抬起 → Click。
    let up = router.pointerUp(PointerButton::Left, 11.0, 10.0);
    let clicks = events_of(&up, "click");
    assert_eq!(clicks.len(), 1);
    assert!(matches!(clicks[0], PointerEvent::Click { region: 7, x: 11.0, y: 10.0 }));
}

#[test]
fn click_cancels_when_released_outside_region() {
    let mut router = PointerRouter::new();
    router.setRegions(vec![PointerRegion::new(1, (0.0, 0.0, 50.0, 50.0))]);
    router.pointerDown(PointerButton::Left, 10.0, 10.0);
    // 抬起在区域外 → 不产出 Click。
    let up = router.pointerUp(PointerButton::Left, 100.0, 100.0);
    assert!(up.is_empty());
}

#[test]
fn drag_above_slop_locks_region_and_esc_cancels() {
    let mut router = PointerRouter::new();
    router.setRegions(vec![
        PointerRegion::new(1, (0.0, 0.0, 50.0, 50.0)),
        PointerRegion::new(2, (60.0, 0.0, 50.0, 50.0)),
    ]);
    router.setDragSlop(4.0);
    router.pointerDown(PointerButton::Left, 10.0, 10.0);
    // 超过阈值：DragStart + DragMove（同帧）。
    let moved = router.pointerMove(20.0, 10.0);
    assert!(matches!(moved[0], PointerEvent::DragStart { region: 1, x: 20.0, y: 10.0 }));
    assert!(matches!(moved[1], PointerEvent::DragMove { region: 1, x: 20.0, y: 10.0 }));
    assert!(router.isDragging());
    // 拖拽锁定区域：指针移出区域仍继续推进（拖出布局浮起依赖此语义）。
    let next = router.pointerMove(200.0, 300.0);
    assert!(matches!(next[0], PointerEvent::DragMove { region: 1, x: 200.0, y: 300.0 }));
    // Esc → DragCancel。
    let esc = router.keyEscape();
    let cancels = events_of(&esc, "cancel");
    assert_eq!(cancels.len(), 1);
    assert!(matches!(cancels[0], PointerEvent::DragCancel { region: 1 }));
    assert!(!router.isDragging());
    // 取消后抬起不产出任何事件。
    assert!(router.pointerUp(PointerButton::Left, 200.0, 300.0).is_empty());
}

#[test]
fn drag_end_on_release() {
    let mut router = PointerRouter::new();
    router.setRegions(vec![PointerRegion::new(5, (0.0, 0.0, 50.0, 50.0))]);
    router.setDragSlop(POINTER_DRAG_SLOP / 2.0);
    router.pointerDown(PointerButton::Left, 10.0, 10.0);
    let moved = router.pointerMove(40.0, 10.0);
    assert_eq!(events_of(&moved, "start").len(), 1);
    // 抬起 → DragEnd。
    let up = router.pointerUp(PointerButton::Left, 45.0, 12.0);
    let ends = events_of(&up, "end");
    assert_eq!(ends.len(), 1);
    assert!(matches!(ends[0], PointerEvent::DragEnd { region: 5, x: 45.0, y: 12.0 }));
}

#[test]
fn right_click_produces_context_click() {
    let mut router = PointerRouter::new();
    router.setRegions(vec![PointerRegion::new(9, (0.0, 0.0, 50.0, 50.0))]);
    // 真实事件流：指针先移动到位（建立悬停），再右键。
    let enter = router.pointerMove(10.0, 10.0);
    assert!(matches!(enter[0], PointerEvent::HoverEnter { region: 9 }));
    let down = router.pointerDown(PointerButton::Right, 10.0, 10.0);
    let ctx = events_of(&down, "ctx");
    assert_eq!(ctx.len(), 1);
    assert!(matches!(ctx[0], PointerEvent::ContextClick { region: 9, x: 10.0, y: 10.0 }));
    // 右键抬起与移动不产出事件。
    assert!(router.pointerMove(12.0, 12.0).is_empty());
    assert!(router.pointerUp(PointerButton::Right, 12.0, 12.0).is_empty());
    // 区域外右键无事件。
    assert!(router.pointerDown(PointerButton::Right, 100.0, 100.0).is_empty());
}

#[test]
fn hover_enters_exits_and_freezes_during_drag() {
    let mut router = PointerRouter::new();
    router.setRegions(vec![
        PointerRegion::new(1, (0.0, 0.0, 50.0, 50.0)),
        PointerRegion::new(2, (60.0, 0.0, 50.0, 50.0)),
    ]);
    // 进入区域 1。
    let e1 = router.pointerMove(10.0, 10.0);
    assert!(matches!(e1[0], PointerEvent::HoverEnter { region: 1 }));
    assert_eq!(router.hovered(), Some(1));
    // 同区域内移动不产出事件。
    assert!(router.pointerMove(20.0, 10.0).is_empty());
    // 移入区域 2：Exit(1) + Enter(2)。
    let e2 = router.pointerMove(70.0, 10.0);
    assert!(matches!(e2[0], PointerEvent::HoverExit { region: 1 }));
    assert!(matches!(e2[1], PointerEvent::HoverEnter { region: 2 }));
    // 按住区域 2 并进入拖拽：先退出悬停，随后拖拽期间悬停冻结。
    router.pointerDown(PointerButton::Left, 70.0, 10.0);
    let start = router.pointerMove(90.0, 10.0);
    assert!(matches!(start[0], PointerEvent::HoverExit { region: 2 }));
    assert!(matches!(start[1], PointerEvent::DragStart { region: 2, .. }));
    assert_eq!(router.hovered(), None);
    let during = router.pointerMove(100.0, 100.0);
    assert_eq!(events_of(&during, "enter").len(), 0);
    // 结束拖拽后悬停恢复。
    router.pointerUp(PointerButton::Left, 100.0, 100.0);
    let after = router.pointerMove(10.0, 10.0);
    assert!(matches!(after[0], PointerEvent::HoverEnter { region: 1 }));
}

#[test]
fn cancel_all_resets_state() {
    let mut router = PointerRouter::new();
    router.setRegions(vec![PointerRegion::new(1, (0.0, 0.0, 50.0, 50.0))]);
    router.pointerDown(PointerButton::Left, 10.0, 10.0);
    router.pointerMove(40.0, 10.0);
    assert!(router.isDragging());
    let events = router.cancelAll();
    assert!(matches!(events[0], PointerEvent::DragCancel { region: 1 }));
    assert!(!router.isDragging());
    assert_eq!(router.hovered(), None);
}
