//! 组合绑定的协程：合并原 `tasks.rs`（主线程任务泵）与 `async_rt.rs`（执行器接入），
//! 提供对齐 `kotlinx.coroutines` 的最小同步近似面：
//!
//! - `CoroutineScope` / `rememberCoroutineScope()`：对齐 `rememberCoroutineScope`，
//!   `scope.launch { }` 启动协程，`scope.cancel()` 结构化取消全部子协程；
//! - `Job`：`cancel` / `isActive` / `isCancelled` / `join`，对齐 kotlinx `Job`；
//! - `Deferred<R>`：本身实现 `Future`，`deferred.await` 取结果（None = 已取消），
//!   对齐 `async { }` / `await()`；
//! - `CoroutineContext`：协程体内经 `ctx.isActive()` / `ctx.delay(..).await`
//!   协作式检查取消与挂起，对齐 `coroutineContext` + `isActive()` / `delay`；
//! - `delay` / `delayFrames`：对齐 `delay` 与帧步进；
//! - `spawnBlocking` / `spawnBlockingCancellable`：对齐 `Dispatchers.IO` 的阻塞池，
//!   结果经 `postMainFromThread` 回投 GUI 线程。
//!
//! 调度模型：Future 始终在 GUI 主线程被 poll（RUNTIME arena 非 Send）；外部执行器
//! （tokio / async-std，feature 接入，tokio 优先）只负责「何时就绪」——定时器在
//! 后台线程运行，到期经 `MainWake` waker → `setMainWakeHook` 注入的唤醒钩子 →
//! 宿主泵帧 → `drainTasks` 续 poll。零依赖默认路径：主线程任务池每帧 poll +
//! 墙钟 `registerWake` 定点唤醒（宿主 `WaitUntil`）。
//!
//! 任务表与取消标记挂在 [`RuntimeData`](super::RuntimeData) 上；跨线程回投队列与
//! 唤醒钩子是与 `RUNTIME` 同级的基础设施静态项（业务状态不得使用）。

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Wake, Waker};
use std::time::{Duration, Instant};

use super::{currentComposer, with_rt, TaskId, WindowId};

// ══ 跨线程主线程队列与唤醒钩子（基础设施例外，对齐 compose-rs MAIN_TASKS / WAKE_HOOK）══
//
// `RUNTIME` 是主线程 thread_local，后台线程（tokio 定时器 reactor / 阻塞池）无法触碰；
// 异步执行器的「就绪通知」必须经线程安全队列 + 唤醒钩子回投主线程。这是与 `RUNTIME`
// 同级的唯一基础设施静态项，业务状态不得使用。

/// 后台线程 → 主线程的 Send 任务队列；宿主每帧 `drainMainTasks` 排空。
static MAIN_TASKS_SEND: Mutex<Vec<Box<dyn FnOnce() + Send + 'static>>> = Mutex::new(Vec::new());

/// 跨线程唤醒钩子：宿主入口注入「唤醒事件循环」闭包（如 `EventLoopProxy::send_event`）。
/// `MainWake` waker 与后台回投在入队后调用它，保证 `ControlFlow::Wait` 休眠期也能及时送达。
static MAIN_WAKE_HOOK: Mutex<Option<Box<dyn Fn() + Send + Sync + 'static>>> = Mutex::new(None);

/// 宿主注入跨线程唤醒钩子（事件循环创建后调用一次）。
pub fn setMainWakeHook(f: impl Fn() + Send + Sync + 'static) {
    if let Ok(mut hook) = MAIN_WAKE_HOOK.lock() {
        *hook = Some(Box::new(f));
    }
}

/// 后台线程回投主线程（Send 闭包）：入队后经唤醒钩子唤醒事件循环。
/// 任务在主线程 `drainMainTasks` 中执行，届时可安全触碰 `MutableState`。
pub fn postMainFromThread(task: impl FnOnce() + Send + 'static) {
    if let Ok(mut queue) = MAIN_TASKS_SEND.lock() {
        queue.push(Box::new(task));
    }
    invokeMainWakeHook();
}

