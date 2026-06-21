//! `Text` 控件模块的共享近似工具。

/// 无字体度量 API 时的近似文本宽度（随组件层从 rustmp-ui 迁入）。
pub fn estimateTextWidth(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size * 0.55
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_scales_by_char_count_and_size() {
        assert_eq!(estimateTextWidth("ab", 10.0), 11.0);
        assert_eq!(estimateTextWidth("", 10.0), 0.0);
    }
}
