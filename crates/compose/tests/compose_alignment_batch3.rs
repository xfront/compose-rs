//! 第三批 Compose 对齐：VelocityTracker、lambda 语义动作、MeasureScope/PlacementScope、WindowInsets。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use compose::foundation::{
    Constraints, Density, Insets, LayoutDirection, LocalLayoutDirection, WindowInsets, dp,
    current_window_insets,
};
use compose::gesture::{
    PointerEvent, PointerEventType, Velocity, VelocityTracker, detect_drag_gestures_with_velocity,
    velocity_drag_config,
};
use compose::layout::{
    Alignment, Box as LayoutBox, LayoutCoordinates, MeasureCtx, MeasurePolicy, MeasureResult,
    Modifier, NodeRef, Policy, add_node, create_root_node, layout, node_abs_rect, perform_layout,
    with_content_scope,
};
use compose::runtime::{
    Composition, CompositionLocalEntries, CompositionLocalProvider,
};
use compose::semantics::{SemanticsAction, build_tree, with_tree};

#[test]
fn velocity_tracker_uses100ms_window_and_linear_fit() {
    let mut tracker = VelocityTracker::new();
    tracker.add_position(0.0, 0.0, 0);
    tracker.add_position(10.0, 0.0, 50_000_000);
    tracker.add_position(20.0, 0.0, 100_000_000);
    let velocity = tracker.calculate_velocity();
    assert!((velocity.x - 200.0).abs() < 1e-3, "{velocity:?}");
    assert_eq!(velocity.y, 0.0);

    // 超出窗口的旧采样被丢弃：200ms 时窗口只剩 [100ms, 200ms]。
    tracker.add_position(30.0, 0.0, 200_000_000);
    let velocity = tracker.calculate_velocity();
    assert!((velocity.x - 100.0).abs() < 1e-3, "{velocity:?}");

    tracker.reset();
    assert!(tracker.is_empty());
    assert_eq!(tracker.calculate_velocity(), Velocity::Zero);
}

#[test]
fn velocity_drag_detector_reports_end_velocity() {
    let seen = Rc::new(RefCell::new(None));
    let sink = seen.clone();
    let mut handler = detect_drag_gestures_with_velocity(velocity_drag_config(
        || {},
        |_, _| {},
        move |velocity| *sink.borrow_mut() = Some(velocity),
    ));

    handler(PointerEvent {
        kind: PointerEventType::Press,
        x: 0.0,
        y: 0.0,
        dx: 0.0,
        dy: 0.0,
        time_ns: 0,
    });
    handler(PointerEvent {
        kind: PointerEventType::Move,
        x: 20.0,
        y: 0.0,
        dx: 20.0,
        dy: 0.0,
        time_ns: 100_000_000,
    });
    handler(PointerEvent {
        kind: PointerEventType::Release,
        x: 30.0,
        y: 0.0,
        dx: 30.0,
        dy: 0.0,
        time_ns: 150_000_000,
    });

    let velocity = seen.borrow().expect("drag end should report velocity");
    assert!((velocity.x - 200.0).abs() < 1e-3, "{velocity:?}");
}

#[test]
fn lambda_semantics_actions_are_performed() {
    let clicks = Rc::new(Cell::new(0));
    let texts = Rc::new(RefCell::new(Vec::<String>::new()));
    let click_sink = clicks.clone();
    let text_sink = texts.clone();

    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        let id = add_node(
            Policy::Leaf,
            Modifier::new().size(40.0, 20.0).test_tag("lambda-actions").semantics(|config| {
                let click_sink = click_sink.clone();
                config.on_click(move || {
                    click_sink.set(click_sink.get() + 1);
                    true
                });
                let text_sink = text_sink.clone();
                config.on_set_text(move |text| {
                    text_sink.borrow_mut().push(text);
                    true
                });
            }),
        );
        with_content_scope(id, || {});
    });
    let _ = build_tree(root);

    with_tree(|tree| {
        let id = tree.find_by_test_tag("lambda-actions").unwrap();
        tree.perform(id, SemanticsAction::Click).unwrap();
        tree.perform_set_text(id, "hello").unwrap();
    });
    assert_eq!(clicks.get(), 1);
    assert_eq!(&*texts.borrow(), &["hello".to_string()]);
}