fn invokeMainWakeHook() {
    if let Ok(hook) = MAIN_WAKE_HOOK.lock() {
        if let Some(f) = hook.as_ref() {
            f();
        }
    }
}

/// 供 `wakeMain` 触发宿主泵帧（任务等待自定义 IO 时显式调用）。
pub fn wakeMainHook() {
    invokeMainWakeHook();
}

type BoxFuture = Pin<Box<dyn Future<Output = ()>>>;

// ════════════════════════ 作用域与任务表（主线程任务泵）════════════════════════

/// 任务所属的组合作用域：显式携带窗口与 scope，事件回调启动的任务也有明确 owner。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskScope {
    pub window: WindowId,
    pub scope: u32,
}

impl TaskScope {
    /// 取当前组合作用域；不在组合上下文中时 scope 为 `u32::MAX`（不随窗口自动取消）。
    pub fn current() -> Self {
        let composer = currentComposer();
        Self {
            window: composer.window(),
            scope: composer.scope().unwrap_or(u32::MAX),
        }
    }

    /// 在该作用域启动一个任务。
    pub fn launch<F>(self, future: F) -> TaskId
    where
        F: Future<Output = ()> + 'static,
    {
        spawnTask(future, Some(self))
    }
}

/// 当前组合的作用域句柄；读取当前 Composer 以登记重组依赖。
pub fn rememberTaskScope() -> TaskScope {
    TaskScope::current()
}

/// 任务 waker：外部执行器线程（tokio / async-std 定时器、阻塞池）唤醒 Future 时，
/// 经跨线程唤醒钩子通知宿主泵一帧，宿主随后在主线程 poll 任务。
///
/// 仅 Waker 本身用 `Arc`（标准库 `Wake` 要求）——节点/状态/作用域仍全部 arena 化。
/// 无钩子时（测试 / headless）唤醒被忽略：任务仍随每帧 drain 被推进。
struct MainWake;

impl Wake for MainWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        invokeMainWakeHook();
    }
}

fn taskWaker() -> Waker {
    Waker::from(Arc::new(MainWake))
}

/// 任务表条目；`None` future 表示已取消或正在被 poll。
pub(crate) struct AsyncTaskEntry {
    pub future: Option<BoxFuture>,
    pub cancelled: bool,
    pub owner: Option<TaskScope>,
    pub frame: u64,
}

/// 启动可 poll 的异步任务，返回任务句柄。
pub fn spawnTask<F>(future: F, owner: Option<TaskScope>) -> TaskId
where
    F: Future<Output = ()> + 'static,
{
    let id = with_rt(|rt| {
        let id = rt.next_task;
        rt.next_task = rt.next_task.wrapping_add(1);
        rt.async_tasks.insert(
            id,
            AsyncTaskEntry {
                future: Some(Box::pin(future)),
                cancelled: false,
                owner,
                frame: 0,
            },
        );
        id
    });
    TaskId(id)
}

/// 取消任务：置位并把 Future 移出表，在借用外析构，避免 Future 的 `Drop` 重入运行时。
pub fn cancelTask(task: TaskId) {
    let future = with_rt(|rt| {
        rt.tasks.insert(task.raw(), true);
        let entry = rt.async_tasks.get_mut(&task.raw());
        match entry {
            Some(entry) => {
                entry.cancelled = true;
                entry.future.take()
            }
            None => None,
        }
    });
    drop(future);
}

/// 任务是否已取消（兼容旧的同步任务标记）。
pub fn isTaskCancelled(task: TaskId) -> bool {
    with_rt(|rt| {
        if let Some(cancelled) = rt.tasks.get(&task.raw()).copied() {
            return cancelled;
        }
        rt.async_tasks
            .get(&task.raw())
            .map(|entry| entry.cancelled)
            .unwrap_or(true)
    })
}

