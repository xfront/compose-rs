//! 对齐 `androidx.compose.foundation.gestures.DifferentialVelocityTracker`。
//!
//! 底层 `VelocityTracker1D` 用 100ms 滑动窗口做最小二乘线性拟合，
//! differential 模式先把相邻增量累加成位置，再求斜率（px/s）。

/// 二维速度（px/s）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Velocity {
    pub x: f32,
    pub y: f32,
}

impl Velocity {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };
}

/// 对齐 Compose `VelocityTracker1D`：单轴速度追踪。
#[derive(Clone, Debug)]
pub struct VelocityTracker1D {
    differential: bool,
    samples: Vec<(f64, f64)>,
    accumulated: f64,
    window_ms: f64,
}

impl Default for VelocityTracker1D {
    fn default() -> Self {
        Self::new(false)
    }
}

impl VelocityTracker1D {
    /// `isDataDifferential` 为 true 时，输入按增量累加成位置。
    pub fn new(is_data_differential: bool) -> Self {
        Self {
            differential: is_data_differential,
            samples: Vec::new(),
            accumulated: 0.0,
            window_ms: 100.0,
        }
    }

    /// 自定义滑动窗口（毫秒）。
    pub fn with_window(differential: bool, window_ms: f64) -> Self {
        let mut tracker = Self::new(differential);
        tracker.window_ms = window_ms.max(0.0);
        tracker
    }

    /// 对齐 `addDataPoint(timeMillis, value)`。
    pub fn addDataPoint(&mut self, time_millis: i64, value: f32) {
        let time = time_millis as f64;
        if let Some((last_time, _)) = self.samples.last() {
            if time < *last_time {
                self.resetTracking();
            }
        }
        let cutoff = time - self.window_ms;
        self.samples.retain(|(sample_time, _)| *sample_time >= cutoff - 1e-9);

        if self.differential {
            self.accumulated += value as f64;
            self.samples.push((time, self.accumulated));
        } else {
            self.samples.push((time, value as f64));
        }
    }

    pub fn isEmpty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn resetTracking(&mut self) {
        self.samples.clear();
        self.accumulated = 0.0;
    }

    /// 求窗口内位置对时间的斜率，返回 px/s；结果被裁剪到 `[-max_velocity, max_velocity]`。
    pub fn calculateVelocity(&self, max_velocity: f32) -> f32 {
        let count = self.samples.len();
        if count < 2 {
            return 0.0;
        }
        let t0 = self.samples[0].0;
        let mut sum_t = 0.0_f64;
        let mut sum_tt = 0.0_f64;
        let mut sum_v = 0.0_f64;
        let mut sum_tv = 0.0_f64;
        for (time, value) in &self.samples {
            let t = (time - t0) / 1000.0;
            sum_t += t;
            sum_tt += t * t;
            sum_v += *value;
            sum_tv += t * *value;
        }
        let n = count as f64;
        let denominator = n * sum_tt - sum_t * sum_t;
        if denominator <= 1e-9 {
            return 0.0;
        }
        let velocity = ((n * sum_tv - sum_t * sum_v) / denominator) as f32;
        velocity.clamp(-max_velocity.abs(), max_velocity.abs())
    }
}

/// 对齐 `DifferentialVelocityTracker.kt:23-42`：按 x/y 两个差分轴追踪速度。
#[derive(Clone, Debug)]
pub struct DifferentialVelocityTracker {
    x: VelocityTracker1D,
    y: VelocityTracker1D,
}

impl Default for DifferentialVelocityTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl DifferentialVelocityTracker {
    pub fn new() -> Self {
        Self {
            x: VelocityTracker1D::new(true),
            y: VelocityTracker1D::new(true),
        }
    }

    /// 对齐 `addDelta(timeMillis, delta)`。
    pub fn addDelta(&mut self, time_millis: i64, delta_x: f32, delta_y: f32) {
        self.x.addDataPoint(time_millis, delta_x);
        self.y.addDataPoint(time_millis, delta_y);
    }

    /// 对齐 `calculateVelocity()`，内部用 `Float.MAX_VALUE` 作为上限。
    pub fn calculateVelocity(&self) -> Velocity {
        Velocity {
            x: self.x.calculateVelocity(f32::MAX),
            y: self.y.calculateVelocity(f32::MAX),
        }
    }

    pub fn resetTracking(&mut self) {
        self.x.resetTracking();
        self.y.resetTracking();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differential_tracker_reports_constant_velocity() {
        let mut tracker = DifferentialVelocityTracker::new();
        tracker.addDelta(0, 10.0, -5.0);
        tracker.addDelta(16, 10.0, -5.0);
        tracker.addDelta(32, 10.0, -5.0);
        let velocity = tracker.calculateVelocity();
        assert!((velocity.x - 625.0).abs() < 1.0, "x={}", velocity.x);
        assert!((velocity.y + 312.5).abs() < 1.0, "y={}", velocity.y);
    }

    #[test]
    fn window_drops_old_samples_and_reset_clears() {
        let mut tracker = VelocityTracker1D::new(true);
        tracker.addDataPoint(0, 10.0);
        tracker.addDataPoint(16, 10.0);
        tracker.addDataPoint(200, 10.0);
        assert_eq!(tracker.calculateVelocity(f32::MAX), 0.0);
        tracker.resetTracking();
        assert!(tracker.isEmpty());
    }

    #[test]
    fn velocity_is_clamped() {
        let mut tracker = VelocityTracker1D::new(false);
        tracker.addDataPoint(0, 0.0);
        tracker.addDataPoint(16, 1000.0);
        assert_eq!(tracker.calculateVelocity(100.0), 100.0);
        assert_eq!(tracker.calculateVelocity(-100.0), 100.0);
    }
}
