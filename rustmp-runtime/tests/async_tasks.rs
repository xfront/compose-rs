//! compose-rs 风格异步任务的最小对齐测试：Future poll、取消、LaunchedEffect key 生命周期。

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use rustmp_runtime::prelude::*;
use rustmp_runtime::{composable, rustmp_call};

type Log = Rc<RefCell<Vec<String>>>;

#[composable]
fn AsyncProbe(key: MutableState<u32>, log: Log) {
    let value = composer.read(key);
    let log_for_effect = log.clone();
    LaunchedEffect(&[value as u64], move |_scope| {
        let log_in_task = log_for_effect.clone();
        async move {
            log_in_task.borrow_mut().push(format!("start:{value}"));
            delayFrames(1).await;
            log_in_task.borrow_mut().push(format!("done:{value}"));
        }
    });
}

#[test]
fn spawned_future_polls_once_per_frame() {
    let _context = ComposeContext::new();
    let done = mutableStateOf(0);
    let counter = done;
    spawnTask(
        async move {
            delayFrames(2).await;
            counter.set(1);
        },
        None,
    );
    assert!(drainTasks());
    assert_eq!(done.get(), 0);
    assert!(drainTasks());
    assert_eq!(done.get(), 0);
    assert!(!drainTasks());
    assert_eq!(done.get(), 1);
}

#[test]
fn cancel_task_drops_pending_future() {
    let _context = ComposeContext::new();
    let done = mutableStateOf(false);
    let flag = done;
    let task = spawnTask(
        async move {
            delayFrames(1).await;
            flag.set(true);
        },
        None,
    );
    cancelTask(task);
    assert!(isTaskCancelled(task));
    drainTasks();
    assert!(!done.get());
}

#[test]
fn zero_duration_sleep_completes_on_first_drain() {
    let _context = ComposeContext::new();
    let done = mutableStateOf(false);
    let flag = done;
    spawnTask(
        async move {
            sleep(Duration::from_secs(0)).await;
            flag.set(true);
        },
        None,
    );
    drainTasks();
    assert!(done.get());
}

#[test]
fn launched_effect_key_change_cancels_old_future() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let key = mutableStateOf(0_u32);
    let log: Log = Rc::new(RefCell::new(Vec::new()));

    let render = |key: MutableState<u32>, log: Log| {
        context.recompose(window, |_| {
            rustmp_call!(AsyncProbe, key, log);
        });
    };

    render(key, log.clone());
    drainTasks();
    assert_eq!(*log.borrow(), vec!["start:0".to_string()]);

    key.set(1);
    render(key, log.clone());
    drainTasks();
    assert_eq!(
        *log.borrow(),
        vec!["start:0".to_string(), "start:1".to_string()]
    );

    drainTasks();
    assert_eq!(
        *log.borrow(),
        vec!["start:0".to_string(), "start:1".to_string(), "done:1".to_string()]
    );
}

#[test]
fn post_to_main_runs_inside_drain() {
    let _context = ComposeContext::new();
    let done = mutableStateOf(0);
    let counter = done;
    postToMain(move || counter.set(7));
    drainMainTasks();
    assert_eq!(done.get(), 7);
}

