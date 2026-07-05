//! `Slider`：滑杆（轨道 + inactive 段 + thumb）。

use rustmp_ui::Modifier;
use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;

use crate::common::{drawRRect, pressedColor};
use crate::theme::currentColorScheme;
use super::common::{SelectionDefaults, enabledColor, sliderGeometry, sliderValueFromX};

#[allow(non_snake_case)]
#[composable]
pub fn Slider(modifier: Modifier, value: MutableState<f32>, valueRange: (f32, f32), enabled: bool, interactionSource: MutableInteractionSource) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let height = SelectionDefaults::SLIDER_HEIGHT;
    let current = value.get();
    let (fraction, thumbX) = sliderGeometry(x, y, width, height, current, valueRange);
    let trackY = y + (height - SelectionDefaults::SLIDER_TRACK_HEIGHT) / 2.0;
    let trackColor = enabledColor(scheme.primary, enabled, &scheme.onSurface);
    let inactive = enabledColor(scheme.surfaceVariant, enabled, &scheme.onSurface);

    composer.draw(DrawCmd::Rect {
        x,
        y: trackY,
        width: SelectionDefaults::SLIDER_THUMB_SIZE / 2.0
            + fraction * (width - SelectionDefaults::SLIDER_THUMB_SIZE),
        height: SelectionDefaults::SLIDER_TRACK_HEIGHT,
        color: trackColor,
    });
    composer.draw(DrawCmd::Rect {
        x: x + SelectionDefaults::SLIDER_THUMB_SIZE / 2.0
            + fraction * (width - SelectionDefaults::SLIDER_THUMB_SIZE),
        y: trackY,
        width: (width - SelectionDefaults::SLIDER_THUMB_SIZE) * (1.0 - fraction),
        height: SelectionDefaults::SLIDER_TRACK_HEIGHT,
        color: inactive,
    });
    let thumbSize = SelectionDefaults::SLIDER_THUMB_SIZE;
    drawRRect(
        &composer,
        thumbX - thumbSize / 2.0,
        y + (height - thumbSize) / 2.0,
        thumbSize,
        thumbSize,
        thumbSize / 2.0,
        pressedColor(trackColor, &interactionSource),
    );

    // 控件自洽：整条轨道（含大圆）都是可拖动区；Down/Move 把指针 x 反向映射回值域，
    // 拖动捕获由运行时跨帧维持，指针移出控件仍持续设值。禁用态不登记交互。
    if enabled {
        composer.registerPointer(x, y, width, height, move |event| {
            if matches!(event.phase, PointerPhase::Down | PointerPhase::Move) {
                let next = sliderValueFromX(event.x, x, width, valueRange);
                if (value.get() - next).abs() > f32::EPSILON {
                    value.set(next);
                }
            }
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_drags_thumb_to_set_value() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let value = mutableStateOf(0.0_f32);
        let x = 20.0_f32;
        let y = 50.0_f32;
        let width = 100.0_f32;
        let range = (0.0_f32, 1.0_f32);
        beginInteractionWindow(window);
        context.recompose(window, |_| {
            rustmp_call!(Slider, Modifier::new().offset(x, y).width(width), value, range, true, pointerInteractionSource());
        });

        // Down 在 thumb 起点（x+half）：最小；拖到轨道右端（x+width-half）：最大。
        assert!(dispatchPointer(window, PointerPhase::Down, x + 10.0, y + 24.0));
        assert!(value.get().abs() < 0.001, "起点为最小值");

        beginInteractionWindow(window);
        context.recompose(window, |_| {
            rustmp_call!(Slider, Modifier::new().offset(x, y).width(width), value, range, true, pointerInteractionSource());
        });
        assert!(dispatchPointer(window, PointerPhase::Move, x + width - 10.0, y + 24.0));
        assert!((value.get() - 1.0).abs() < 0.001, "拖到终点为最大值");

        assert!(dispatchPointer(window, PointerPhase::Up, x + width - 10.0, y + 24.0));
    }

    fn pointerInteractionSource() -> MutableInteractionSource {
        rustmp_foundation::mutableInteractionSourceOf()
    }
}
