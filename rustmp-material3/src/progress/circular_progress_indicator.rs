//! `CircularProgressIndicator`：无 arc 原语，圆形进度用沿圆周分布的小矩形近似。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::theme::currentColorScheme;
use super::common::{ProgressIndicatorDefaults, circularProgressPoints};

#[allow(non_snake_case)]
#[composable]
pub fn CircularProgressIndicator(modifier: Modifier, progress: Option<f32>) {
    let (x, y) = modifier.offsetValue();
    let size = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let stroke = ProgressIndicatorDefaults::STROKE_WIDTH;
    let centerX = x + size / 2.0;
    let centerY = y + size / 2.0;
    let radius = (size - stroke) / 2.0;

    drawRRect(
        &composer,
        x,
        y,
        size,
        size,
        size / 2.0,
        ProgressIndicatorDefaults::containerColor(&scheme.primary),
    );
    let inner = size - stroke * 2.0;
    drawRRect(
        &composer,
        x + stroke,
        y + stroke,
        inner,
        inner,
        inner / 2.0,
        scheme.surface,
    );

    let fraction = progress.unwrap_or(1.0).clamp(0.0, 1.0);
    for (px, py) in circularProgressPoints(
        centerX,
        centerY,
        radius,
        fraction,
        ProgressIndicatorDefaults::CIRCLE_SEGMENTS,
    ) {
        composer.draw(DrawCmd::Rect {
            x: px - stroke / 2.0,
            y: py - stroke / 2.0,
            width: stroke,
            height: stroke,
            color: scheme.primary,
        });
    }

    if progress.is_none() {
        composer.draw(DrawCmd::Rect {
            x: centerX - stroke / 2.0,
            y: y - stroke / 2.0,
            width: stroke,
            height: stroke * 2.0,
            color: scheme.primary,
        });
    }
}
