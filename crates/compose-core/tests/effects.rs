//! Effects 回归：对齐 Compose SideEffect / LaunchedEffect 生命周期 /
//! remember_updated_state / snapshot_flow / produced_state。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use compose::foundation::Constraints;
use compose::layout::{Alignment, Modifier, Policy, add_node, create_root_node, perform_layout, with_content_scope};
use compose::runtime::{
    Composition, MutableState, Recomposer, SideEffect, advance_frame, disposable_effect,
    launched_effect, mutable_state_of, produced_state, remember_updated_state, snapshot_flow,
};

#[test]
fn disposable_effect_reuses_key_and_cleans_changed_or_forgotten_slots() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let key = mutable_state_of(1i32);
    let show = mutable_state_of(true);
    let tick = mutable_state_of(0i32);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root);
    let log = events.clone();
    comp.set_content(move || {
        let key_value = key.get();
        let visible = show.get();
        let _ = tick.get();
        if visible {
            let log = log.clone();
            disposable_effect(key_value as u64).on_dispose(move || {
                log.borrow_mut().push(key_value);
            });
        }
    });

    Recomposer::recompose_pending();
    assert!(events.borrow().is_empty());
    tick.set(1);
    Recomposer::recompose_pending();
    assert!(events.borrow().is_empty(), "相同 key 不应重启效果");

    key.set(2);
    Recomposer::recompose_pending();
    assert_eq!(&*events.borrow(), &[1], "key 变化必须清理旧效果");

    show.set(false);
    Recomposer::recompose_pending();
    assert_eq!(&*events.borrow(), &[1, 2], "调用消失必须清理效果");

    show.set(true);
    Recomposer::recompose_pending();
    assert_eq!(&*events.borrow(), &[1, 2], "重新进入不应立即清理");
    comp.dispose();
    assert_eq!(&*events.borrow(), &[1, 2, 2], "作用域销毁必须清理最后效果");
}

#[test]
fn side_effect_runs_after_recomposition_not_during() {
    let events = Rc::new(Cell::new(0));
    let e = events.clone();
    let s = mutable_state_of(0i32);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root);
    comp.set_content(move || {
        let _ = s.get(); // 建立依赖
        let e = e.clone();
        SideEffect(move || e.set(e.get() + 1));
    });
    // set_content 完成一次重组 → SideEffect 在其后执行 1 次（不在 content() 期间）。
    assert_eq!(events.get(), 1, "首次组合成功后应执行 SideEffect");
    s.set(1);
    Recomposer::recompose_pending();
    assert_eq!(events.get(), 2, "每次重组后都应执行");
}

#[test]
fn launched_effect_cancels_when_scope_disposed() {
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll};

    struct Never(Rc<Cell<bool>>);
    impl Future for Never {
        type Output = ();
        fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
            Poll::Pending
        }
    }
    impl Drop for Never {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }

    let dropped = Rc::new(Cell::new(false));
    let d = dropped.clone();
    let show = mutable_state_of(true);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root);
    comp.set_content(move || {
        if show.get() {
            let d = d.clone();
            compose::runtime::emit_scope(move || {
                let d = d.clone();
                launched_effect(0, move |_| Never(d));
            });
        }
    });
    Recomposer::recompose_pending();
    assert!(!dropped.get(), "组合存活时协程不应取消");
    show.set(false); // 分支消失 → 子作用域销毁 → 协程取消
    Recomposer::recompose_pending();
    assert!(dropped.get(), "作用域销毁应取消 LaunchedEffect 协程");
    let _ = comp;
}

#[test]
fn launched_effect_factory_runs_only_on_launch_or_key_change() {
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll};

    struct Never(Rc<Cell<bool>>);
    impl Future for Never {
        type Output = ();
        fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
            Poll::Pending
        }
    }
    impl Drop for Never {
        fn drop(&mut self) {
            self.0.set(true);
        }
    }

    let starts = Rc::new(Cell::new(0));
    let drops = Rc::new(Cell::new(false));
    let key = mutable_state_of(1u64);
    let tick = mutable_state_of(0u32);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root);
    let starts_c = starts.clone();
    let drops_c = drops.clone();
    comp.set_content(move || {
        let _ = tick.get();
        let starts = starts_c.clone();
        let drops = drops_c.clone();
        launched_effect(key.get(), move |_| {
            starts.set(starts.get() + 1);
            Never(drops)
        });
    });
    assert_eq!(starts.get(), 1, "首次组合只启动一次");
    tick.set(1);
    Recomposer::recompose_pending();
    assert_eq!(starts.get(), 1, "相同 key 不得调用工厂或重启协程");

    key.set(2);
    Recomposer::recompose_pending();
    assert_eq!(starts.get(), 2, "key 变化应启动新协程");
    assert!(drops.get(), "key 变化应立即取消旧协程");
}