/// 主线程任务泵：每个未完成 Future 每帧 poll 一次，返回是否仍有未完成的任务。
pub fn drainTasks() -> bool {
    let waker = taskWaker();
    let mut context = TaskContext::from_waker(&waker);
    let mut pending = Vec::new();
    let mut completed = Vec::new();
    let batch: Vec<(u32, BoxFuture)> = with_rt(|rt| {
        rt.task_wake = None;
        rt.async_tasks
            .iter_mut()
            .filter_map(|(id, entry)| {
                if entry.cancelled { return None; }
                entry.future.take().map(|future| (*id, future))
            })
            .collect()
    });
    for (id, mut future) in batch {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(()) => completed.push(id),
            Poll::Pending => pending.push((id, future)),
        }
    }
    with_rt(|rt| {
        for id in completed {
            rt.async_tasks.remove(&id);
            rt.tasks.remove(&id);
        }
        for (id, future) in pending {
            if let Some(entry) = rt.async_tasks.get_mut(&id) {
                if !entry.cancelled {
                    entry.future = Some(future);
                    entry.frame += 1;
                }
            }
        }
        !rt.async_tasks.is_empty()
    })
}

/// 任务在下次 poll 前登记的最早唤醒时间（秒），供事件循环 `WaitUntil` 使用。
pub fn takeTaskWakeDelay() -> Option<f32> {
    with_rt(|rt| {
        let delay = rt.task_wake.map(|deadline| {
            deadline.saturating_duration_since(Instant::now()).as_secs_f32().max(0.0)
        });
        rt.task_wake = None;
        delay
    })
}

#[cfg(not(any(feature = "tokio", feature = "async-std")))]
fn registerWake(deadline: Instant) {
    with_rt(|rt| {
        rt.task_wake = Some(match rt.task_wake {
            Some(existing) if existing < deadline => existing,
            _ => deadline,
        });
    });
}

// ════════════════════════ 挂起函数：delay / delayFrames ═════════════════════════

/// 可取消的延时（对齐 `kotlinx.coroutines.delay`）。
///
/// - `tokio` feature：定时等待在 tokio 后台 worker 上运行，到期经 `MainWake`
///   唤醒钩子通知宿主续帧（见 [`delayFuture`]）；
/// - `async-std` feature：`async_std::task::sleep`；
/// - 默认（零依赖）：墙钟 + `registerWake` 定点唤醒（宿主 `WaitUntil`）。
///
/// Future 本体始终在 GUI 主线程 poll，不阻塞事件循环。
#[cfg(feature = "tokio")]
pub async fn sleep(duration: Duration) {
    if duration.is_zero() {
        return;
    }
    delayFuture(duration).await;
}

#[cfg(all(feature = "async-std", not(feature = "tokio")))]
pub async fn sleep(duration: Duration) {
    async_std::task::sleep(duration).await;
}

#[cfg(not(any(feature = "tokio", feature = "async-std")))]
pub async fn sleep(duration: Duration) {
    let deadline = Instant::now() + duration;
    std::future::poll_fn(move |_| {
        if Instant::now() >= deadline {
            Poll::Ready(())
        } else {
            registerWake(deadline);
            Poll::Pending
        }
    })
    .await
}

/// `sleep` 的 Kotlin 别名（对齐 `kotlinx.coroutines.delay`）。
pub async fn delay(duration: Duration) {
    sleep(duration).await;
}

/// 等待若干帧（由任务泵推进，适合测试与确定性的动画时序）。
pub async fn delayFrames(frames: u32) {
    let mut remaining = frames;
    std::future::poll_fn(move |_| {
        if remaining == 0 {
            Poll::Ready(())
        } else {
            remaining -= 1;
            Poll::Pending
        }
    })
    .await
}

