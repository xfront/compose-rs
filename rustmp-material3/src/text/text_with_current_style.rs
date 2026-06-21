//! `TextWithCurrentStyle`：使用当前 `LocalTextStyle` 的便捷入口。

use rustmp_runtime::prelude::*;

use crate::theme::currentTextStyle;
use super::text::Text;

/// 使用当前 `LocalTextStyle` 的便捷入口（KMP 的 `Text(text, modifier)` 对应形态）。
#[allow(non_snake_case)]
#[composable]
pub fn TextWithCurrentStyle(text: String, x: f32, y: f32) {
    let style = currentTextStyle();
    Text(text, x, y, style);
}
