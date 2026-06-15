//! KMP foundation/runtime 新增能力的对外 API 验证。

use rustmp_foundation::{
    background, border, borderCommandsFor, collectIsPressedAsState, mutableInteractionSourceOf,
    padding, paddingAll, resolveModifier, size, BorderStroke, Constraints, CornerSize,
    ItemAlignment, LazyListLayoutCalculator, Offset, Outline, RoundedCornerShape, Shape, ShapeSpec,
    Size as GeometrySize,
};
use rustmp_runtime::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

#[test]
fn shape_and_border_geometry_are_public() {
    let size = GeometrySize::new(100.0, 40.0);
    assert_eq!(CornerSize::percent(50.0).toPx(size), 20.0);
    let outline = RoundedCornerShape::new(CornerSize::Px(8.0))
        .createOutline(size, rustmp_foundation::LayoutDirection::Ltr);
    let stroke = BorderStroke::new(2.0, [0.0, 0.0, 0.0, 1.0]);
    let commands = borderCommandsFor(
        &stroke,
        1.0,
        rustmp_foundation::BorderRect::new(0.0, 0.0, 100.0, 40.0),
        &outline,
        [1.0; 4],
    );
    assert_eq!(commands.len(), 2);
    assert!(matches!(outline, Outline::Rounded(_)));
}

#[test]
fn modifier_chain_resolves_background_and_border() {
    let chain = paddingAll(4.0)
        .then(size(80.0, 40.0))
        .then(background([1.0, 0.0, 0.0, 1.0], ShapeSpec::Rectangle))
        .then(border(
            BorderStroke::new(2.0, [0.0, 0.0, 0.0, 1.0]),
            ShapeSpec::Rectangle,
        ));
    assert!(!chain.isEmpty());
    assert!(chain.any(|element| matches!(element, rustmp_foundation::ModifierElement::Padding(_))));

    let resolved = resolveModifier(&chain, Constraints::new(0, 200, 0, 100), 80.0, 40.0, 1.0);
    assert_eq!(resolved.padding.start, 4.0);
    assert_eq!(resolved.commands.len(), 5);
}

#[test]
fn padding_modifier_composes_additively() {
    let chain = padding(1.0, 2.0, 3.0, 4.0).then(paddingAll(1.0));
    let resolved = resolveModifier(&chain, Constraints::new(0, 100, 0, 100), 20.0, 20.0, 1.0);
    assert_eq!(resolved.padding.start, 2.0);
    assert_eq!(resolved.padding.top, 3.0);
    assert_eq!(resolved.padding.end, 4.0);
    assert_eq!(resolved.padding.bottom, 5.0);
}

#[test]
fn snapshot_transactions_are_public() {
    let state = mutableSnapshotStateOf(1_i32);
    let snapshot = takeMutableSnapshot();
    {
        let _guard = snapshot.enter();
        state.set(5);
        assert_eq!(state.get(), 5);
    }
    assert_eq!(state.get(), 1);
    snapshot.apply();
    assert_eq!(state.get(), 5);
}

#[test]
fn snapshot_observers_and_handles_are_public() {
    let state = mutableSnapshotStateOf(String::from("a"));
    let changes = Rc::new(Cell::new(0));
    let handle = registerApplyObserver({
        let changes = Rc::clone(&changes);
        Rc::new(move || changes.set(changes.get() + 1))
    });
    let snapshot = takeMutableSnapshot();
    {
        let _guard = snapshot.enter();
        state.set(String::from("b"));
    }
    snapshot.apply();
    assert_eq!(state.get(), "b");
    assert_eq!(changes.get(), 1);
    handle.dispose();

    let read_snapshot = takeSnapshot();
    assert!(read_snapshot.isReadOnly());
    assert!(currentSnapshotId() == SnapshotId(0));
    read_snapshot.dispose();
}

#[test]
fn interaction_source_state_is_public() {
    let _context = ComposeContext::new();
    let source = mutableInteractionSourceOf();
    let pressed = collectIsPressedAsState(&source);

    assert!(!pressed.value());
    let press = source.press(Offset::new(3.0, 4.0));
    assert!(pressed.value());
    source.release(press);
    assert!(!pressed.value());
}

#[test]
fn lazy_layout_calculator_is_public() {
    let calculator = LazyListLayoutCalculator::new(vec![30, 30, 30])
        .withSpacing(10)
        .withContentPadding(2, 3);
    let info = calculator.measure(50, 20);

    assert_eq!(info.totalContentSize, 115);
    assert_eq!(info.firstVisibleItemIndex(), Some(0));
    assert_eq!(info.lastVisibleItemIndex(), Some(1));
    assert_eq!(info.visibleItemsInfo[1].offset, 22);
    assert!(info.canScrollBackward);
    assert!(info.canScrollForward);
    assert_eq!(calculator.scrollOffsetForItem(2, 50, ItemAlignment::Start), 65);
}

#[test]
fn produce_state_is_public_and_key_bound() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let key = mutableStateOf(1_u64);
    let mut latest = None;

    context.recompose(window, |_| {
        let current = key.get();
        latest = Some(produceState(String::new(), &[current], move |scope| {
            scope.setValue(format!("value-{current}"));
        }));
    });
    assert_eq!(latest.expect("state").get(), "value-1");

    key.set(2);
    context.recompose(window, |_| {
        let current = key.get();
        latest = Some(produceState(String::new(), &[current], move |scope| {
            scope.setValue(format!("value-{current}"));
        }));
    });
    assert_eq!(latest.expect("state").get(), "value-2");
}