/// 当前任务的 poll 次数（测试用；无任务时返回 0）。
pub fn taskFrame(id: TaskId) -> u64 {
    with_rt(|rt| rt.async_tasks.get(&id.raw()).map(|entry| entry.frame).unwrap_or(0))
}

// ════════════════════════ 主线程回投 ═════════════════════════

/// 跨线程回投到主线程队列（主线程调用；事件循环在重组前 drain）。
/// 后台线程请用 [`postMainFromThread`]（Send 闭包 + 唤醒钩子）。
pub fn postToMain(task: impl FnOnce() + 'static) {
    with_rt(|rt| rt.main_tasks.push(Box::new(task)));
}

/// 取出并执行主线程回投任务（主线程任务池 + 后台线程回投队列）。
/// 重组前调用——此时运行时借用尚未建立，任务内可安全 `MutableState::set`。
pub fn drainMainTasks() {
    let tasks = with_rt(|rt| std::mem::take(&mut rt.main_tasks));
    for task in tasks {
        task();
    }
    let posted = if let Ok(mut queue) = MAIN_TASKS_SEND.lock() {
        std::mem::take(&mut *queue)
    } else {
        Vec::new()
    };
    for task in posted {
        task();
    }
}

/// 便于 runtime 模块按窗口清理任务的辅助函数。
pub(crate) fn dispose_tasks_for_window(window: WindowId) {
    with_rt(|rt| {
        let scopes: Vec<TaskScope> = rt
            .async_tasks
            .values()
            .filter_map(|entry| entry.owner)
            .filter(|owner| owner.window == window)
            .collect();
        for scope in scopes {
            for entry in rt.async_tasks.values_mut() {
                if entry.owner == Some(scope) {
                    entry.cancelled = true;
                    entry.future = None;
                }
            }
        }
        rt.async_tasks.retain(|_, entry| !entry.cancelled);
    });
}

// ════════════════════════ Kotlin 协程面：Job / Deferred / CoroutineScope ═════════════════════════

/// 协程内部上下文（对齐 `coroutineContext`）：协程体用它检查取消并挂起。
///
/// 捕获进 `launch` 的 async 块即可协作式响应取消：
/// `scope.launch(move |ctx| async move { while ctx.isActive() { ...; ctx.delay(d).await; } })`。
#[derive(Clone)]
pub struct CoroutineContext {
    job: Job,
    owner: TaskScope,
}

impl CoroutineContext {
    /// 协程是否仍在运行（对齐 `Job.isActive`）。
    pub fn isActive(&self) -> bool {
        self.job.isActive()
    }

    /// 协程是否已被取消（对齐 `Job.isCancelled`）。
    pub fn isCancelled(&self) -> bool {
        self.job.isCancelled()
    }

    /// 挂起一段时间（对齐 `delay`）；与顶层 [`delay`] 等价，挂在此处便于在协程体内书写。
    pub fn delay(&self, duration: Duration) -> impl Future<Output = ()> + 'static {
        sleep(duration)
    }

    /// 等待若干帧。
    pub fn delayFrames(&self, frames: u32) -> impl Future<Output = ()> + 'static {
        delayFrames(frames)
    }

    /// 协程所属的组合作用域（供体内再派生子任务）。
    pub fn owner(&self) -> TaskScope {
        self.owner
    }
}

/// 协程生命周期句柄（对齐 kotlinx `Job`）。
#[derive(Clone)]
pub struct Job {
    id: TaskId,
    shared: Arc<Mutex<JobShared>>,
}

#[derive(Default)]
struct JobShared {
    cancelled: bool,
    done: bool,
}

impl Job {
    fn fromShared(id: TaskId, shared: Arc<Mutex<JobShared>>) -> Self {
        Self { id, shared }
    }

