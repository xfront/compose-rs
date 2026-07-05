//! `Text` 控件模块的共享宽度工具。

/// 文本宽度：优先取宿主注册的真实字体度量，未注册时回退字符分类估算。
/// 对齐 `InputField` 光标度量，避免中文被 `0.55 * size` 低估导致居中偏右。
pub fn estimateTextWidth(text: &str, size: f32) -> f32 {
    rustmp_runtime::prelude::measureText(text, size).width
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
