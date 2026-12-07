//! 异步接入回归（三种 feature 组合共用同一份测试）：
//! - 默认（零依赖）：主线程任务池 + 墙钟帧唤醒；
//! - `--features tokio`：tokio 定时器 + 阻塞池；
//! - `--features async-std`：async-std 定时器 + 阻塞池。
//!
//! Future 在主线程 poll（可直接改 MutableState），外部执行器只负责就绪唤醒。
//! 两项断言放在同一测试中：全局跨线程投递队列 `MAIN_TASKS` 要求同线程顺序执行。

use compose::async_rt::{CancelToken, sleep, spawn, spawn_blocking, spawn_blocking_cancellable};
use compose::runtime::{advance_frame, drain_main_tasks, mutable_state_of};
use std::time::Duration;

fn pump_until(mut done: impl FnMut() -> bool) -> bool {
    for _ in 0..400 {
        std::thread::sleep(Duration::from_millis(5));
        advance_frame(1.0 / 60.0);
        drain_main_tasks();
        if done() {
            return true;
        }
    }
    false
}

#[test]
fn async_sleep_and_blocking_result_resume_on_main() {
    let done = mutable_state_of(false);
    let d2 = done;
    spawn(async move {
        sleep(Duration::from_millis(30)).await;
        d2.set(true); // await 前后都可直写线程局部状态（证明 Future poll 在主线程）
    });
    assert!(
        pump_until(|| done.get()),
        "sleep 到期后应恢复执行并置位状态"
    );

    let result = mutable_state_of(0i32);
    let r2 = result;
    spawn_blocking(|| 42i32, move |value| r2.set(value));
    assert!(
        pump_until(|| result.get() == 42),
        "阻塞任务结果应经 post_to_main 回投主线程"
    );
}

#[test]
fn blocking_task_can_be_cancelled_from_main() {
    // 令牌本身跨线程可见：创建后未取消，主线程取消后阻塞线程立刻读到。
    let t = CancelToken::new();
    let worker = t.clone();
    assert!(!worker.is_cancelled());
    t.cancel();
    assert!(worker.is_cancelled(), "取消状态应跨 clone 共享");

    // spawn_blocking_cancellable 把同一张令牌交给任务，任务观察到后即收尾。
    let stopped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let s2 = stopped.clone();
    let token = spawn_blocking_cancellable(
        move |token| {
            while !token.is_cancelled() {
                std::thread::sleep(Duration::from_millis(1));
            }
            s2.store(true, std::sync::atomic::Ordering::Relaxed);
        },
        |()| {},
    );
    token.cancel();
    for _ in 0..200 {
        if stopped.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("取消后阻塞任务应尽快收尾");
}
