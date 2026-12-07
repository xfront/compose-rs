//! 使用端新原语：ComposeNode/LeafNode + Modifier.clickable，无需 with_runtime / with_content_scope。

use std::cell::{Cell, RefCell};

use compose::foundation::{Color, Constraints};
use compose::layout::{
    Alignment, ComposeNode, LeafNode, Modifier, NodeRef, Policy, create_root_node, dispatch_click_at,
    hit_test, node_abs_rect, perform_layout, set_viewport,
};
use compose::runtime::{Composition, Recomposer, advance_frame, mutable_state_of};
use std::rc::Rc as StdRc;

#[test]
fn compose_node_hosts_content_and_modifier_callbacks() {
    set_viewport(240.0, 240.0);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    let clicked = StdRc::new(Cell::new(0));
    let ids = StdRc::new(RefCell::new((None::<NodeRef>, None::<NodeRef>)));
    let (c, ids_slot) = (clicked.clone(), ids.clone());
    comp.set_content(move || {
        let (c, ids_slot) = (c.clone(), ids_slot.clone());
        let ids_child = ids_slot.clone();
        let parent = ComposeNode(
            Policy::Box(Alignment::Center),
            Modifier::new()
                .size(80.0, 80.0)
                .background(Color::rgb(0.2, 0.3, 0.4), 0.0)
                .clickable(move || c.set(c.get() + 1)),
            move || {
                let child = LeafNode(Modifier::new().size(20.0, 20.0));
                let old = ids_child.borrow().0.clone();
                *ids_child.borrow_mut() = (old, Some(child));
            },
        );
        let old = ids_slot.borrow().1.clone();
        *ids_slot.borrow_mut() = (Some(parent), old);
    });
    perform_layout(root.clone(), Constraints::tight(240.0, 240.0));
    for _ in 0..5 {
        advance_frame(1.0 / 60.0);
        Recomposer::recompose_pending();
        perform_layout(root.clone(), Constraints::tight(240.0, 240.0));
    }

    let (parent, child) = ids.borrow().clone();
    let (_, _, pw, ph) = node_abs_rect(parent.unwrap().id());
    let (_, _, cw, ch) = node_abs_rect(child.unwrap().id());
    assert!((pw - 80.0).abs() < 0.5 && (ph - 80.0).abs() < 0.5);
    assert!((cw - 20.0).abs() < 0.5 && (ch - 20.0).abs() < 0.5);

    let target = hit_test(root.clone(), 40.0, 40.0).unwrap().0;
    assert!(dispatch_click_at(target, 40.0, 40.0));
    assert_eq!(clicked.get(), 1, "Modifier.clickable 应把回调装到节点上");
}

#[test]
fn compose_node_callbacks_survive_recomposition() {
    set_viewport(200.0, 200.0);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    let clicks = StdRc::new(Cell::new(0));
    let n = mutable_state_of(0i32);
    let c = clicks.clone();
    comp.set_content(move || {
        let n = n;
        let c = c.clone();
        let label = n.get();
        ComposeNode(
            Policy::Box(Alignment::Center),
            Modifier::new()
                .size(60.0, 60.0)
                .clickable(move || c.set(c.get() + 1)),
            move || {
                let _ = label;
            },
        );
    });
    perform_layout(root.clone(), Constraints::tight(200.0, 200.0));
    let target = hit_test(root.clone(), 30.0, 30.0).unwrap().0;
    dispatch_click_at(target, 30.0, 30.0);
    n.set(1);
    for _ in 0..5 {
        advance_frame(1.0 / 60.0);
        Recomposer::recompose_pending();
        perform_layout(root.clone(), Constraints::tight(200.0, 200.0));
    }
    let target = hit_test(root.clone(), 30.0, 30.0).unwrap().0;
    dispatch_click_at(target, 30.0, 30.0);
    assert_eq!(clicks.get(), 2, "重组后 clickable 回调仍应生效");
}
