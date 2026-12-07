use std::cell::RefCell;
use std::rc::Rc;

use compose::gesture::{
    detect_drag_gestures, dispatch_pointer_event, dispatch_pointer_move, dispatch_pointer_press,
    dispatch_pointer_release, drag_config, node_has_handler, register, unregister,
    PointerEvent, PointerEventType,
};
use compose::layout::{
    add_node, create_root_node, dispatch_press_down, with_content_scope, Alignment, Modifier, Policy,
};

#[test]
fn pointer_input_keeps_press_target_across_move_and_release() {
    let root = create_root_node(Alignment::TopStart);
    let nodes = Rc::new(RefCell::new((None, None)));
    let first_events = Rc::new(RefCell::new([0usize; 3]));
    let second_events = Rc::new(RefCell::new(0usize));

    let ids = nodes.clone();
    let first = first_events.clone();
    let second = second_events.clone();
    with_content_scope(root, move || {
        let a = add_node(Policy::Leaf, Modifier::new());
        let b = add_node(Policy::Leaf, Modifier::new());
        *ids.borrow_mut() = (Some(a.clone()), Some(b.clone()));

        let start = first.clone();
        let drag = first.clone();
        let end = first.clone();
        register(
            a,
            Box::new(detect_drag_gestures(drag_config(
                move || start.borrow_mut()[0] += 1,
                move |_, _| drag.borrow_mut()[1] += 1,
                move || end.borrow_mut()[2] += 1,
            ))),
        );
        let second = second.clone();
        register(
            b,
            Box::new(move |_| *second.borrow_mut() += 1),
        );
    });

    let (a, b) = nodes.borrow().clone();
    let (Some(a), Some(b)) = (a, b) else {
        panic!("test nodes were not created");
    };

    assert!(dispatch_pointer_press(a.clone(), 10.0, 10.0));
    assert!(dispatch_pointer_move(b.clone(), 30.0, 10.0));
    assert!(dispatch_pointer_release(b.clone(), 30.0, 10.0));
    assert_eq!(*first_events.borrow(), [1, 1, 1]);
    assert_eq!(*second_events.borrow(), 0, "抬起落到另一节点不能改投 Release");

    unregister(a);
    unregister(b);
}

#[test]
fn pointer_handler_unregister_is_not_undone_by_take_put_restore() {
    let root = create_root_node(Alignment::TopStart);
    let node = Rc::new(RefCell::new(None));
    let captured = node.clone();
    with_content_scope(root, move || {
        let id = add_node(Policy::Leaf, Modifier::new());
        *captured.borrow_mut() = Some(id.clone());
        register(id.clone(), Box::new(move |_| unregister(id.clone())));
    });
    let node = node.borrow().as_ref().expect("test node was not created").clone();

    assert!(dispatch_pointer_event(
        node.clone(),
        PointerEvent {
            kind: PointerEventType::Press,
            x: 0.0,
            y: 0.0,
            dx: 0.0,
            dy: 0.0,
            time_ns: 0,
        },
    ));
    assert!(!node_has_handler(node));
}

#[test]
fn press_entry_captures_pointer_input_before_legacy_click_dispatch() {
    let root = create_root_node(Alignment::TopStart);
    let node = Rc::new(RefCell::new(None));
    let captured = node.clone();
    let events = Rc::new(RefCell::new(0usize));
    let count = events.clone();
    with_content_scope(root, move || {
        let id = add_node(Policy::Leaf, Modifier::new());
        *captured.borrow_mut() = Some(id.clone());
        let count = count.clone();
        register(
            id,
            Box::new(move |_| *count.borrow_mut() += 1),
        );
    });
    let node = node.borrow().as_ref().expect("test node was not created").clone();

    assert!(dispatch_press_down(node.clone(), 4.0, 5.0));
    assert_eq!(*events.borrow(), 1);
    assert!(dispatch_pointer_release(node.clone(), 4.0, 5.0));
    assert_eq!(*events.borrow(), 2);
    unregister(node);
}
