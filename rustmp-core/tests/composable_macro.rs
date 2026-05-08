//! 阶段 0～4 宏行为验证：定义侧注入、显式 Composer 穿线、changed 位、
//! Compose! 改写、restart group。全程无全局 / thread_local 状态。

use compose::prelude::*;

#[composable]
fn Greeting(name: &'static str, count: i32, log: &mut Vec<String>) {
    let bits = composer.changed().bits();
    log.push(format!("{}:{}:{}", name, count, bits));
}

#[composable]
fn StaticLabel(text: &'static str, calls: &mut usize, last_site: &mut u64, log: &mut Vec<String>) {
    *last_site = composer.call_site();
    *calls += 1;
    log.push(format!("static:{text}"));
}

#[composable]
fn TwoArgs(a: &'static str, b: i32, log: &mut Vec<String>) -> u8 {
    log.push(format!("two:{}", composer.changed().bits()));
    let _ = (a, b);
    0
}

#[composable]
fn LowerMarker(tag: &'static str, log: &mut Vec<String>) {
    log.push(format!("lower:{tag}"));
}

#[allow(non_snake_case)]
fn PlainHelper(tag: &'static str, log: &mut Vec<String>) {
    log.push(format!("plain:{tag}"));
}

fn root_composer(context: &mut ComposeContext) -> Composer<'_> {
    let window = context.create_window();
    context.root_composer(window).expect("new window must exist")
}

#[test]
fn composable_macro_exposes_both_call_forms() {
    let _hidden = Greeting::__compose_call;
    let _original = Greeting;
    assert!(Changed::of(&1_i32).is_changed());
}

#[test]
fn compose_call_forwards_hidden_args_and_changed_bits() {
    let mut context = ComposeContext::new();
    let mut composer = root_composer(&mut context);
    let mut log = Vec::new();
    compose_call!(composer, Greeting, "count", 1_i32, &mut log);
    assert_eq!(log, vec!["count:1:7"]);
}

#[test]
fn compose_call_evaluates_each_argument_once() {
    let mut context = ComposeContext::new();
    let mut composer = root_composer(&mut context);
    let mut log = Vec::new();
    let mut evaluations = 0usize;

    compose_call!(composer, Greeting, {
        evaluations += 1;
        "eval-once"
    }, 2_i32, &mut log);

    assert_eq!(evaluations, 1);
    assert_eq!(log, vec!["eval-once:2:7"]);
}

#[test]
fn compose_changed_bit_tracks_value_identity() {
    let mut context = ComposeContext::new();
    let mut composer = root_composer(&mut context);
    let value = 1_i32;
    assert!(composer.compose_changed_bit(&value, 777, 0));
    assert!(!composer.compose_changed_bit(&value, 777, 0));
}

#[test]
fn compose_call_computes_changed_bits_per_argument() {
    let mut context = ComposeContext::new();
    let mut composer = root_composer(&mut context);
    let mut log = Vec::new();

    for _ in 0..2 {
        let _ = compose_call!(composer, TwoArgs, "x", 1_i32, &mut log);
    }
    assert_eq!(log, vec!["two:7", "two:4"]);

    log.clear();
    let a = "x";
    let b = 1_i32;
    let _ = compose_call!(composer, TwoArgs, a, b, &mut log);
    let _ = compose_call!(composer, TwoArgs, a, b, &mut log);
    assert_eq!(log, vec!["two:7", "two:7"]);
}

#[test]
fn compose_block_rewrites_whitelisted_composables() {
    let mut context = ComposeContext::new();
    let mut composer = root_composer(&mut context);
    let mut log = Vec::new();

    Compose!([LowerMarker, Greeting], {
        LowerMarker("lower", &mut log);
        Greeting("block", 3_i32, &mut log);
    });

    assert_eq!(log, vec!["lower:lower", "block:3:7"]);
}

#[test]
fn compose_block_leaves_non_composable_pascal_case_untouched() {
    let mut context = ComposeContext::new();
    let _composer = context.root_composer();
    let mut log = Vec::new();

    Compose! {
        PlainHelper("plain", &mut log);
    }

    assert_eq!(log, vec!["plain:plain"]);
}

#[test]
fn child_composer_keeps_scope_and_overrides_site_and_changed() {
    let mut context = ComposeContext::new();
    let mut root = context.root_composer();
    assert_eq!(root.scope(), Some(0));
    assert_eq!(root.call_site(), 0);
    assert_eq!(root.changed(), Changed::UNKNOWN);

    {
        let child = root.child(11, Changed::from_bits(0b101));
        assert_eq!(child.scope(), Some(0));
        assert_eq!(child.call_site(), 11);
        assert_eq!(child.changed(), Changed::from_bits(0b101));
    }
    assert_eq!(root.call_site(), 0);
}

#[test]
fn restart_group_skips_unchanged_body_and_reruns_when_invalidated() {
    const SITE: u64 = 4242;
    let mut context = ComposeContext::new();
    let mut composer = root_composer(&mut context);
    let mut calls = 0usize;
    let mut last_site = 0u64;
    let mut log = Vec::new();

    for iteration in 0..3 {
        StaticLabel::__compose_call(
            composer.child(SITE, Changed::NONE),
            Changed::NONE,
            "A",
            &mut calls,
            &mut last_site,
            &mut log,
        );
        if iteration == 1 {
            assert_eq!(calls, 1, "changed=0 且组未失效应跳过函数体");
            assert!(composer.invalidate_group(SITE));
        }
    }

    assert_eq!(calls, 2, "标脏后同调用点应重跑");
    assert_eq!(last_site, SITE);
    assert_eq!(log, vec!["static:A", "static:A"]);
    assert_eq!(composer.restart_group_state(SITE), Some((true, false)));
}