    /// 取消协程（对齐 `Job.cancel`）：任务被移出任务表，Future 随即析构。
    /// 协程体内的协作检查请配合 [`CoroutineContext::isActive`] 使用。
    pub fn cancel(&self) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.cancelled = true;
        }
        cancelTask(self.id);
    }

    /// 协程是否仍在运行。
    pub fn isActive(&self) -> bool {
        match self.shared.lock() {
            Ok(shared) => !shared.cancelled && !shared.done,
            Err(_) => false,
        }
    }

    /// 协程是否已被取消。
    pub fn isCancelled(&self) -> bool {
        matches!(self.shared.lock(), Ok(shared) if shared.cancelled)
    }

    /// 协程是否已完成（完成或被取消）。
    pub fn isCompleted(&self) -> bool {
        match self.shared.lock() {
            Ok(shared) => shared.done || shared.cancelled,
            Err(_) => true,
        }
    }

    /// 等待协程结束（对齐 `Job.join`）；协程被取消时立即返回。
    pub fn join(&self) -> impl Future<Output = ()> + 'static {
        let shared = self.shared.clone();
        std::future::poll_fn(move |_| {
            match shared.lock() {
                Ok(state) if state.done || state.cancelled => Poll::Ready(()),
                Ok(_) => Poll::Pending,
                Err(_) => Poll::Ready(()),
            }
        })
    }

    /// 底层任务句柄（兼容 `cancelTask` / `isTaskCancelled` 旧 API）。
    pub fn taskId(&self) -> TaskId {
        self.id
    }
}

/// 带结果的协程（对齐 kotlinx `Deferred`）：本身实现 `Future`，
/// `deferred.await` 返回 `Some(结果)`；协程被取消时返回 `None`
/// （对应 Kotlin 的 `CancellationException` 路径，这里用 `None` 表达）。
pub struct Deferred<R> {
    job: Job,
    result: Arc<Mutex<Option<R>>>,
}

impl<R: 'static> Deferred<R> {
    /// 对应协程的 `Job` 句柄。
    pub fn job(&self) -> Job {
        self.job.clone()
    }

    /// 已完成时取走结果（不等待）；未完成或已取消返回 `None`。
    pub fn getCompleted(&self) -> Option<R> {
        self.result.lock().ok().and_then(|mut slot| slot.take())
    }
}

impl<R: 'static> Future for Deferred<R> {
    type Output = Option<R>;

    fn poll(self: Pin<&mut Self>, _cx: &mut TaskContext<'_>) -> Poll<Self::Output> {
        // 结果由包装协程在主线程任务泵中写入；await 也运行在同一泵上，
        // 故无需额外的 waker 登记——下一帧 drain 会再次 poll 本 Future。
        match self.result.lock() {
            Ok(mut slot) => {
                if let Some(value) = slot.take() {
                    return Poll::Ready(Some(value));
                }
            }
            Err(_) => return Poll::Ready(None),
        }
        if self.job.isCancelled() {
            return Poll::Ready(None);
        }
        Poll::Pending
    }
}

/// 结构化并发作用域（对齐 kotlinx `CoroutineScope`）：
/// 从这里 `launch` / `asyncTask` 出发的协程都登记在本作用域下，
/// [`CoroutineScope::cancel`] 一次性取消全部子协程。
///
/// 组合内用 [`rememberCoroutineScope`] 创建；任务 owner 绑定当前
/// `(窗口, 作用域)`，窗口销毁时自动清理（见 `dispose_tasks_for_window`）。
#[derive(Clone)]
pub struct CoroutineScope {
    owner: TaskScope,
    jobs: Arc<Mutex<Vec<Job>>>,
}

impl CoroutineScope {
    fn new(owner: TaskScope) -> Self {
        Self { owner, jobs: Arc::new(Mutex::new(Vec::new())) }
    }

    fn track(&self, job: Job) -> Job {
        if let Ok(mut jobs) = self.jobs.lock() {
            // 顺手压实：清掉已完成的句柄，避免长期驻留的 scope 线性增长。
            jobs.retain(|job| job.isActive());
            jobs.push(job.clone());
        }
        job
    }

