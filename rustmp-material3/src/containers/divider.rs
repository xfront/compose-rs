//! `Divider`：水平分割线的矩形近似。

use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::theme::Color;

/// 对齐 `HorizontalDivider` / `VerticalDivider` 的矩形近似。
#[allow(non_snake_case)]
#[composable]
pub fn Divider(x: f32, y: f32, width: f32, thickness: f32, color: Color) {
    drawRRect(&composer, x, y, width, thickness, 0.0, color);
}
