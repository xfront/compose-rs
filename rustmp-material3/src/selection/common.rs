//! 选择控件共享：三态枚举、尺寸 token、启用色与滑杆几何。

use crate::common::withAlpha;
use crate::theme::Color;

/// 对齐 `Checkbox` 的三态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckboxState {
    Unchecked,
    Checked,
    Indeterminate,
}

impl CheckboxState {
    /// 推进三态：Unchecked → Checked → Indeterminate → Unchecked。
    pub fn next(self) -> Self {
        match self {
            CheckboxState::Unchecked => CheckboxState::Checked,
            CheckboxState::Checked => CheckboxState::Indeterminate,
            CheckboxState::Indeterminate => CheckboxState::Unchecked,
        }
    }
}

pub struct SelectionDefaults;

impl SelectionDefaults {
    pub const CHECKBOX_SIZE: f32 = 18.0;
    pub const RADIO_SIZE: f32 = 20.0;
    pub const SWITCH_WIDTH: f32 = 52.0;
    pub const SWITCH_HEIGHT: f32 = 32.0;
    pub const SLIDER_HEIGHT: f32 = 48.0;
    pub const SLIDER_TRACK_HEIGHT: f32 = 4.0;
    pub const SLIDER_THUMB_SIZE: f32 = 20.0;
}

pub(crate) fn enabledColor(base: Color, enabled: bool, scheme: &rustmp_runtime::runtime::Color) -> Color {
    if enabled {
        base
    } else {
        withAlpha(*scheme, 0.38)
    }
}

/// 对齐 `Slider` 的确定性视觉计算：给定值返回轨道比例与 thumb 中心。
pub fn sliderGeometry(
    x: f32,
    _y: f32,
    width: f32,
    _height: f32,
    value: f32,
    valueRange: (f32, f32),
) -> (f32, f32) {
    let (start, end) = valueRange;
    let fraction = if end <= start {
        0.0
    } else {
        ((value - start) / (end - start)).clamp(0.0, 1.0)
    };
    let thumbX = x + SelectionDefaults::SLIDER_THUMB_SIZE / 2.0
        + fraction * (width - SelectionDefaults::SLIDER_THUMB_SIZE);
    (fraction, thumbX.min(x + width))
}

/// `sliderGeometry` 的逆运算：把指针 x 映射回值域，供拖动时更新值。
/// 轨道有效区间为 `[x + half, x + width - half]`，与 thumb 中心轨迹一致。
pub fn sliderValueFromX(px: f32, x: f32, width: f32, valueRange: (f32, f32)) -> f32 {
    let (start, end) = valueRange;
    let span = width - SelectionDefaults::SLIDER_THUMB_SIZE;
    if end <= start || span <= 0.0 {
        return start;
    }
    let half = SelectionDefaults::SLIDER_THUMB_SIZE / 2.0;
    let fraction = ((px - x - half) / span).clamp(0.0, 1.0);
    start + fraction * (end - start)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_geometry_is_clamped_to_range() {
        let (fraction, thumb) = sliderGeometry(10.0, 0.0, 100.0, 48.0, 75.0, (50.0, 150.0));
        assert!((fraction - 0.25).abs() < 0.001);
        assert!(thumb > 10.0 && thumb < 110.0);
        let (fraction, _) = sliderGeometry(0.0, 0.0, 100.0, 48.0, -10.0, (0.0, 10.0));
        assert_eq!(fraction, 0.0);
    }

    #[test]
    fn slider_value_from_x_inverts_geometry() {
        let x = 10.0;
        let width = 100.0;
        let range = (0.0, 1.0);
        // thumb 中心在 x+half 时为最小值，在 x+width-half 时为最大值。
        assert!((sliderValueFromX(x + 10.0, x, width, range) - 0.0).abs() < 0.001);
        assert!((sliderValueFromX(x + width - 10.0, x, width, range) - 1.0).abs() < 0.001);
        let (_, thumb) = sliderGeometry(x, 0.0, width, 48.0, 0.25, range);
        assert!((sliderValueFromX(thumb, x, width, range) - 0.25).abs() < 0.001);
    }
}