    /// 启动一个不产出结果的协程（对齐 `scope.launch { }`）。
    ///
    /// `block` 收到 [`CoroutineContext`]，返回 async 块：
    /// `scope.launch(|ctx| async move { ... ctx.delay(d).await ... })`。
    pub fn launch<F, B>(&self, block: B) -> Job
    where
        B: FnOnce(CoroutineContext) -> F + 'static,
        F: Future<Output = ()> + 'static,
    {
        // 生命周期状态先建好：协程体内的 ctx 与外层 Job 共享同一份，
        // ctx 只读（isActive / isCancelled），取消统一走外层 Job::cancel。
        let shared: Arc<Mutex<JobShared>> = Arc::new(Mutex::new(JobShared::default()));
        let body_shared = shared.clone();
        let owner = self.owner;
        let id = spawnTask(
            async move {
                let ctx = CoroutineContext { owner, job: Job::fromShared(TaskId(0), body_shared.clone()) };
                block(ctx).await;
                if let Ok(mut shared) = body_shared.lock() {
                    shared.done = true;
                }
            },
            Some(self.owner),
        );
        self.track(Job::fromShared(id, shared))
    }

    /// 启动一个带结果的协程（对齐 `scope.async { }`）；
    /// `deferred.await` 取结果（None = 被取消）。
    pub fn asyncTask<R, F, B>(&self, block: B) -> Deferred<R>
    where
        B: FnOnce(CoroutineContext) -> F + 'static,
        F: Future<Output = R> + 'static,
        R: 'static,
    {
        let shared: Arc<Mutex<JobShared>> = Arc::new(Mutex::new(JobShared::default()));
        let result: Arc<Mutex<Option<R>>> = Arc::new(Mutex::new(None));
        let body_shared = shared.clone();
        let body_result = result.clone();
        let owner = self.owner;
        let id = spawnTask(
            async move {
                let ctx = CoroutineContext { owner, job: Job::fromShared(TaskId(0), body_shared.clone()) };
                let value = block(ctx).await;
                if let Ok(mut slot) = body_result.lock() {
                    *slot = Some(value);
                }
                if let Ok(mut shared) = body_shared.lock() {
                    shared.done = true;
                }
            },
            Some(self.owner),
        );
        let deferred = Deferred { job: Job::fromShared(id, shared), result };
        self.track(deferred.job.clone());
        deferred
    }

    /// 取消本作用域下全部子协程（对齐 `scope.cancel()`）。
    pub fn cancel(&self) {
        if let Ok(mut jobs) = self.jobs.lock() {
            for job in jobs.iter() {
                job.cancel();
            }
            jobs.clear();
        }
    }

    /// 是否仍有运行中的子协程。
    pub fn isActive(&self) -> bool {
        match self.jobs.lock() {
            Ok(jobs) => jobs.iter().any(|job| job.isActive()),
            Err(_) => false,
        }
    }
}

/// 组合内创建协程作用域（对齐 `rememberCoroutineScope`）。
///
/// 作用域句柄本身零状态（owner 取自当前 Composer）；任务取消由
/// `spawnTask` 的 owner 绑定承载，窗口销毁时自动清理。
#[allow(non_snake_case)]
pub fn rememberCoroutineScope() -> CoroutineScope {
    CoroutineScope::new(TaskScope::current())
}

// ════════════════════════ 阻塞池（Dispatchers.IO 近似）════════════════════════

/// 在 GUI 主线程 poll 一个 Future，返回可取消的任务句柄。
/// 与 [`spawnTask`] 等价，提供与执行器实现无关的统一入口。
pub fn spawn(future: impl Future<Output = ()> + 'static) -> TaskId {
    spawnTask(future, None)
}

