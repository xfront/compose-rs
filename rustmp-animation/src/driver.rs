//! 帧驱动入口，对齐 Kotlin 侧的 `MonotonicFrameClock` + `withFrameNanos`。
//!
//! Kotlin 用协程挂起等待下一帧；本工程不引入协程，改为 **调用方按帧推进**：
//! 渲染层每帧调用一次 [`animationFrame`]，本模块把该帧时间戳分发给所有在跑的动画。
//!
//! 组合层动画（`animateFloatAsState` / `Transition` / `Animatable`）在
//! `disposableEffect` 里通过 [`onAnimationFrame`] 注册自己，作用域结束时自动注销。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rustmp_runtime::runtime::extension;

/// 一帧回调；参数为帧时间戳（纳秒），语义对齐 `withFrameNanos` 的 `frameTimeNanos`。
pub type FrameCallback = Rc<RefCell<dyn FnMut(i64)>>;

struct DriverState {
    frameTimeNanos: i64,
    hasFrame: bool,
    nextToken: u64,
    entries: Vec<(u64, FrameCallback)>,
    /// 连续帧请求：由 `requestAnimFrames` 置位，宿主在 `about_to_wait` 唯一消费。
    frameRequest: Cell<bool>,
    /// 一次性定点唤醒延时（秒），取多次请求中的最小值。
    wakeDelay: Cell<Option<f32>>,
    /// 宿主设定的帧间隔（秒）。默认 1/90（目标 90fps）；desktop 按显示器刷新率
    /// 覆盖为 `max(1/90, 1/refresh)`——刷新率低于 90Hz 时对齐刷新率，
    /// 避免请求超过 vsync 的帧被丢弃却照常烧重组/重绘 CPU。
    frameInterval: Cell<f32>,
}

impl Default for DriverState {
    fn default() -> Self {
        Self {
            frameTimeNanos: 0,
            hasFrame: false,
            nextToken: 1,
            entries: Vec::new(),
            frameRequest: Cell::new(false),
            wakeDelay: Cell::new(None),
            frameInterval: Cell::new(1.0 / 90.0),
        }
    }
}

fn driver() -> Rc<RefCell<DriverState>> {
    extension::<DriverState>()
}

/// 当前帧间隔（秒），动画 tickers 用它请求下一帧。
pub fn frameInterval() -> f32 {
    driver().borrow().frameInterval.get()
}

/// 宿主按显示器刷新率覆盖帧间隔；下限 1/90（目标 90fps），上限 1/30 防御异常值。
pub fn setFrameInterval(secs: f32) {
    let clamped = secs.clamp(1.0 / 90.0, 1.0 / 30.0);
    driver().borrow().frameInterval.set(clamped);
}

/// 动画注册句柄。由 `disposableEffect` 的清理分支调用 [`AnimationHandle::cancel`] 注销，
/// 对齐协程 Job 的取消语义。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimationHandle {
    token: u64,
}

impl AnimationHandle {
    /// 立即注销。
    pub fn cancel(self) {
        driver().borrow_mut().entries.retain(|(token, _)| *token != self.token);
    }

    /// 是否仍然在册。
    pub fn isActive(self) -> bool {
        driver().borrow().entries.iter().any(|(token, _)| *token == self.token)
    }
}

/// 注册一个逐帧回调，返回可注销的句柄。对齐 `withFrameNanos` 的「等待下一帧」。
pub fn onAnimationFrame(callback: impl FnMut(i64) + 'static) -> AnimationHandle {
    let handle = driver();
    let mut state = handle.borrow_mut();
    let token = state.nextToken;
    state.nextToken = state.nextToken.wrapping_add(1);
    state.entries.push((token, Rc::new(RefCell::new(callback))));
    AnimationHandle { token }
}

/// 注销指定句柄。重复注销是安全的。
pub fn cancelAnimationFrame(handle: AnimationHandle) {
    handle.cancel();
}

/// 请求宿主连续驱动帧。持久帧回调在确有工作时调用本函数，而不是注册新回调。
pub fn requestAnimFrames() {
    driver().borrow().frameRequest.set(true);
}

/// 非破坏读取是否有连续帧请求，对齐参考 `animations_requested()`。
pub fn animFramesRequested() -> bool {
    driver().borrow().frameRequest.get()
}

