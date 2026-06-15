//! 阶段 0～5 验证：定义侧注入、显式 Composer 穿线、changed 位、Compose! 改写、
//! restart group 捕获/回放、状态定向标脏与节点保留。全程无全局 / thread_local 状态。

use rustmp::prelude::*;

#[composable]
fn Greeting(name: &'static str, count: i32, log: &mut Vec<String>) {
    let bits = composer.changed().bits();
    log.push(format!("{}:{}:{}", name, count, bits));
}

#[composable]
fn StaticLabel(text: &'static str, calls: &mut usize, last_site: &mut u64, log: &mut Vec<String>) {
    *last_site = composer.callSite();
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

#[composable]
fn StateReader(state: MutableState<i32>, log: &mut Vec<String>) {
    let value = composer.read(state);
    let _ = composer.addNode("state_reader");
    log.push(format!("reader:{value}"));
}

#[composable]
fn StableLeaf(log: &mut Vec<String>) {
    let slot = composer.remember(|| 7_i32);
    let _ = composer.addNode("stable_leaf");
    log.push(format!("leaf:{slot}"));
}

#[derive(Clone, PartialEq, Stable)]
struct StableTag(&'static str);

#[composable]
fn StableProbe(tag: StableTag, log: &mut Vec<String>) -> u8 {
    log.push(format!("stable:{}:{}", tag.0, composer.changed().bits()));
    0
}

#[composable]
fn SourceProbe(log: &mut Vec<String>) -> u8 {
    log.push(composer.sourceInfo().to_string());
    0
}

#[composable(default(count = 1_i32, label = "def"))]
fn WithDefault(name: &'static str, log: &mut Vec<String>, count: i32, label: &'static str) {
    log.push(format!("default:{name}:{count}:{label}"));
}

#[composable]
fn Invoke(content: impl FnOnce()) {
    content();
}

#[composable]
fn GlobalRememberProbe(
    key: MutableState<u32>,
    probe: &std::cell::Cell<u32>,
    log: &mut Vec<String>,
) {
    let key_value = composer.read(key);
    let plain = remember(|| 7_u32);
    let keyed = rememberWithKeys(&[key_value as u64], || {
        let next = probe.get() + 1;
        probe.set(next);
        next
    });
    log.push(format!("global:{plain}:{keyed}"));
}

#[composable]
fn ZeroArgLabel() {
    let _ = composer.addNode("zero_arg_label");
    composer.draw(DrawCmd::Text {
        x: 1.0,
        y: 2.0,
        text: "zero".to_string(),
        size: 12.0,
        color: [0.0, 0.0, 0.0, 1.0],
    });
}

#[allow(non_snake_case)]
fn PlainHelper(tag: &'static str, log: &mut Vec<String>) {
    log.push(format!("plain:{tag}"));
}

fn root_composer(context: ComposeContext) -> Composer {
    let window = context.createWindow();
    context.rootComposer(window).expect("new window must exist")
}

fn call_greeting(log: &mut Vec<String>) {
    rustmp_call!(Greeting, "X", 1_i32, log);
}

#[test]
fn composable_macro_exposes_both_call_forms() {
    let _hidden = Greeting::__rustmp_call;
    let _original = Greeting;
    assert!(Changed::of(&1_i32).isChanged());
}

#[test]
fn rustmp_call_forwards_hidden_args_and_changed_bits() {
    let context = ComposeContext::new();
    let _composer = root_composer(context);
    let mut log = Vec::new();
    rustmp_call!(Greeting, "count", 1_i32, &mut log);
    assert_eq!(log, vec!["count:1:7"]);
}

#[test]
fn rustmp_call_evaluates_each_argument_once() {
    let context = ComposeContext::new();
    let _composer = root_composer(context);
    let mut log = Vec::new();
    let mut evaluations = 0usize;

    rustmp_call!(Greeting, {
        evaluations += 1;
        "eval-once"
    }, 2_i32, &mut log);

    assert_eq!(evaluations, 1);
    assert_eq!(log, vec!["eval-once:2:7"]);
}

#[test]
fn rustmp_changed_bit_tracks_value_identity() {
    let context = ComposeContext::new();
    let composer = root_composer(context);
    let value = 1_i32;
    assert!(composer.composeChangedBit(&value, 777, 0));
    assert!(!composer.composeChangedBit(&value, 777, 0));
}

#[test]
fn rustmp_call_computes_changed_bits_per_argument() {
    let context = ComposeContext::new();
    let _composer = root_composer(context);
    let mut log = Vec::new();

    for _ in 0..2 {
        let _ = rustmp_call!(TwoArgs, "x", 1_i32, &mut log);
    }
    assert_eq!(log, vec!["two:7", "two:4"]);

    log.clear();
    let a = "x";
    let b = 1_i32;
    let _ = rustmp_call!(TwoArgs, a, b, &mut log);
    let _ = rustmp_call!(TwoArgs, a, b, &mut log);
    assert_eq!(log, vec!["two:7", "two:7"]);
}

#[test]
fn rustmp_block_rewrites_whitelisted_composables() {
    let context = ComposeContext::new();
    let _composer = root_composer(context);
    let mut log = Vec::new();

    Compose!([LowerMarker, Greeting], {
        LowerMarker("lower", &mut log);
        Greeting("block", 3_i32, &mut log);
    });

    assert_eq!(log, vec!["lower:lower", "block:3:7"]);
}

#[test]
fn rustmp_block_leaves_non_composable_pascal_case_untouched() {
    let context = ComposeContext::new();
    let _composer = root_composer(context);
    let mut log = Vec::new();

    Compose! {
        PlainHelper("plain", &mut log);
    }

    assert_eq!(log, vec!["plain:plain"]);
}

#[test]
fn child_composer_keeps_scope_and_overrides_site_and_changed() {
    let context = ComposeContext::new();
    let root = root_composer(context);
    let window = root.window();
    assert_eq!(window, WindowId(0));
    assert_eq!(root.scope(), Some(0));
    assert_eq!(root.callSite(), 0);
    assert_eq!(root.changed(), Changed::UNKNOWN);

    {
        let child = root.child(11, "test", Changed::fromBits(0b101));
        assert_eq!(child.window(), window);
        assert_eq!(child.scope(), Some(0));
        assert_eq!(child.callSite(), 11);
        assert_eq!(child.changed(), Changed::fromBits(0b101));
    }
    assert_eq!(root.callSite(), 0);
}

#[test]
fn restart_group_skips_unchanged_body_and_reruns_when_invalidated() {
    const SITE: u64 = 4242;
    let context = ComposeContext::new();
    let composer = root_composer(context);
    let mut calls = 0usize;
    let mut last_site = 0u64;
    let mut log = Vec::new();

    for iteration in 0..3 {
        StaticLabel::__rustmp_call(
            composer.child(SITE, "test", Changed::NONE),
            Changed::NONE,
            "A",
            &mut calls,
            &mut last_site,
            &mut log,
        );
        if iteration == 1 {
            assert_eq!(calls, 1, "changed=0 且组未失效应跳过函数体");
            assert!(composer.invalidateGroup(SITE));
        }
    }

    assert_eq!(calls, 2, "标脏后同调用点应重跑");
    assert_eq!(last_site, SITE);
    assert_eq!(log, vec!["static:A", "static:A"]);
    assert_eq!(composer.restartGroupState(SITE), Some((true, false)));
}

#[test]
fn windows_have_isolated_arg_snapshots() {
    let context = ComposeContext::new();
    let window_a = context.createWindow();
    let window_b = context.createWindow();
    assert_eq!(context.windowCount(), 2);
    let mut log = Vec::new();

    context.recompose(window_a, |_| call_greeting(&mut log));
    context.recompose(window_b, |_| call_greeting(&mut log));

    // 两个窗口在同一调用点使用同一字面量，仍各自认为参数发生变化。
    assert_eq!(log, vec!["X:1:7", "X:1:7"]);
    assert!(context.destroyWindow(window_a));
    assert_eq!(context.windowCount(), 1);
}

#[test]
fn windows_have_isolated_restart_groups() {
    const SITE: u64 = 99;
    let context = ComposeContext::new();
    let window_a = context.createWindow();
    let window_b = context.createWindow();
    let mut log = Vec::new();

    let mut calls_a = 0usize;
    let mut last_a = 0u64;
    {
        let composer = context.rootComposer(window_a).expect("window a");
        for _ in 0..2 {
            StaticLabel::__rustmp_call(
                composer.child(SITE, "test", Changed::NONE),
                Changed::NONE,
                "A",
                &mut calls_a,
                &mut last_a,
                &mut log,
            );
        }
    }
    assert_eq!(calls_a, 1, "同一窗口同调用点已跳过");

    let mut calls_b = 0usize;
    let mut last_b = 0u64;
    {
        let composer = context.rootComposer(window_b).expect("window b");
        StaticLabel::__rustmp_call(
            composer.child(SITE, "test", Changed::NONE),
            Changed::NONE,
            "B",
            &mut calls_b,
            &mut last_b,
            &mut log,
        );
    }
    assert_eq!(calls_b, 1, "另一窗口不应命中第一窗口的 restart group");
    assert_eq!(log, vec!["static:A", "static:B"]);
}

#[test]
fn state_change_reruns_only_reading_group_and_replays_skipped_group() {
    const READER_SITE: u64 = 9001;
    const LEAF_SITE: u64 = 9002;
    let context = ComposeContext::new();
    let window = context.createWindow();
    let state = context.createState(0_i32);
    let mut log = Vec::new();

    context.recompose(window, |composer| {
        StateReader::__rustmp_call(
            composer.child(READER_SITE, "test", Changed::NONE),
            Changed::NONE,
            state,
            &mut log,
        );
        StableLeaf::__rustmp_call(
            composer.child(LEAF_SITE, "test", Changed::NONE),
            Changed::NONE,
            &mut log,
        );
    });
    let first_nodes = context.rootNodes(window).to_vec();
    assert_eq!(log, vec!["reader:0", "leaf:7"]);
    assert_eq!(first_nodes.len(), 2);

    context.setState(state, 1_i32);
    context.recompose(window, |composer| {
        StateReader::__rustmp_call(
            composer.child(READER_SITE, "test", Changed::NONE),
            Changed::NONE,
            state,
            &mut log,
        );
        StableLeaf::__rustmp_call(
            composer.child(LEAF_SITE, "test", Changed::NONE),
            Changed::NONE,
            &mut log,
        );
    });

    assert_eq!(log, vec!["reader:0", "leaf:7", "reader:1"]);
    let second_nodes = context.rootNodes(window).to_vec();
    assert_eq!(second_nodes.len(), 2, "跳过组应回放节点，节点数不减少");
    assert_ne!(second_nodes[0], first_nodes[0], "读取状态的组应重跑并新建节点");
    assert_eq!(second_nodes[1], first_nodes[1], "未失效的组应回放原节点");

    let composer = context.rootComposer(window).expect("window");
    assert_eq!(composer.slotCount(), 1);
    assert_eq!(composer.readSlot::<i32>(0), Some(7));
}

#[test]
fn stable_marker_participates_in_changed_bits() {
    fn assert_stable<T: Stable>() {}
    assert_stable::<StableTag>();

    let context = ComposeContext::new();
    let _composer = root_composer(context);
    let mut log = Vec::new();

    for _ in 0..2 {
        let _ = rustmp_call!(StableProbe, stable!(StableTag("x")), &mut log);
    }

    assert_eq!(log, vec!["stable:x:3", "stable:x:2"]);
}

#[test]
fn composer_carries_source_information() {
    let context = ComposeContext::new();
    let _composer = root_composer(context);
    let mut log = Vec::new();

    let _ = rustmp_call!(SourceProbe, &mut log);

    assert_eq!(log.len(), 1);
    assert!(log[0].contains("composable_macro.rs"), "source: {}", log[0]);
}

#[test]
fn trailing_default_arguments_are_filled_by_call_macro() {
    let context = ComposeContext::new();
    let _composer = root_composer(context);
    let mut log = Vec::new();

    rustmp_call_default!(WithDefault, "x", &mut log);
    rustmp_call_default!(WithDefault, "y", &mut log, 2_i32, "custom");

    assert_eq!(
        log,
        vec!["default:x:1:def", "default:y:2:custom"]
    );
}

#[test]
fn rustmp_with_supports_composable_lambda() {
    let context = ComposeContext::new();
    let _composer = root_composer(context);
    let mut log = Vec::new();

    rustmp_call!(Invoke, || {
        ComposeWith!({
            LowerMarker("lambda", &mut log);
        });
    });

    assert_eq!(log, vec!["lower:lambda"]);
}

#[test]
fn global_remember_reuses_slot_and_reinitializes_on_key_change() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let key = context.createState(1_u32);
    let probe = std::cell::Cell::new(0_u32);
    let mut log = Vec::new();

    for _ in 0..2 {
        context.recompose(window, |_| {
            rustmp_call!(GlobalRememberProbe, key, &probe, &mut log);
        });
    }
    // 同 key：全局 remember 复用槽位，init 不再执行。
    assert_eq!(log, vec!["global:7:1", "global:7:1"]);

    context.setState(key, 2_u32);
    context.recompose(window, |_| {
        rustmp_call!(GlobalRememberProbe, key, &probe, &mut log);
    });
    // key 变化：带 key 的槽位重新初始化。
    assert_eq!(log[2], "global:7:2");

    let composer = context.rootComposer(window).expect("window");
    assert_eq!(composer.slotCount(), 2);
}

#[test]
fn zero_arg_composable_supports_all_call_forms() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    context.recompose(window, |_| {
        ZeroArgLabel();
        rustmp_call!(ZeroArgLabel);
        Compose! {
            ZeroArgLabel();
        }
    });

    let nodes = context.rootNodes(window);
    assert_eq!(nodes.len(), 3, "three call forms must each add a node");
    assert!(nodes
        .iter()
        .all(|node| context.nodeLabel(window, *node) == Some("zero_arg_label")));

    let commands = context.drawCommands(window);
    assert_eq!(commands.len(), 3);
    assert!(commands.iter().all(|cmd| matches!(
        cmd,
        DrawCmd::Text { text, .. } if text == "zero"
    )));
}

#[test]
fn zero_arg_composable_replays_on_unchanged_recomposition() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    for _ in 0..2 {
        context.recompose(window, |_| {
            rustmp_call!(ZeroArgLabel);
        });
    }

    // 第二轮 changed == NONE：函数体被跳过，但 restart group 回放绘制命令与节点。
    let commands = context.drawCommands(window);
    assert_eq!(commands.len(), 1);
    assert!(matches!(commands[0], DrawCmd::Text { .. }));
    assert_eq!(context.rootNodes(window).len(), 1);
}