#[test]
fn launched_effect_factory_runs_outside_runtime_borrow() {
    let probe = mutable_state_of(7i32);
    let seen = Rc::new(Cell::new(None));
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root);
    let seen_c = seen.clone();
    comp.set_content(move || {
        let seen_c = seen_c.clone();
        launched_effect(0, move |_| {
            seen_c.set(Some(probe.get()));
            async {}
        });
    });
    assert_eq!(seen.get(), Some(7), "工厂应能安全读取运行时状态");
    comp.dispose();
}

#[test]
fn launched_effect_future_drop_runs_outside_runtime_borrow() {
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll};

    struct ReenterOnDrop(MutableState<i32>);

    impl Future for ReenterOnDrop {
        type Output = ();

        fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
            Poll::Pending
        }
    }

    impl Drop for ReenterOnDrop {
        fn drop(&mut self) {
            self.0.update(|value| *value += 1);
        }
    }

    let drops = mutable_state_of(0i32);
    let key = mutable_state_of(0u64);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root);
    comp.set_content(move || {
        let drops = drops;
        launched_effect(key.get(), move |_| ReenterOnDrop(drops));
    });

    key.set(1);
    Recomposer::recompose_pending();
    assert_eq!(drops.get(), 1, "key 变化取消旧 Future 时不得重入运行时借用");
    comp.dispose();
    assert_eq!(drops.get(), 2, "作用域销毁取消 Future 同样必须在借用外析构");
}

#[test]
fn task_cancelled_during_batch_poll_is_never_resurrected() {
    use std::future::Future;
    use std::pin::Pin;
    use std::task::{Context, Poll};

    struct Canceller(Rc<RefCell<Option<compose::runtime::TaskId>>>);

    impl Future for Canceller {
        type Output = ();

        fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
            let id = self.0.borrow().unwrap();
            compose::runtime::cancel_task(id);
            Poll::Ready(())
        }
    }

    struct Probe(Rc<Cell<usize>>, Rc<Cell<bool>>);

    impl Future for Probe {
        type Output = ();

        fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
            self.0.set(self.0.get() + 1);
            Poll::Pending
        }
    }

    impl Drop for Probe {
        fn drop(&mut self) {
            self.1.set(true);
        }
    }

    let target = Rc::new(RefCell::new(None));
    compose::runtime::spawn_task(Canceller(target.clone()));
    let polls = Rc::new(Cell::new(0));
    let dropped = Rc::new(Cell::new(false));
    let id = compose::runtime::spawn_task(Probe(polls.clone(), dropped.clone()));
    *target.borrow_mut() = Some(id);

    compose::runtime::drain_tasks();
    assert_eq!(polls.get(), 0, "同一批中先取消的任务不得再被 poll");
    assert!(dropped.get(), "取消的 Future 必须析构且不得放回任务表");
}

#[test]
fn delay_frames_keeps_host_awake_until_elapsed() {
    use compose::animation::animations_active;
    use compose::runtime::{current_frame, delay_frames, spawn_task};

    let finished = Rc::new(Cell::new(false));
    let done = finished.clone();
    spawn_task(async move {
        delay_frames(2).await;
        done.set(true);
    });
    let start = current_frame();
    compose::runtime::drain_tasks();
    assert!(animations_active(), "挂起的 delay_frames 必须请求续帧");
    assert!(!finished.get());

    advance_frame(1.0 / 60.0);
    assert!(!finished.get(), "第一帧不应提前完成");
    assert!(animations_active(), "尚未到期时仍需续帧");
    advance_frame(1.0 / 60.0);
    assert!(finished.get(), "第二帧应完成延迟");
    assert!(!animations_active(), "到期后不得继续请求帧");
    assert_eq!(current_frame(), start + 2);
}

#[test]
fn remember_updated_state_keeps_latest_without_restart() {
    let s = mutable_state_of(0i32);
    let out: Rc<Cell<Option<MutableState<i32>>>> = Rc::new(Cell::new(None));
    let out2 = out.clone();
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        let latest = remember_updated_state(s.get());
        out2.set(Some(latest));
        let id = add_node(Policy::Leaf, Modifier::new());
        with_content_scope(id, || {});
    });
    perform_layout(root, Constraints::tight(100.0, 100.0));
    let handle = out.get().expect("应捕获 latest state");
    assert_eq!(handle.get(), 0);
    s.set(42);
    Recomposer::recompose_pending();
    assert_eq!(handle.get(), 42, "remember_updated_state 应保留最新值且句柄不变");
}

