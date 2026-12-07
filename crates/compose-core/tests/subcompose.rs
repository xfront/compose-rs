//! SubcomposeLayout 回归：measure 期同步组合、同轮测量与 slot keyed 状态复用。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use compose::foundation::Constraints;
use compose::layout::{
    Alignment, Box as LayoutBox, DrawCmd, MeasureCtx, MeasurePolicy, MeasureResult, Modifier, NodeRef, SubcomposeLayout,
    SubcomposeStackPolicy, create_root_node, draw_tree, perform_layout,
};
use compose::runtime::{
    Composition, MutableState, current_scope_id, mutable_state_of, remember,
};

struct StackPolicy {
    slots: usize,
}

impl MeasurePolicy for StackPolicy {
    fn measure(
        &mut self,
        ctx: &mut MeasureCtx,
        measurables: &[NodeRef],
        constraints: Constraints,
    ) -> MeasureResult {
        let mut children = measurables.to_vec();
        for slot in 0..self.slots as u64 {
            children.push(ctx.subcompose(slot, move || {
                compose_material::Text(
                    format!("S{slot}"),
                    compose::layout::TextStyle::new().size(20.0),
                    Modifier::new(),
                );
            }));
        }
        SubcomposeStackPolicy.measure(ctx, &children, constraints)
    }
}

