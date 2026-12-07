//! Snapshot 集成回归：对齐 Jetpack Compose Snapshot 的隔离读 / 批量写 / apply 提交 /
//! read-write observer。默认（无快照）路径行为不变由 runtime_semantics 覆盖。

use std::cell::Cell;

use compose::foundation::Constraints;
use compose::layout::{Alignment, DrawCmd, Modifier, create_root_node, draw_tree, perform_layout};
use compose::material::{ColorScheme, MaterialTheme};
use compose::runtime::{Composition, Recomposer, apply_snapshot, mutable_state_of};
use compose::snapshot::{
    discard, in_snapshot, register_read_observer, register_write_observer, snapshot, take_snapshot,
    unregister_read_observer, unregister_write_observer, with_mutable_snapshot,
};

#[test]
fn mutable_snapshot_writes_are_isolated_until_apply() {
    let s = mutable_state_of(1i32);
    let (snap, _) = with_mutable_snapshot(|| {
        s.set(42);
        assert_eq!(s.get(), 42, "快照内读应看到自己的写");
    });
    assert_eq!(s.get(), 1, "apply 前全局值不变");
    apply_snapshot(snap);
    assert_eq!(s.get(), 42, "apply 后全局值提交");
}

#[test]
fn snapshot_read_is_frozen_against_later_global_writes() {
    let s = mutable_state_of(1i32);
    let (snap, first) = snapshot(|| s.get());
    assert_eq!(first, 1);
    s.set(9); // 全局写
    // 同一快照内再读：命中读缓存，仍是快照时刻的值。
    let frozen = compose::snapshot::enter_snapshot(snap, || s.get());
    assert_eq!(frozen, 1, "快照读应隔离后续全局写");
    discard(snap);
}

#[test]
fn snapshot_freezes_creation_time_before_first_read() {
    let s = mutable_state_of(1i32);
    let snap = take_snapshot();
    s.set(9);
    assert_eq!(
        compose::snapshot::enter_snapshot(snap, || s.get()),
        1,
        "首次读取也不能看到快照创建后的全局写"
    );
    discard(snap);
}

#[test]
fn snapshot_history_supports_non_clone_values_and_multiple_versions() {
    #[derive(PartialEq, Debug)]
    struct Text(String);

    let s = mutable_state_of(Text("one".into()));
    let first = take_snapshot();
    s.set(Text("two".into()));
    let second = take_snapshot();
    s.set(Text("three".into()));

    for (snap, expected) in [(first, "one"), (second, "two")] {
        let value = compose::snapshot::enter_snapshot(snap, || s.with_value(|text| text.0.clone()));
        assert_eq!(value, expected);
        discard(snap);
    }
    assert_eq!(s.with_value(|text| text.0.clone()), "three");
}

#[test]
fn history_gc_keeps_record_spanning_oldest_snapshot_version() {
    let other = mutable_state_of(0i32);
    let s = mutable_state_of(0i32);
    let first = take_snapshot();
    s.set(1);
    other.set(1);
    let second = take_snapshot();
    s.set(2);
    other.set(2);
    s.set(3);
    discard(first);
    s.set(4);

    assert_eq!(
        compose::snapshot::enter_snapshot(second, || s.get()),
        1,
        "回收历史时不得删掉最老快照版本之前的最近 StateRecord"
    );
    discard(second);
}

#[test]
fn nested_snapshots_restore_and_isolate() {
    let s = mutable_state_of(0i32);
    let (outer, _) = with_mutable_snapshot(|| {
        s.set(10);
        assert!(in_snapshot());
        let (inner, _) = with_mutable_snapshot(|| {
            s.set(20);
            assert_eq!(s.get(), 20);
        });
        apply_snapshot(inner);
        // 外层已缓存自己写入的 10（快照读冻结语义），内层 apply 到全局不改变外层视图。
        assert_eq!(s.get(), 10, "外层读视图冻结在自己写入的值");
        assert!(in_snapshot(), "内层退出后仍在外层");
    });
    apply_snapshot(outer);
    assert_eq!(s.get(), 10, "外层 apply 后全局 = 外层写值");
}