/// 阻塞任务（IO / CPU 密集，对齐 `Dispatchers.IO` + `withContext` 的回投形态）：
/// 在执行器的阻塞池执行，结果经主线程队列回投。
///
/// `done` 在 GUI 线程执行，可直接更新 `MutableState`。
#[cfg(feature = "tokio")]
pub fn spawnBlocking<F, R>(f: F, done: impl FnOnce(R) + Send + 'static)
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    tokioHandle().spawn_blocking(move || {
        let result = f();
        postMainFromThread(move || done(result));
    });
}

#[cfg(all(feature = "async-std", not(feature = "tokio")))]
pub fn spawnBlocking<F, R>(f: F, done: impl FnOnce(R) + Send + 'static)
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    async_std::task::spawn_blocking(move || {
        let result = f();
        postMainFromThread(move || done(result));
    });
}

#[cfg(not(any(feature = "tokio", feature = "async-std")))]
pub fn spawnBlocking<F, R>(f: F, done: impl FnOnce(R) + Send + 'static)
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    std::thread::spawn(move || {
        let result = f();
        postMainFromThread(move || done(result));
    });
}

/// 阻塞任务的取消令牌。可在任意线程读 `is_cancelled`，调用 `cancel` 后所有读处立即看到。
///
/// 与 `TaskId` 的区别：`TaskId` 取消的是主线程 poll 的 Future；这里面向阻塞池里的
/// 长任务（文件复制、批量 IO），由任务自己在每个工作单元检查令牌后收尾。
#[derive(Clone, Debug)]
pub struct CancelToken(Arc<std::sync::atomic::AtomicBool>);

impl CancelToken {
    /// 新建一个未取消的令牌。测试或手写阻塞任务可用它替代 [`spawnBlockingCancellable`]。
    pub fn new() -> Self {
        Self(Arc::new(std::sync::atomic::AtomicBool::new(false)))
    }

    /// 请求停止。可多次调用，也可从任意线程调用。
    pub fn cancel(&self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// 任务是否应当停下。
    pub fn is_cancelled(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Relaxed)
    }
}

impl Default for CancelToken {
    fn default() -> Self {
        Self::new()
    }
}

/// 带取消令牌的阻塞任务，返回句柄供 UI 侧请求停止。
///
/// `f` 收到令牌后应在每个工作单元检查 `is_cancelled()`，自行清理半成品；
/// `done` 仍在 GUI 线程执行，可以选择是否把「已取消」回投给状态层。
#[cfg(feature = "tokio")]
pub fn spawnBlockingCancellable<F, R>(
    f: F,
    done: impl FnOnce(R) + Send + 'static,
) -> CancelToken
where
    F: FnOnce(CancelToken) -> R + Send + 'static,
    R: Send + 'static,
{
    let token = CancelToken::new();
    let task_token = token.clone();
    tokioHandle().spawn_blocking(move || {
        let result = f(task_token);
        postMainFromThread(move || done(result));
    });
    token
}

#[cfg(all(feature = "async-std", not(feature = "tokio")))]
pub fn spawnBlockingCancellable<F, R>(
    f: F,
    done: impl FnOnce(R) + Send + 'static,
) -> CancelToken
where
    F: FnOnce(CancelToken) -> R + Send + 'static,
    R: Send + 'static,
{
    let token = CancelToken::new();
    let task_token = token.clone();
    async_std::task::spawn_blocking(move || {
        let result = f(task_token);
        postMainFromThread(move || done(result));
    });
    token
}

#[cfg(not(any(feature = "tokio", feature = "async-std")))]
pub fn spawnBlockingCancellable<F, R>(
    f: F,
    done: impl FnOnce(R) + Send + 'static,
) -> CancelToken
where
    F: FnOnce(CancelToken) -> R + Send + 'static,
    R: Send + 'static,
{
    let token = CancelToken::new();
    let task_token = token.clone();
    std::thread::spawn(move || {
        let result = f(task_token);
        postMainFromThread(move || done(result));
    });
    token
}