#[test]
fn subcompose_children_are_measured_in_the_same_call() {
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(|| {
        SubcomposeLayout(
            Modifier::new().width(200.0),
            Box::new(StackPolicy { slots: 3 }),
            || {},
        );
    });
    let size = perform_layout(root.clone(), Constraints::tight(200.0, 400.0));
    assert!(size.height > 30.0, "同轮组合的子内容应参与父测量: {size:?}");
    assert!(size.width <= 200.0);
    let texts: Vec<_> = draw_tree(root)
        .into_iter()
        .filter_map(|cmd| match cmd {
            DrawCmd::Text { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    for expected in ["S0", "S1", "S2"] {
        assert!(texts.iter().any(|text| text == expected), "缺少独立 slot: {expected}");
    }
    assert_eq!(compose::subcompose::pending(), 0);
}

struct RememberPolicy {
    seen: Rc<RefCell<Option<MutableState<i32>>>>,
}

impl MeasurePolicy for RememberPolicy {
    fn measure(
        &mut self,
        ctx: &mut MeasureCtx,
        _measurables: &[NodeRef],
        _constraints: Constraints,
    ) -> MeasureResult {
        let seen = self.seen.clone();
        let id = ctx.subcompose(7, move || {
            let state = remember(|| mutable_state_of(0i32));
            *seen.borrow_mut() = Some(state);
            compose_material::Text(
                format!("state={}", state.get()),
                compose::layout::TextStyle::new(),
                Modifier::new(),
            );
        });
        let child = ctx.measure(id.clone(), Constraints::loose(100.0, 100.0));
        MeasureResult {
            width: child.width,
            height: child.height,
            placements: vec![(id.clone(), 0.0, 0.0)],
        }
    }
}

#[test]
fn subcompose_slot_state_reuses_across_layouts() {
    let root = create_root_node(Alignment::TopStart);
    let seen = Rc::new(RefCell::new(None));
    let seen2 = seen.clone();
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        SubcomposeLayout(
            Modifier::new().width(100.0),
            Box::new(RememberPolicy { seen: seen2.clone() }),
            || {},
        );
    });
    let _ = perform_layout(root.clone(), Constraints::tight(100.0, 200.0));
    let first = seen.borrow().as_ref().copied().expect("首次组合应捕获 state");
    first.set(7);
    let _ = perform_layout(root, Constraints::tight(120.0, 200.0));
    let second = seen
        .borrow()
        .as_ref()
        .copied()
        .expect("第二次组合应捕获 state");
    assert_eq!(second.get(), 7, "同一 slot 应复用 remember 状态");
    assert_eq!(compose::subcompose::pending(), 0);
}

struct NestedPolicy {
    depth: usize,
}

impl MeasurePolicy for NestedPolicy {
    fn measure(
        &mut self,
        ctx: &mut MeasureCtx,
        _measurables: &[NodeRef],
        constraints: Constraints,
    ) -> MeasureResult {
        if self.depth == 0 {
            return MeasureResult {
                width: 0.0,
                height: 0.0,
                placements: Vec::new(),
            };
        }
        let depth = self.depth - 1;
        let id = ctx.subcompose(1, move || {
            SubcomposeLayout(
                Modifier::new(),
                Box::new(NestedPolicy { depth }),
                || {},
            );
        });
        let child = ctx.measure(id.clone(), constraints);
        MeasureResult {
            width: child.width,
            height: child.height,
            placements: vec![(id.clone(), 0.0, 0.0)],
        }
    }
}

#[test]
fn nested_custom_measurement_can_subcompose_without_reentrant_borrow() {
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(|| {
        SubcomposeLayout(
            Modifier::new(),
            Box::new(NestedPolicy { depth: 2 }),
            || {},
        );
    });
    let size = perform_layout(root, Constraints::loose(100.0, 100.0));
    assert_eq!(size, compose::foundation::Size::new(0.0, 0.0));
    assert_eq!(compose::subcompose::pending(), 0);
}

#[test]
fn subcompose_queue_does_not_leak_between_layouts() {
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(|| {
        SubcomposeLayout(
            Modifier::new(),
            Box::new(SubcomposeStackPolicy),
            || {},
        );
    });
    let _ = perform_layout(root.clone(), Constraints::loose(100.0, 100.0));
    let _ = perform_layout(root, Constraints::loose(100.0, 100.0));
    assert_eq!(compose::subcompose::pending(), 0, "布局后请求队列应清空");
}

struct ExplicitMeasurePolicy {
    calls: Rc<RefCell<Vec<((f32, f32), (f32, f32))>>>,
    child: Rc<RefCell<Option<NodeRef>>>,
    dry: bool,
}

impl MeasurePolicy for ExplicitMeasurePolicy {
    fn measure(
        &mut self,
        ctx: &mut MeasureCtx,
        measurables: &[NodeRef],
        _constraints: Constraints,
    ) -> MeasureResult {
        let id = measurables[0].clone();
        *self.child.borrow_mut() = Some(id.clone());
        let first = ctx.measure(id.clone(), Constraints::tight(10.0, 11.0));
        let second = if self.dry {
            let size = ctx.dry_measure(id.clone(), Constraints::tight(30.0, 31.0));
            (size.width, size.height)
        } else {
            let placeable = ctx.measure(id.clone(), Constraints::tight(30.0, 31.0));
            (placeable.width, placeable.height)
        };
        self.calls.borrow_mut().push(((first.width, first.height), second));
        MeasureResult {
            width: first.width,
            height: first.height,
            placements: vec![(id.clone(), 0.0, 0.0)],
        }
    }
}

fn explicit_measure_root(
    dry: bool,
) -> (
    NodeRef,
    NodeRef,
    Rc<RefCell<Vec<((f32, f32), (f32, f32))>>>,
) {
    let root = create_root_node(Alignment::TopStart);
    let calls = Rc::new(RefCell::new(Vec::new()));
    let child = Rc::new(RefCell::new(None));
    let captured = calls.clone();
    let captured_child = child.clone();
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        SubcomposeLayout(
            Modifier::new(),
            Box::new(ExplicitMeasurePolicy {
                calls: captured.clone(),
                child: captured_child.clone(),
                dry,
            }),
            || {
                LayoutBox(Modifier::new(), Alignment::TopStart, || {});
            },
        );
    });
    let _ = perform_layout(root.clone(), Constraints::loose(100.0, 100.0));
    (root.clone(), child.borrow().as_ref().expect("policy measured child").clone(), calls)
}

#[test]
fn explicit_measure_does_not_reuse_aclean_childs_old_constraints() {
    let (_, _, calls) = explicit_measure_root(false);
    let calls = calls.borrow();
    assert!(calls.contains(&((10.0, 11.0), (30.0, 31.0))), "{calls:?}");
}

