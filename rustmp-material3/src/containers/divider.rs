//! `Divider`：水平分割线的矩形近似。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::theme::Color;

/// 对齐 `HorizontalDivider` / `VerticalDivider` 的矩形近似。
#[allow(non_snake_case)]
#[composable]
pub fn Divider(modifier: Modifier, thickness: f32, color: Color) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    drawRRect(&composer, x, y, width, thickness, 0.0, color);
}