/// 请求宿主泵一帧（任务内部等待自定义 IO 就绪时可显式调用，缩短空等）。
pub fn wakeMain() {
    wakeMainHook();
}

// ════════════════════════ 执行器接入（feature 门控）════════════════════════

// 同时开启 tokio / async-std 时 API 全部走 tokio（优先策略）；
// 此 shim 保持 async-std 依赖被引用，避免 manifest 的 unused dependency 告警。
#[cfg(all(feature = "tokio", feature = "async-std"))]
#[allow(dead_code)]
const ASYNC_STD_LINK_SHIM: fn() = || {
    let _ = async_std::task::spawn(async {});
};

/// tokio 宿主：句柄挂 runtime 扩展槽，进程内首次使用时惰性创建。
///
/// 用 multi_thread runtime（worker 线程由 tokio 自管，定时器 / IO reactor 独立于
/// `block_on`）。`Runtime` 刻意泄漏为进程级基础设施（对齐 compose-rs 的后台驱动
/// 线程永不返回）：若随主线程 TLS 析构 drop，会在 TLS 销毁期与 tokio 内部
/// thread_local 竞争导致 abort；进程退出时 worker 线程随进程一并结束。
#[cfg(feature = "tokio")]
pub(crate) fn tokioHandle() -> tokio::runtime::Handle {
    use crate::runtime::extension;

    struct TokioHost {
        handle: tokio::runtime::Handle,
    }

    impl Default for TokioHost {
        fn default() -> Self {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(1)
                .thread_name("rustmp-tokio")
                .build()
                .expect("rustmp: create tokio runtime");
            let handle = rt.handle().clone();
            std::mem::forget(rt);
            Self { handle }
        }
    }

    let host = extension::<TokioHost>();
    host.borrow().handle.clone()
}

/// tokio 定时器 Future：定时等待完全在 tokio worker 线程上运行
/// （`tokio::spawn` + `tokio::time::sleep`），到期后置位完成标志并唤醒
/// 记录的 Waker（经 `MainWake` → 唤醒钩子 → 宿主泵帧）。
///
/// 主线程只 poll 这层轻量包装（读标志 + 挂 Waker），不在主线程 poll
/// tokio 的 `Sleep`——`TimerEntry` 若随主线程 TLS 析构会在销毁期崩溃。
/// 零时长直接在首个 poll 完成（与默认墙钟实现语义一致）。
#[cfg(feature = "tokio")]
pub(crate) fn delayFuture(duration: Duration) -> impl Future<Output = ()> + 'static {
    struct Delay {
        duration: Duration,
        started: bool,
        done: Arc<AtomicBool>,
        waker: Arc<Mutex<Option<Waker>>>,
    }

    impl Future for Delay {
        type Output = ();

        fn poll(
            self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<()> {
            let this = self.get_mut();
            if this.done.load(Ordering::SeqCst) {
                return std::task::Poll::Ready(());
            }
            if !this.started {
                this.started = true;
                let done = this.done.clone();
                let waker_slot = this.waker.clone();
                let duration = this.duration;
                tokioHandle().spawn(async move {
                    tokio::time::sleep(duration).await;
                    done.store(true, Ordering::SeqCst);
                    if let Ok(mut slot) = waker_slot.lock() {
                        if let Some(waker) = slot.take() {
                            waker.wake();
                        }
                    }
                });
            }
            if let Ok(mut slot) = this.waker.lock() {
                *slot = Some(cx.waker().clone());
            }
            std::task::Poll::Pending
        }
    }

    Delay {
        duration,
        started: false,
        done: Arc::new(AtomicBool::new(false)),
        waker: Arc::new(Mutex::new(None)),
    }
}

#[cfg(feature = "tokio")]
use std::sync::atomic::{AtomicBool, Ordering};