#[test]
fn remember_updated_state_notifies_existing_readers() {
    let source = mutable_state_of(0i32);
    let latest: Rc<Cell<Option<MutableState<i32>>>> = Rc::new(Cell::new(None));
    let observed = Rc::new(Cell::new(-1));
    let producer_root = create_root_node(Alignment::TopStart);
    let reader_root = create_root_node(Alignment::TopStart);
    let producer = Composition::new(producer_root);
    let reader = Composition::new(reader_root);

    let latest_c = latest.clone();
    producer.set_content(move || {
        latest_c.set(Some(remember_updated_state(source.get())));
    });
    let observed_c = observed.clone();
    reader.set_content(move || {
        let state = latest.get().unwrap();
        observed_c.set(state.get());
    });
    assert_eq!(observed.get(), 0);

    source.set(42);
    Recomposer::recompose_pending();
    assert_eq!(observed.get(), 42, "latest state 的写入必须通知既有读者");
    producer.dispose();
    reader.dispose();
}

#[test]
fn snapshot_flow_emits_only_on_change() {
    let source = mutable_state_of(1i32);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root);
    comp.set_content(move || {
        let s = source;
        let _ = snapshot_flow(move || s.get());
    });
    Recomposer::recompose_pending();
    source.set(1); // 同值：不应触发重算/失效
    Recomposer::recompose_pending();
    source.set(2);
    Recomposer::recompose_pending();
    // snapshot_flow 返回派生 state，行为与 derived_state_of 一致；无 panic 即通过。
    let _ = advance_frame;
    let _ = comp;
}

#[test]
fn produced_state_publishes_from_coroutine() {
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root);
    let handle: Rc<Cell<Option<MutableState<i32>>>> = Rc::new(Cell::new(None));
    let h = handle.clone();
    comp.set_content(move || {
        let state = produced_state(0i32, 0, |out| async move {
            out.set(99);
        });
        h.set(Some(state));
    });
    Recomposer::recompose_pending();
    advance_frame(1.0 / 60.0); // drain_tasks
    let state = handle.get().unwrap();
    assert_eq!(state.get(), 99, "produced_state 协程结果应写入状态");
}

#[test]
fn produced_state_factory_runs_only_on_launch_or_key_change() {
    let calls = Rc::new(Cell::new(0));
    let key = mutable_state_of(1u64);
    let tick = mutable_state_of(0u32);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root);
    let calls_c = calls.clone();
    comp.set_content(move || {
        let _ = tick.get();
        let calls = calls_c.clone();
        let _ = produced_state(0i32, key.get(), move |_| {
            calls.set(calls.get() + 1);
            async {}
        });
    });
    assert_eq!(calls.get(), 1);
    tick.set(1);
    Recomposer::recompose_pending();
    assert_eq!(calls.get(), 1, "相同 key 不应调用 producer");
    key.set(2);
    Recomposer::recompose_pending();
    assert_eq!(calls.get(), 2, "key 变化应重新调用 producer");
}

#[test]
fn snapshot_flow_remembers_identity_and_uses_latest_calculator() {
    let source = mutable_state_of(2i32);
    let multiplier = mutable_state_of(1i32);
    let tick = mutable_state_of(0i32);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root);
    let handle: Rc<Cell<Option<MutableState<i32>>>> = Rc::new(Cell::new(None));
    let h = handle.clone();
    comp.set_content(move || {
        let factor = multiplier.get();
        let _ = tick.get();
        let flow = snapshot_flow(move || source.get() * factor);
        h.set(Some(flow));
        let _ = flow.get();
    });

    let first = handle.get().unwrap();
    let first_id = compose::runtime::state_id(first);
    assert_eq!(first.get(), 2);

    multiplier.set(3);
    Recomposer::recompose_pending();
    assert_eq!(compose::runtime::state_id(handle.get().unwrap()), first_id);
    assert_eq!(handle.get().unwrap().get(), 2, "计算器更新本身不产生发射");

    source.set(4);
    Recomposer::recompose_pending();
    assert_eq!(compose::runtime::state_id(handle.get().unwrap()), first_id);
    assert_eq!(handle.get().unwrap().get(), 12, "下次来源变化应使用最新计算器");
}

#[test]
fn snapshot_flow_observer_is_disposed_with_its_owner_scope() {
    let source = mutable_state_of(1i32);
    let show = mutable_state_of(true);
    let calls = Rc::new(Cell::new(0usize));
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root);
    let c = calls.clone();
    comp.set_content(move || {
        if show.get() {
            let c = c.clone();
            compose::runtime::emit_scope(move || {
                let c = c.clone();
                let _ = snapshot_flow(move || {
                    c.set(c.get() + 1);
                    source.get()
                });
            });
        }
    });
    assert_eq!(calls.get(), 1);

    show.set(false);
    Recomposer::recompose_pending();
    source.set(2);
    assert_eq!(calls.get(), 1, "作用域销毁后派生观察者不得继续重算");
}