struct ScopePolicy {
    density_seen: Rc<Cell<f32>>,
}

impl MeasurePolicy for ScopePolicy {
    fn measure(
        &mut self,
        ctx: &mut MeasureCtx,
        measurables: &[NodeRef],
        _constraints: Constraints,
    ) -> MeasureResult {
        let child = ctx.measure(measurables[0].clone(), Constraints::loose(20.0, 20.0));
        self.density_seen.set(ctx.density().density);
        assert_eq!(ctx.layout_direction(), LayoutDirection::Rtl);

        let mut result = MeasureResult {
            width: 100.0,
            height: 40.0,
            placements: Vec::new(),
        };
        let parent = LayoutCoordinates::new(0.0, 0.0, 100.0, 40.0);
        {
            let mut scope = ctx.placement_scope(&mut result);
            scope.place_relative_to(&child, &parent, 10.0, 5.0);
        }
        result
    }
}

#[test]
fn measure_scope_and_placement_scope_wrap_existing_pipeline() {
    let seen = Rc::new(Cell::new(0.0));
    let policy_seen = seen.clone();
    let child_holder = Rc::new(RefCell::new(None));

    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    let holder = child_holder.clone();
    comp.set_content(move || {
        let holder = holder.clone();
        let policy_seen = policy_seen.clone();
        CompositionLocalProvider(
            CompositionLocalEntries::new().provide(&LocalLayoutDirection, LayoutDirection::Rtl),
            move || {
                assert_eq!(
                    compose::foundation::current_layout_direction(),
                    LayoutDirection::Rtl,
                    "provider content should see Rtl"
                );
                let holder = holder.clone();
                let policy_seen = policy_seen.clone();
                layout(
                    Modifier::new().width(100.0).height(40.0),
                    Box::new(ScopePolicy {
                        density_seen: policy_seen,
                    }),
                    move || {
                        let child = add_node(Policy::Leaf, Modifier::new().size(20.0, 20.0));
                        *holder.borrow_mut() = Some(child.clone());
                        with_content_scope(child, || {});
                    },
                );
            },
        );
    });
    perform_layout(root.clone(), Constraints::tight(300.0, 300.0));

    assert_eq!(seen.get(), Density::default().density);
    let child = child_holder.borrow().clone().expect("child node");
    let rect = node_abs_rect(child);
    assert_eq!((rect.0, rect.1), (70.0, 5.0), "RTL place_relative_to 应镜像 x");
}

#[test]
fn window_insets_flow_into_composition_local_and_padding() {
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.provide_root_local(WindowInsets::new(
        Insets::new(dp(10.0), dp(20.0), dp(5.0), dp(0.0)),
        Insets::none(),
    ));
    let child_holder = Rc::new(RefCell::new(None));
    let holder = child_holder.clone();
    comp.set_content(move || {
        assert_eq!(current_window_insets().system_bars().left, dp(10.0));
        let holder = holder.clone();
        LayoutBox(
            Modifier::new().window_insets_padding(),
            Alignment::TopStart,
            move || {
                let child = add_node(Policy::Leaf, Modifier::new().size(40.0, 20.0));
                *holder.borrow_mut() = Some(child.clone());
                with_content_scope(child, || {});
            },
        );
    });
    perform_layout(root.clone(), Constraints::tight(300.0, 300.0));

    let child = child_holder.borrow().clone().expect("child node");
    let rect = node_abs_rect(child);
    assert_eq!((rect.0, rect.1), (10.0, 20.0));
}
