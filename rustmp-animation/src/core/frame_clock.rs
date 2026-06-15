//! 对齐 KMP `MonotonicFrameClock`：帧时钟作为可注入对象传递，而非只能读全局驱动。
//!
//! 默认实现仍转发到 [`crate::driver`]，保持现有桌面帧泵不变；
//! `ManualFrameClock` 供测试/多窗口宿主注入独立时间线。

use std::cell::Cell;
use std::rc::Rc;

use crate::driver::{currentFrameTimeNanos, requestAnimFrames};

/// 帧时钟契约；语义对齐 `MonotonicFrameClock.withFrameNanos`。
pub trait FrameClock {
    /// 当前帧时间戳（纳秒）；尚未收到首帧时返回 `None`。
    fn currentTimeNanos(&self) -> Option<i64>;

    /// 请求下一帧（对齐 `withFrameNanos` 中的续帧请求）。
    fn requestFrame(&self);

    /// 在可用帧上执行回调；无帧时返回 `None`。
    fn withFrameNanos<R>(&self, onFrame: impl FnOnce(i64) -> R) -> Option<R> {
        self.currentTimeNanos().map(onFrame)
    }
}

/// 默认帧时钟：转发到当前驱动的 thread_local 时间线（基础设施例外）。
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultFrameClock;

impl FrameClock for DefaultFrameClock {
    fn currentTimeNanos(&self) -> Option<i64> {
        currentFrameTimeNanos()
    }

    fn requestFrame(&self) {
        requestAnimFrames();
    }
}

/// 测试/多窗口宿主的手动帧时钟：时间线与续帧请求都是实例状态。
#[derive(Clone, Debug, Default)]
pub struct ManualFrameClock {
    timeNanos: Rc<Cell<i64>>,
    hasFrame: Rc<Cell<bool>>,
    frameRequested: Rc<Cell<bool>>,
}

impl ManualFrameClock {
    pub fn new() -> Self {
        Self::default()
    }

    /// 提供一帧并推进时间。
    pub fn provideFrame(&self, timeNanos: i64) {
        self.timeNanos.set(timeNanos);
        self.hasFrame.set(true);
    }

    pub fn takeFrameRequest(&self) -> bool {
        self.frameRequested.take()
    }
}

impl FrameClock for ManualFrameClock {
    fn currentTimeNanos(&self) -> Option<i64> {
        self.hasFrame.get().then(|| self.timeNanos.get())
    }

    fn requestFrame(&self) {
        self.frameRequested.set(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_clock_owns_its_timeline() {
        let first = ManualFrameClock::new();
        let second = ManualFrameClock::new();
        assert_eq!(first.currentTimeNanos(), None);
        first.provideFrame(1_000_000);
        assert_eq!(first.currentTimeNanos(), Some(1_000_000));
        assert_eq!(second.currentTimeNanos(), None);
        assert_eq!(first.withFrameNanos(|nanos| nanos / 1000), Some(1000));
        first.requestFrame();
        assert!(first.takeFrameRequest());
        assert!(!second.takeFrameRequest());
    }
}
