//! 跨平台帧调度策略：对齐 compose-rs `render::host` 的 wake delay 合并逻辑。

/// 取两个可选延迟中的较小者（对齐 KMP `MonotonicFrameClock`）。
pub fn minWakeDelay(a: Option<f32>, b: Option<f32>) -> Option<f32> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}
