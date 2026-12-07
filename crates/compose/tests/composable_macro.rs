//! L2 宏层：#[composable] 注入隐藏参数，compose_call! 在调用点穿线。

use compose::layout::{Alignment, create_root_node};
use compose::prelude::*;
use compose::runtime::{
    Composition, Recomposer, compose_changed_bit, composer_for_call, current_composer,
    with_composer, with_runtime,
};
use compose_material::{Button, Card, Text};
use std::cell::RefCell;

thread_local! {
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn log(msg: String) {
    LOG.with(|l| l.borrow_mut().push(msg));
}

fn logged() -> Vec<String> {
    LOG.with(|l| l.borrow().clone())
}

#[composable]
fn Greeting(name: &'static str, count: MutableState<i32>) {
    let n = count.get();
    log(format!("{name}:{n}"));
    Text(format!("{name}:{n}"), TextStyle::new(), Modifier::new());
}

#[composable]
fn Marker() {
    log("marker".to_string());
}

#[test]
fn composable_macro_injects_signature() {
    let _injects: fn(Composer, Changed, &'static str, MutableState<i32>) =
        Greeting::__compose_call;
    let _keeps_original: fn(&'static str, MutableState<i32>) = Greeting;
    assert!(Changed::of(&1_i32).is_changed());
}

#[test]
fn compose_call_forwards_hidden_args_and_state_dependency() {
    LOG.with(|l| l.borrow_mut().clear());
    let root = create_root_node(Alignment::TopStart);
    let count = mutable_state_of(0);
    let moved_count = count;
    let comp = Composition::new(root);

    comp.set_content(move || {
        compose_call!(Marker);
        compose_call!(Greeting, "count", moved_count);
    });

    Recomposer::recompose_pending();
    assert_eq!(logged(), vec!["marker", "count:0"]);

    count.set(2);
    Recomposer::recompose_pending();
    // restart scope 生效：只有读到 count 的 Greeting 重跑，Marker 被跳过。
    assert_eq!(logged(), vec!["marker", "count:0", "count:2"]);
}

#[test]
fn compose_call_evaluates_each_argument_once() {
    LOG.with(|l| l.borrow_mut().clear());
    let root = create_root_node(Alignment::TopStart);
    let count = mutable_state_of(0);
    let moved_count = count;
    let comp = Composition::new(root);
    let evals = std::rc::Rc::new(std::cell::Cell::new(0));
    let moved_evals = evals.clone();

    comp.set_content(move || {
        compose_call!(Greeting, {
            moved_evals.set(moved_evals.get() + 1);
            "eval-once"
        }, moved_count);
    });

    Recomposer::recompose_pending();
    assert_eq!(evals.get(), 1);
    assert_eq!(logged(), vec!["eval-once:0"]);
}

#[test]
fn compose_block_rewrites_registered_composables() {
    LOG.with(|l| l.borrow_mut().clear());
    let root = create_root_node(Alignment::TopStart);
    let count = mutable_state_of(0);
    let moved_count = count;
    let comp = Composition::new(root);

    comp.set_content(move || {
        Compose!([Marker, Greeting], {
            Marker();
            Greeting("block", moved_count);
        });
    });

    Recomposer::recompose_pending();
    assert_eq!(logged(), vec!["marker", "block:0"]);
}

fn PlainHelper() {
    log("plain".to_string());
}

#[test]
fn compose_block_leaves_non_composable_pascal_case_untouched() {
    LOG.with(|l| l.borrow_mut().clear());
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root);

    comp.set_content(|| {
        PlainHelper();
    });

    Recomposer::recompose_pending();
    assert_eq!(logged(), vec!["plain"]);
}

#[composable]
fn lower_marker() {
    log("lower".to_string());
}

#[test]
fn compose_block_supports_explicit_allow_list() {
    LOG.with(|l| l.borrow_mut().clear());
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root);

    comp.set_content(|| {
        Compose!([lower_marker], {
            lower_marker();
            Marker();
        });
    });

    Recomposer::recompose_pending();
    assert_eq!(logged(), vec!["lower", "marker"]);
}

#[test]
fn compose_block_rewrites_material_widgets() {
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root);

    comp.set_content(|| {
        Card(Modifier::new(), || {
            Text("card", TextStyle::new(), Modifier::new());
        });
        Button(Modifier::new(), || {}, || {
            Text("button", TextStyle::new(), Modifier::new());
        });
    });

    Recomposer::recompose_pending();
    assert!(with_runtime(|rt| rt.node_count()) >= 5);
}

