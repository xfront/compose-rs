//! `TextWithCurrentStyle`：使用当前 `LocalTextStyle` 的便捷入口。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::theme::currentTextStyle;
use super::text::Text;

/// 使用当前 `LocalTextStyle` 的便捷入口（KMP 的 `Text(text, modifier)` 对应形态）。
#[allow(non_snake_case)]
#[composable]
pub fn TextWithCurrentStyle(modifier: Modifier, text: String) {
    let (x, y) = modifier.offsetValue();

    let style = currentTextStyle();
    Text(Modifier::new().offset(x, y), text, style);
}
