//! 进度控件共享 token 与几何计算。

use crate::theme::Color;

/// 对齐 KMP `StrokeCap`（rustmp 的细矩形描边暂以 Butt 近似）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrokeCap {
    Butt,
    Round,
    Square,
}

pub struct ProgressIndicatorDefaults;

impl ProgressIndicatorDefaults {
    pub const TRACK_HEIGHT: f32 = 4.0;
    pub const STROKE_WIDTH: f32 = 4.0;
    pub const CIRCLE_SEGMENTS: usize = 48;
    /// 对齐 `ProgressIndicatorDefaults.GapSize`（该版本为 0）。
    pub const GAP_SIZE: f32 = 0.0;
    pub const STROKE_CAP: StrokeCap = StrokeCap::Butt;

    pub fn containerColor(scheme: &rustmp_runtime::runtime::Color) -> Color {
        [scheme[0], scheme[1], scheme[2], 0.24]
    }

    pub fn indicatorColor(scheme: &rustmp_runtime::runtime::Color) -> Color {
        *scheme
    }

    /// 对齐 `linearTrackColor`。
    pub fn linearTrackColor(scheme: &rustmp_runtime::runtime::Color) -> Color {
        Self::containerColor(scheme)
    }

    /// 对齐 `trackColor`。
    pub fn trackColor(scheme: &rustmp_runtime::runtime::Color) -> Color {
        Self::containerColor(scheme)
    }

    /// 对齐 `linearColor`。
    pub fn linearColor(scheme: &rustmp_runtime::runtime::Color) -> Color {
        Self::indicatorColor(scheme)
    }
}

/// 圆周进度估算：返回每个分段中心的 (x, y)。
pub fn circularProgressPoints(
    centerX: f32,
    centerY: f32,
    radius: f32,
    progress: f32,
    segments: usize,
) -> Vec<(f32, f32)> {
    let fraction = progress.clamp(0.0, 1.0);
    let count = ((segments as f32) * fraction).round() as usize;
    (0..count)
        .map(|index| {
            let angle = -std::f32::consts::FRAC_PI_2
                + std::f32::consts::TAU * index as f32 / segments as f32;
            (
                centerX + radius * angle.cos(),
                centerY + radius * angle.sin(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_tokens_match_kmp_defaults() {
        let primary = [0.2, 0.4, 0.8, 1.0];
        assert_eq!(ProgressIndicatorDefaults::GAP_SIZE, 0.0);
        assert_eq!(ProgressIndicatorDefaults::STROKE_CAP, StrokeCap::Butt);
        assert_eq!(ProgressIndicatorDefaults::linearTrackColor(&primary)[3], 0.24);
        assert_eq!(ProgressIndicatorDefaults::indicatorColor(&primary), primary);
    }

    #[test]
    fn circular_progress_points_follow_fraction() {
        let points = circularProgressPoints(50.0, 50.0, 20.0, 0.25, 48);
        assert_eq!(points.len(), 12);
        let first = points[0];
        assert!((first.0 - 50.0).abs() < 0.001);
        assert!(first.1 < 50.0);
    }
}
