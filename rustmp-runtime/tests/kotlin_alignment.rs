//! Kotlin 对齐验证：Effects / CompositionLocal / Composition+Recomposer。
//!
//! 覆盖：
//! - `SideEffect` 在重组后执行；
//! - `DisposableEffect` 在 keys 变化时清理；
//! - `LaunchedEffect` 在 keys 变化时取消旧任务；
//! - `composition_local_of` / `static_composition_local_of` / `CompositionLocalProvider`；
//! - `Composition` + `Recomposer` 的失效驱动重组。
//!
//! 注意：effect 槽位按调用点定位（与 Compose 的 group key 一致），因此同一
//! 组合函数必须从同一个调用点进入，否则视为不同的 effect 实例。

use std::cell::RefCell;
use std::rc::Rc;

use rustmp_runtime::prelude::*;

type Log = Rc<RefCell<Vec<String>>>;

#[composable]
fn SideEffectProbe(log: Log) {
    sideEffect({
        let log = log.clone();
        move || log.borrow_mut().push("side".to_string())
    });
}

#[composable]
fn DisposableProbe(key: MutableState<u32>, log: Log) {
    let value = composer.read(key);
    let log = log.clone();
    disposableEffect(&[value as u64], move || {
        let log = log.clone();
        Box::new(move || log.borrow_mut().push("dispose".to_string())) as Box<dyn FnOnce()>
    });
}

#[composable]
fn LaunchedProbe(key: MutableState<u32>, log: Log, task_out: Rc<RefCell<Option<TaskId>>>) {
    let value = composer.read(key);
    let log = log.clone();
    let task = launchedEffect(&[value as u64], move |task| {
        log.borrow_mut().push(format!("launch:{}", task.raw()));
    });
    *task_out.borrow_mut() = Some(task);
}

#[composable]
fn LocalReader(local: CompositionLocal<i32>, log: Log) {
    let value = currentLocal(local);
    log.borrow_mut().push(format!("local:{value}"));
}

#[composable]
fn StateCounter(state: MutableState<i32>, log: Log) {
    let value = composer.read(state);
    log.borrow_mut().push(format!("count:{value}"));
}

/// 固定调用点：effect 槽位依赖调用点身份。
fn call_disposable(key: MutableState<u32>, log: Log) {
    rustmp_call!(DisposableProbe, key, log);
}

fn call_launched(key: MutableState<u32>, log: Log, task_out: Rc<RefCell<Option<TaskId>>>) {
    rustmp_call!(LaunchedProbe, key, log, task_out);
}

fn call_side_effect(log: Log) {
    rustmp_call!(SideEffectProbe, log);
}

fn call_local(local: CompositionLocal<i32>, log: Log) {
    rustmp_call!(LocalReader, local, log);
}

fn call_counter(state: MutableState<i32>, log: Log) {
    rustmp_call!(StateCounter, state, log);
}

#[test]
fn side_effect_runs_after_recomposition() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let log: Log = Rc::new(RefCell::new(Vec::new()));

    context.recompose(window, |_| {
        call_side_effect(log.clone());
    });

    assert_eq!(log.borrow().as_slice(), ["side"]);
}

#[test]
fn disposable_effect_cleans_up_when_keys_change() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let key = context.createState(1_u32);
    let log: Log = Rc::new(RefCell::new(Vec::new()));

    context.recompose(window, |_| {
        call_disposable(key, log.clone());
    });
    assert!(log.borrow().is_empty(), "首次组合不应触发清理");

    // keys 不变：复用旧 effect，不清理。
    context.recompose(window, |_| {
        call_disposable(key, log.clone());
    });
    assert!(log.borrow().is_empty(), "keys 未变不应触发清理");

    // keys 变化：旧 effect 先被清理。
    context.setState(key, 2_u32);
    context.recompose(window, |_| {
        call_disposable(key, log.clone());
    });
    assert_eq!(log.borrow().as_slice(), ["dispose"]);
}

#[test]
fn launched_effect_restarts_and_cancels_old_task() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let key = context.createState(1_u32);
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    let task_out: Rc<RefCell<Option<TaskId>>> = Rc::new(RefCell::new(None));

    context.recompose(window, |_| {
        call_launched(key, log.clone(), task_out.clone());
    });
    let first = task_out.borrow().expect("task");
    assert_eq!(log.borrow().as_slice(), [format!("launch:{}", first.raw())]);
    assert!(!isTaskCancelled(first));

    // keys 不变：任务复用，不重新启动。
    context.recompose(window, |_| {
        call_launched(key, log.clone(), task_out.clone());
    });
    assert_eq!(log.borrow().len(), 1, "keys 未变不应重新启动任务");
    assert_eq!(task_out.borrow().expect("task"), first);

    // keys 变化：旧任务取消，新任务启动。
    context.setState(key, 2_u32);
    context.recompose(window, |_| {
        call_launched(key, log.clone(), task_out.clone());
    });
    let second = task_out.borrow().expect("task");
    assert_ne!(second, first);
    assert!(isTaskCancelled(first), "旧任务应被取消");
    assert!(!isTaskCancelled(second));
    assert_eq!(log.borrow().len(), 2);
}

#[test]
fn composition_local_provides_value_to_content() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let local = compositionLocalOf(7_i32);
    let log: Log = Rc::new(RefCell::new(Vec::new()));

    context.recompose(window, |_| {
        call_local(local, log.clone());
    });
    assert_eq!(log.borrow().as_slice(), ["local:7"]);

    context.recompose(window, |_| {
        rustmp_call!(CompositionLocalProvider, local, 42_i32, || {
            call_local(local, log.clone());
        });
    });
    assert_eq!(log.borrow().last().map(String::as_str), Some("local:42"));
}

#[test]
fn static_composition_local_is_not_overridden_by_provider() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let local = staticCompositionLocalOf(1_i32);
    let log: Log = Rc::new(RefCell::new(Vec::new()));

    context.recompose(window, |_| {
        rustmp_call!(CompositionLocalProvider, local, 9_i32, || {
            call_local(local, log.clone());
        });
    });

    assert_eq!(log.borrow().as_slice(), ["local:1"]);
}

#[test]
fn recomposer_recomposes_only_invalidated_windows() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let state = context.createState(0_i32);
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    let mut recomposer = Recomposer::new(context);

    let log_for_content = log.clone();
    recomposer.compose(window, move || {
        call_counter(state, log_for_content.clone());
    });
    assert_eq!(log.borrow().as_slice(), ["count:0"]);
    assert!(!recomposer.hasPendingWork());

    context.setState(state, 1_i32);
    assert!(recomposer.hasPendingWork());
    assert_eq!(recomposer.recomposePending(), 1);
    assert_eq!(log.borrow().as_slice(), ["count:0", "count:1"]);
    assert!(!recomposer.hasPendingWork());
    assert_eq!(recomposer.recomposePending(), 0);
}

#[test]
fn mutable_state_supports_kotlin_style_read_write_update() {
    let _context = ComposeContext::new();
    let state = mutableStateOf(1_i32);
    assert_eq!(state.get(), 1);

    state.set(5);
    assert_eq!(state.get(), 5);

    state.update(|value| *value += 10);
    assert_eq!(state.get(), 15);
}