// ── 注入参数真正生效 ────────────────────────────────────────────────────

#[composable]
fn Probe(values: MutableState<i32>) {
    let _ = values.get();
    let c = current_composer();
    log(format!("probe:{}:{}", c.call_site(), c.changed().is_changed() as u8));
}

#[composable]
fn TwoArgs(a: &'static str, b: i32) {
    log(format!("two:{}", current_composer().changed().bits()));
    let _ = (a, b);
}

#[test]
fn compose_changed_bit_tracks_value_identity() {
    let a = 1_i32;
    assert!(compose_changed_bit(&a, 777, 0), "首次调用应变化");
    assert!(!compose_changed_bit(&a, 777, 0), "同值再次调用应未变化");
}

#[composable]
fn StaticLabel(text: &'static str) {
    log(format!("static:{text}"));
    Text(text, TextStyle::new(), Modifier::new());
}

#[composable]
fn ProbeTrigger(trigger: MutableState<i32>) {
    let _ = trigger.get();
}

#[test]
fn restart_group_skip_preserves_nodes_and_reruns_on_arg_change() {
    LOG.with(|l| l.borrow_mut().clear());
    let root = create_root_node(Alignment::TopStart);
    let trigger = mutable_state_of(0_i32);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        compose_call!(ProbeTrigger, trigger);
        // 字面量参数：同一调用点同值 → changed=0 → 无状态失效时跳过。
        compose_call!(StaticLabel, "A");
    });
    Recomposer::recompose_pending();
    let first_nodes = with_runtime(|rt| rt.node_count());
    assert_eq!(logged(), vec!["static:A"]);

    // trigger 变化重组作用域，但 StaticLabel 参数未变、自身未订阅 trigger → 跳过并回放节点。
    trigger.set(1);
    Recomposer::recompose_pending();
    assert_eq!(logged(), vec!["static:A"], "参数未变应跳过函数体");
    assert_eq!(
        with_runtime(|rt| rt.node_count()),
        first_nodes,
        "跳过时节点应完整保留"
    );
}

#[test]
fn composer_stack_is_real_and_raii_balanced() {
    let outer = current_composer();
    assert_eq!(outer.call_site(), 0);
    let c1 = composer_for_call(11, Changed::from_bits(0b101));
    with_composer(c1, || {
        let cur = current_composer();
        assert_eq!(cur.call_site(), 11);
        assert_eq!(cur.changed(), Changed::from_bits(0b101));
        let c2 = composer_for_call(22, Changed::from_bits(0b010));
        with_composer(c2, || {
            assert_eq!(current_composer().call_site(), 22);
        });
        assert_eq!(current_composer().call_site(), 11);
    });
    assert_eq!(current_composer().call_site(), 0);
}

#[test]
fn composer_stack_unwinds_on_panic() {
    let c = composer_for_call(33, Changed::NONE);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        with_composer(c, || panic!("boom"));
    }));
    assert_eq!(current_composer().call_site(), 0);
}

#[test]
fn compose_call_computes_changed_bits_per_argument() {
    // 字面量实参走 TypeId 按值比较；同一调用点同值 → 位为 0。
    LOG.with(|l| l.borrow_mut().clear());
    for _ in 0..2 {
        compose_call!(TwoArgs, "x", 1_i32);
    }
    assert_eq!(logged(), vec!["two:3", "two:0"]);

    // 非 'static 引用/变量实参保守标记变化。
    LOG.with(|l| l.borrow_mut().clear());
    let a = "x";
    let b = 1_i32;
    compose_call!(TwoArgs, a, b);
    compose_call!(TwoArgs, a, b);
    assert_eq!(logged(), vec!["two:3", "two:3"]);
}

#[test]
fn injected_composer_reaches_composable_body() {
    LOG.with(|l| l.borrow_mut().clear());
    let root = create_root_node(Alignment::TopStart);
    let count = mutable_state_of(0);
    let moved = count;
    let comp = Composition::new(root);
    comp.set_content(move || {
        Compose!([Probe], {
            Probe(moved);
        });
    });
    Recomposer::recompose_pending();
    let first = logged();
    assert_eq!(first.len(), 1);
    assert!(first[0].starts_with("probe:"));
    assert!(
        first[0].ends_with(":1"),
        "首次调用应标记变化: {}",
        first[0]
    );

    count.set(1);
    Recomposer::recompose_pending();
    let all = logged();
    assert_eq!(all.len(), 2);
    assert!(
        all[1].starts_with("probe:"),
        "重组后仍应读到注入的调用点: {}",
        all[1]
    );
}
