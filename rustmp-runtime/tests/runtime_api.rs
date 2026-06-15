//! 补齐的 runtime API 对外验证：嵌套 CompositionLocal / Key / 派生状态 / 集合状态 / Applier / SlotTable。

use rustmp_runtime::prelude::*;

#[composable]
fn LocalReader(local: CompositionLocal<String>, log: &mut Vec<String>) {
    log.push(currentLocal(local));
}

#[composable]
fn RememberProbe(log: &mut Vec<String>) {
    let _ = remember(|| {
        log.push("init".to_string());
        42_i32
    });
}

#[test]
#[allow(non_snake_case)]
fn nested_composition_local_provider_restores_parent_value() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let local = compositionLocalOf(String::from("root"));
    let mut log = Vec::new();

    context.recompose(window, |_| {
        Compose! {
            CompositionLocalProvider(local, String::from("outer"), || {
                LocalReader(local, &mut log);
                CompositionLocalProvider(local, String::from("inner"), || {
                    LocalReader(local, &mut log);
                });
                LocalReader(local, &mut log);
            });
        }
        LocalReader(local, &mut log);
    });

    assert_eq!(log, vec!["outer", "inner", "outer", "root"]);
}

#[test]
#[allow(non_snake_case)]
fn key_composable_executes_content_and_preserves_locals() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let local = compositionLocalOf(String::from("default"));
    let mut log = Vec::new();

    context.recompose(window, |_| {
        Compose! {
            CompositionLocalProvider(local, String::from("provided"), || {
                Key(7_u64, || {
                    LocalReader(local, &mut log);
                });
            });
        }
    });

    assert_eq!(log, vec!["provided"]);
}

#[test]
fn derived_and_updated_state_are_public() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let source = mutableStateOf(3_i32);
    let derived = derivedStateOf(move || source.get() + 1);
    assert_eq!(derived.value(), 4);
    source.set(10);
    assert_eq!(derived.value(), 11);

    let mut updated = None;
    context.recompose(window, |_| {
        updated = Some(rememberUpdatedState(String::from("first")));
    });
    let updated = updated.expect("created in composition");
    assert_eq!(updated.value(), "first");
    assert!(SnapshotMutationPolicy::StructuralEquality.equivalent(&1, &1));
}

#[test]
fn snapshot_collections_are_public() {
    let _context = ComposeContext::new();
    let list = mutableStateListOf::<i32>();
    list.add(1);
    assert_eq!(list.snapshot(), vec![1]);

    let map = mutableStateMapOf::<&str, i32>();
    map.put("a", 2);
    assert_eq!(map.get(&"a"), Some(2));
}

#[test]
fn applier_and_slot_table_are_public() {
    let mut applier = TreeApplier::new("root");
    applier.insertBottomUp(0, "child");
    assert_eq!(*applier.current(), "root");
    assert_eq!(applier.tree().nodeCount(), 2);

    let mut table = SlotTable::new();
    table.startGroup(1);
    assert_eq!(table.remembered(0, None, || 9_i32), 9);
    assert_eq!(table.remembered(0, None, || 0), 9);
    table.endGroup();
    assert_eq!(table.slotCount(1), 1);
}

#[composable]
fn StateReader(state: MutableState<i32>, log: &std::rc::Rc<std::cell::RefCell<Vec<i32>>>) {
    log.borrow_mut().push(state.get());
}

#[test]
fn set_if_changed_skips_equivalent_writes() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let state = mutableStateOf(1_i32);
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    context.recompose(window, |_| {
        Compose! { StateReader(state, &log); }
    });
    assert_eq!(*log.borrow(), vec![1]);
    let _ = rustmp_runtime::runtime::takeRedrawRequests();

    state.setIfChanged(1);
    assert!(
        rustmp_runtime::runtime::takeRedrawRequests().is_empty(),
        "等值写入不得标脏组合期读者（避免自持帧循环）"
    );
    state.setIfChanged(2);
    let dirty = rustmp_runtime::runtime::takeRedrawRequests();
    assert_eq!(dirty.len(), 1, "值变化应标脏窗口");
    assert!(dirty.contains(&window));
}
