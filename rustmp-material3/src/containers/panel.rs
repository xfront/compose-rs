//! `Panel`：基础面板控件（圆角矩形背景板）。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::theme::Color;

/// 基础面板控件：随组件层从 rustmp-ui 迁入，作为 Surface 的参数式近似。
/// 公开组合函数只做参数转发。
#[allow(non_snake_case)]
#[composable]
pub fn Panel(modifier: Modifier, radius: f32, color: Color) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    PanelImpl::compose(x, y, width, height, radius, color, &mut composer);
}

struct PanelImpl;

impl PanelImpl {
    fn compose(
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        color: Color,
        composer: &mut Composer,
    ) {
        let _ = composer.addNode("panel");
        composer.draw(DrawCmd::RRect { x, y, width, height, radius, color });
    }
}