#[test]
fn dry_measure_returns_new_size_without_committing_layout() {
    let (_, child, calls) = explicit_measure_root(true);
    assert!(calls.borrow().contains(&((10.0, 11.0), (30.0, 31.0))));
    let rect = compose::layout::node_abs_rect(child);
    assert_eq!((rect.2, rect.3), (10.0, 11.0), "干测量不得提交子节点尺寸");
}

struct PanicOncePolicy {
    panic_next: Rc<Cell<bool>>,
}

impl MeasurePolicy for PanicOncePolicy {
    fn measure(
        &mut self,
        _ctx: &mut MeasureCtx,
        _measurables: &[NodeRef],
        _constraints: Constraints,
    ) -> MeasureResult {
        if self.panic_next.replace(false) {
            panic!("intentional measure panic");
        }
        MeasureResult {
            width: 12.0,
            height: 13.0,
            placements: Vec::new(),
        }
    }
}

#[test]
fn custom_measure_panic_restores_runtime_and_policy() {
    let root = create_root_node(Alignment::TopStart);
    let panic_next = Rc::new(Cell::new(true));
    let captured = panic_next.clone();
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        SubcomposeLayout(
            Modifier::new(),
            Box::new(PanicOncePolicy {
                panic_next: captured.clone(),
            }),
            || {},
        );
    });

    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = perform_layout(root.clone(), Constraints::loose(100.0, 100.0));
    }))
    .is_err());
    assert_eq!(current_scope_id(), None);
    let size = perform_layout(root, Constraints::loose(100.0, 100.0));
    assert_eq!((size.width, size.height), (12.0, 13.0));
}

#[test]
fn composition_panic_restores_scope_and_allows_retry() {
    let root = create_root_node(Alignment::TopStart);
    let panic_next = Rc::new(Cell::new(true));
    let captured = panic_next.clone();
    let comp = Composition::new(root.clone());
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        comp.set_content(move || {
            if captured.replace(false) {
                panic!("intentional composition panic");
            }
        });
    }))
    .is_err());
    assert_eq!(current_scope_id(), None, "panic 后不得残留组合作用域");

    comp.set_content(|| {
        LayoutBox(Modifier::new().size(9.0, 10.0), Alignment::TopStart, || {});
    });
    let size = perform_layout(root, Constraints::loose(100.0, 100.0));
    assert_eq!((size.width, size.height), (9.0, 10.0));
}

struct PanicSubcomposePolicy {
    panic_next: Rc<Cell<bool>>,
}

impl MeasurePolicy for PanicSubcomposePolicy {
    fn measure(
        &mut self,
        ctx: &mut MeasureCtx,
        _measurables: &[NodeRef],
        _constraints: Constraints,
    ) -> MeasureResult {
        let panic_next = self.panic_next.clone();
        let id = ctx.subcompose(91, move || {
            if panic_next.replace(false) {
                panic!("intentional subcompose panic");
            }
            LayoutBox(Modifier::new().size(5.0, 6.0), Alignment::TopStart, || {});
        });
        let child = ctx.measure(id.clone(), Constraints::loose(100.0, 100.0));
        MeasureResult {
            width: child.width,
            height: child.height,
            placements: vec![(id.clone(), 0.0, 0.0)],
        }
    }
}

#[test]
fn subcompose_panic_restores_scope_stack_for_later_compositions() {
    let root = create_root_node(Alignment::TopStart);
    let panic_next = Rc::new(Cell::new(true));
    let captured = panic_next.clone();
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        SubcomposeLayout(
            Modifier::new(),
            Box::new(PanicSubcomposePolicy {
                panic_next: captured.clone(),
            }),
            || {},
        );
    });

    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = perform_layout(root, Constraints::loose(100.0, 100.0));
    }))
    .is_err());
    assert_eq!(current_scope_id(), None, "panic 后不得残留 subcompose 作用域");

    let next_root = create_root_node(Alignment::TopStart);
    let next = Composition::new(next_root.clone());
    next.set_content(|| {
        LayoutBox(Modifier::new().size(7.0, 8.0), Alignment::TopStart, || {});
    });
    let size = perform_layout(next_root, Constraints::loose(100.0, 100.0));
    assert_eq!((size.width, size.height), (7.0, 8.0));
}
