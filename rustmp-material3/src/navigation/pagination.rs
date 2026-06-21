//! `Pagination`：左右箭头 + 居中页码文本。

use rustmp_runtime::prelude::*;
use rustmp_ui::Modifier;

use crate::common::withAlpha;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentTypography};
use super::common::drawGlyph;

/// 对齐 `Pagination`：左右箭头 + 居中 `当前 / 总数` 文本（1 基显示）。
#[allow(non_snake_case)]
#[composable]
pub fn Pagination(current: usize, pageCount: usize, x: f32, y: f32, width: f32, height: f32) {
    let scheme = currentColorScheme();
    let typography = currentTypography();
    let style = typography.labelLarge;
    let centerY = y + (height - style.fontSize) / 2.0;
    let canPrev = current > 0;
    let canNext = current + 1 < pageCount;
    drawGlyph(
        &composer,
        x + 16.0,
        y + height / 2.0,
        "‹",
        20.0,
        withAlpha(scheme.onSurfaceVariant, if canPrev { 1.0 } else { 0.38 }),
    );
    drawGlyph(
        &composer,
        x + width - 16.0,
        y + height / 2.0,
        "›",
        20.0,
        withAlpha(scheme.onSurfaceVariant, if canNext { 1.0 } else { 0.38 }),
    );
    let label = format!("{} / {}", current + 1, pageCount.max(1));
    let labelWidth = estimateTextWidth(&label, style.fontSize);
    composer.draw(DrawCmd::Text {
        x: x + (width - labelWidth) / 2.0,
        y: centerY,
        text: label,
        size: style.fontSize,
        color: scheme.onSurface,
    });
}

/// `PaginationWithState`：`Pagination` 的 state-hoisting 版本，内部自登记左右箭头点击翻页。
#[allow(non_snake_case)]
#[composable]
pub fn PaginationWithState(
    state: MutableState<usize>,
    pageCount: usize,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    modifier: Modifier,
) {
    let composer = currentComposer();
    let current = state.get() % pageCount.max(1);
    rustmp_call!(Pagination, current, pageCount, x, y, width, height);
    // 左箭头 / 右箭头半区点击分别向前 / 向后翻页（夹在 [0, pageCount-1]）。
    if current > 0 {
        let s = state;
        let prev = current - 1;
        rustmp_ui::EventModifier::clickable(true, move || s.set(prev))
            .applyTo(&composer, x, y, width / 2.0, height);
    }
    if current + 1 < pageCount {
        let s = state;
        let next = current + 1;
        rustmp_ui::EventModifier::clickable(true, move || s.set(next))
            .applyTo(&composer, x + width / 2.0, y, width / 2.0, height);
    }
    modifier.drawLayout(&composer, x, y, width, height);
    modifier.applyTo(&composer, x, y, width, height);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::common::{render, texts};

    #[test]
    fn pagination_shows_one_based_label() {
        let commands = render(|| {
            rustmp_call!(Pagination, 2usize, 5usize, 0.0_f32, 0.0_f32, 200.0_f32, 40.0_f32);
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "3 / 5"));
    }
}