#[test]
fn post_main_from_thread_runs_on_drain_and_invokes_wake_hook() {
    let _context = ComposeContext::new();
    let done = mutableStateOf(false);
    let woken = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hook_counter = woken.clone();
    setMainWakeHook(move || {
        hook_counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    let flag = done;
    // 模拟后台线程（tokio 阻塞池回投）：Send 闭包 + 唤醒钩子同步触发。
    postMainFromThread(move || flag.set(true));
    assert_eq!(
        woken.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "入队后立即调用唤醒钩子"
    );
    assert!(!done.get(), "任务尚未被主线程 drain");
    drainMainTasks();
    assert!(done.get(), "后台回投任务在主线程 drain 中执行");
    setMainWakeHook(|| {});
}

#[cfg(feature = "tokio")]
#[test]
fn tokio_sleep_resumes_via_task_drain() {
    let _context = ComposeContext::new();
    let done = mutableStateOf(false);
    let flag = done;
    spawnTask(
        async move {
            sleep(Duration::from_millis(10)).await;
            flag.set(true);
        },
        None,
    );
    // tokio 定时器由后台线程驱动；到期经 MainWake 唤醒钩子（无宿主时忽略），
    // 这里模拟宿主每几毫秒泵一帧，任务应在定时器到期后的 drain 中完成。
    for _ in 0..100 {
        if done.get() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
        drainTasks();
    }
    assert!(done.get(), "tokio sleep 到期后任务应在 drain 中完成");
}

// ══ Kotlin 协程面：CoroutineScope / Job / Deferred ══

#[test]
fn scope_launch_job_lifecycle_and_cooperative_cancel() {
    let _context = ComposeContext::new();
    let ticks = mutableStateOf(0_u32);
    let counter = ticks;
    let scope = rememberCoroutineScope();

    let job = scope.launch(move |ctx| {
        async move {
            // 协作式取消：每轮检查 ctx.isActive()。
            for _ in 0..4 {
                ctx.delayFrames(1).await;
                if !ctx.isActive() {
                    return;
                }
                counter.set(counter.get() + 1);
            }
        }
    });
    assert!(job.isActive(), "刚启动的协程应为运行态");
    drainTasks(); // 第 1 轮：delayFrames 挂起
    drainTasks(); // 第 1 帧到期 → tick 1，继续挂到下一帧
    assert_eq!(ticks.get(), 1);
    drainTasks(); // tick 2
    assert_eq!(ticks.get(), 2);

    // 取消后不再推进。
    job.cancel();
    assert!(job.isCancelled());
    assert!(!job.isActive());
    drainTasks();
    drainTasks();
    drainTasks();
    assert_eq!(ticks.get(), 2, "取消后的协程不再被 poll 推进");

    // join 在取消态立即完成。
    let joined = Rc::new(std::cell::Cell::new(false));
    let joined_flag = joined.clone();
    spawnTask(
        async move {
            job.join().await;
            joined_flag.set(true);
        },
        None,
    );
    drainTasks();
    assert!(joined.get(), "join 已取消的协程应立即完成");
}

#[test]
fn scope_structured_cancel_stops_all_children() {
    let _context = ComposeContext::new();
    let scope = rememberCoroutineScope();
    let done = mutableStateOf(0_u32);
    let counter = done;

    for _ in 0..3 {
        scope.launch(move |ctx| {
            async move {
                ctx.delayFrames(2).await;
                counter.set(counter.get() + 1);
            }
        });
    }
    assert!(scope.isActive(), "三个子协程应处于运行态");
    drainTasks();
    scope.cancel();
    assert!(!scope.isActive(), "结构化取消后作用域应全部停止");
    drainTasks();
    drainTasks();
    drainTasks();
    assert_eq!(done.get(), 0, "取消后子协程不再写结果");
}

#[test]
fn async_task_deferred_await_returns_result_and_none_when_cancelled() {
    let _context = ComposeContext::new();
    let scope = rememberCoroutineScope();

    let deferred = scope.asyncTask(|ctx| async move {
        ctx.delayFrames(1).await;
        42_u32
    });
    drainTasks(); // 协程第一轮 poll：挂起
    let result = mutableStateOf(None::<u32>);
    let r = result;
    spawnTask(
        async move {
            let value = deferred.await;
            r.set(value);
        },
        None,
    );
    drainTasks(); // 协程体完成，写入结果（await 任务与体任务的 poll 顺序不定）
    drainTasks(); // await 拿到 Some(42)
    drainTasks();
    assert_eq!(result.get(), Some(42_u32), "deferred.await 取回协程结果");

    // 取消路径：await 返回 None。
    let cancelled = scope.asyncTask(|_ctx| async move { 7_u32 });
    cancelled.job().cancel();
    let sink = mutableStateOf(None::<u32>);
    let s = sink;
    spawnTask(
        async move {
            s.set(cancelled.await);
        },
        None,
    );
    drainTasks();
    assert_eq!(sink.get(), None, "被取消的 deferred.await 返回 None");
}