#[test]
fn observers_fire_on_snapshot_writes() {
    thread_local! {
        static READS: Cell<usize> = const { Cell::new(0) };
        static WRITES: Cell<usize> = const { Cell::new(0) };
    }
    let r = register_read_observer(|_| READS.with(|c| c.set(c.get() + 1)));
    let w = register_write_observer(|_| WRITES.with(|c| c.set(c.get() + 1)));
    let s = mutable_state_of(0i32);
    let (snap, _) = with_mutable_snapshot(|| {
        let _ = s.get();
        s.set(1);
    });
    assert_eq!(READS.with(|c| c.get()), 1, "快照读应通知读观察者");
    assert_eq!(WRITES.with(|c| c.get()), 1, "快照写应通知写观察者");
    apply_snapshot(snap);
    unregister_read_observer(r);
    unregister_write_observer(w);
}

#[test]
fn apply_snapshot_triggers_recomposition() {
    let s = mutable_state_of(0i32);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        MaterialTheme(ColorScheme::light(), move || {
            let label = format!("count={}", s.get());
            compose_material::Text(label, compose::layout::TextStyle::new(), Modifier::new());
        });
    });
    perform_layout(root.clone(), Constraints::tight(400.0, 200.0));
    assert!(
        draw_tree(root.clone())
            .iter()
            .any(|c| matches!(c, DrawCmd::Text { text, .. } if text == "count=0"))
    );

    let (snap, _) = with_mutable_snapshot(|| s.set(5));
    Recomposer::recompose_pending();
    assert!(
        !draw_tree(root.clone())
            .iter()
            .any(|c| matches!(c, DrawCmd::Text { text, .. } if text == "count=5")),
        "apply 前不应重组"
    );
    apply_snapshot(snap);
    Recomposer::recompose_pending();
    perform_layout(root.clone(), Constraints::tight(400.0, 200.0));
    assert!(
        draw_tree(root)
            .iter()
            .any(|c| matches!(c, DrawCmd::Text { text, .. } if text == "count=5")),
        "apply 后应重组显示新值"
    );
}

#[test]
fn read_observer_can_unregister_itself() {
    thread_local! {
        static SELF_ID: Cell<Option<usize>> = const { Cell::new(None) };
        static FIRST: Cell<usize> = const { Cell::new(0) };
        static SECOND: Cell<usize> = const { Cell::new(0) };
    }
    let first = register_read_observer(|_| {
        SELF_ID.with(|slot| {
            let observer_id = slot.get().expect("observer id installed");
            unregister_read_observer(observer_id);
            slot.set(None);
        });
        FIRST.with(|count| count.set(count.get() + 1));
    });
    SELF_ID.with(|id| id.set(Some(first)));
    let second = register_read_observer(|_| SECOND.with(|count| count.set(count.get() + 1)));
    let s = mutable_state_of(0i32);

    assert_eq!(s.get(), 0);
    assert_eq!(s.get(), 0);
    assert_eq!(FIRST.with(Cell::get), 1, "自注销的观察者不能被恢复");
    assert_eq!(SECOND.with(Cell::get), 2);
    unregister_read_observer(second);
}

#[test]
fn write_observer_can_unregister_itself() {
    thread_local! {
        static SELF_ID: Cell<Option<usize>> = const { Cell::new(None) };
        static FIRST: Cell<usize> = const { Cell::new(0) };
        static SECOND: Cell<usize> = const { Cell::new(0) };
    }
    let first = register_write_observer(|_| {
        SELF_ID.with(|slot| {
            let observer_id = slot.get().expect("observer id installed");
            unregister_write_observer(observer_id);
            slot.set(None);
        });
        FIRST.with(|count| count.set(count.get() + 1));
    });
    SELF_ID.with(|id| id.set(Some(first)));
    let second = register_write_observer(|_| SECOND.with(|count| count.set(count.get() + 1)));
    let s = mutable_state_of(0i32);

    s.set(1);
    s.set(2);
    assert_eq!(FIRST.with(Cell::get), 1, "自注销的观察者不能被恢复");
    assert_eq!(SECOND.with(Cell::get), 2);
    unregister_write_observer(second);
}

#[test]
fn read_only_snapshot_rejects_writes_and_restores_context_after_panic() {
    let s = mutable_state_of(1i32);
    let set_result = std::panic::catch_unwind(|| snapshot(|| s.set(2)));
    assert!(set_result.is_err());
    assert!(!in_snapshot(), "panic 退出快照时必须恢复上下文");
    assert_eq!(s.get(), 1);

    let update_result = std::panic::catch_unwind(|| snapshot(|| s.update(|value| *value += 1)));
    assert!(update_result.is_err());
    assert!(!in_snapshot());
    assert_eq!(s.get(), 1, "只读快照拒绝写入时不得修改全局值");
}