/// 宿主唯一消费点：读取并清除连续帧请求。
pub fn takeAnimFramesRequest() -> bool {
    driver().borrow().frameRequest.take()
}

/// 请求一次定点唤醒；多次请求取最小延时，避免把空闲宿主拖进 60fps。
pub fn requestAnimFrameAfter(delaySecs: f32) {
    let state = driver();
    let delay = delaySecs.max(0.0);
    let next = match state.borrow().wakeDelay.get() {
        Some(current) if current <= delay => Some(current),
        _ => Some(delay),
    };
    state.borrow().wakeDelay.set(next);
}

/// 宿主读取并清除最近一次定点唤醒延时。
pub fn takeWakeDelay() -> Option<f32> {
    driver().borrow().wakeDelay.take()
}

/// 当前在册帧回调数量（回归测试用）。
pub fn animationFrameCount() -> usize {
    driver().borrow().entries.len()
}

/// 推进一帧：把 `frameTimeNanos` 分发给所有在册回调。
///
/// 回调内部若再次注册/注销，不会影响本次分发（分发表先做快照）；
/// 若某个回调正在被借用（重入），本次跳过它而不是 panic。
pub fn animationFrame(frameTimeNanos: i64) {
    let handle = driver();
    {
        let mut state = handle.borrow_mut();
        state.frameTimeNanos = frameTimeNanos;
        state.hasFrame = true;
    }
    let snapshot: Vec<(u64, Rc<RefCell<dyn FnMut(i64)>>)> = handle.borrow().entries.clone();
    for (_token, callback) in snapshot {
        if let Ok(mut callback) = callback.try_borrow_mut() {
            callback(frameTimeNanos);
        }
    }
    // 离开帧上下文：与 `withFrameNanos` 返回后的行为一致。
    handle.borrow_mut().hasFrame = false;
}

/// 当前帧时间戳。不在动画帧内时返回 `None`，对齐 `withFrameNanos` 之外的
/// `MonotonicFrameClock` 缺失场景。
pub fn currentFrameTimeNanos() -> Option<i64> {
    let handle = driver();
    let state = handle.borrow();
    if state.hasFrame { Some(state.frameTimeNanos) } else { None }
}

/// 是否在动画帧上下文中。
pub fn hasFrameClock() -> bool {
    driver().borrow().hasFrame
}

/// 逐帧步长（纳秒），对齐 60Hz vsync。用于测试里手动推进动画。
pub const NANOSECONDS_PER_FRAME: i64 = 16_666_667;

/// 从 `startNanos` 起按固定步长推进 `frames` 帧。返回最后一帧的时间戳。
///
/// 主要服务测试与「无渲染器」场景：等价于连续调用 [`animationFrame`]。
pub fn advanceFrames(frames: usize, startNanos: i64, stepNanos: i64) -> i64 {
    let step = if stepNanos <= 0 {
        NANOSECONDS_PER_FRAME
    } else {
        stepNanos
    };
    let mut current = startNanos;
    for _ in 0..frames {
        current += step;
        animationFrame(current);
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_request_is_read_once() {
        let _ = takeAnimFramesRequest();
        let _ = takeWakeDelay();
        assert!(!animFramesRequested());
        requestAnimFrames();
        assert!(animFramesRequested());
        assert!(takeAnimFramesRequest());
        assert!(!animFramesRequested());
        assert!(!takeAnimFramesRequest());
    }

    #[test]
    fn wake_delay_keeps_smallest_pending_deadline() {
        let _ = takeWakeDelay();
        requestAnimFrameAfter(2.0);
        requestAnimFrameAfter(0.5);
        assert_eq!(takeWakeDelay(), Some(0.5));
        assert_eq!(takeWakeDelay(), None);
    }

    #[test]
    fn persistent_callback_does_not_multiply_when_frames_advance() {
        let _ = takeAnimFramesRequest();
        let before = animationFrameCount();
        let handle = onAnimationFrame(|_| requestAnimFrames());
        requestAnimFrames();
        for _ in 0..8 {
            assert!(takeAnimFramesRequest());
            animationFrame(0);
        }
        assert_eq!(animationFrameCount(), before + 1);
        handle.cancel();
        assert_eq!(animationFrameCount(), before);
    }
}
