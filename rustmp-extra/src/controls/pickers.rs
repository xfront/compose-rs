//! 选择 / 取色类额外控件：ColorPicker / TimePicker / DatePicker / Calendar。
//!
//! UI 值与交互状态全部由传入的状态句柄持有，控件内部用 `EventModifier`
//! 自登记取色拖动、表盘点击与日期点击；外壳只负责排版和传状态。

use rustmp_ui::Modifier;
use std::f32::consts::{FRAC_PI_2, TAU};

use rustmp_material3::theme::currentColorScheme;
use rustmp_runtime::prelude::*;
use rustmp_ui::EventModifier;

use super::common::Paint;

/// HSV 色带取色器状态：只持有色相角（0..360）。
#[derive(Clone, Copy, Debug)]
pub struct ColorPickerState {
    hue: MutableState<f32>,
}

impl ColorPickerState {
    pub fn new(hue: MutableState<f32>) -> Self {
        Self { hue }
    }

    pub fn from_state(hue: MutableState<f32>) -> Self {
        Self::new(hue)
    }

    pub fn hue(&self) -> f32 {
        self.hue.get().clamp(0.0, 360.0)
    }

    pub fn set_hue(&self, hue: f32) {
        self.hue.set(hue.clamp(0.0, 360.0));
    }
}

/// 色相条 + 实时预览；拖动 / 点击色带即写回色相状态。
#[allow(non_snake_case)]
#[composable]
pub fn ColorPicker(modifier: Modifier, state: ColorPickerState) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let hue = state.hue();
    let strip_w = width.max(1.0);
    let steps = 24_usize;
    for index in 0..steps {
        Paint::rect(
            &composer,
            x + index as f32 * strip_w / steps as f32,
            y + 52.0,
            strip_w / steps as f32 + 0.5,
            32.0,
            Paint::hue_color(index as f32 * 360.0 / steps as f32),
        );
    }
    Paint::text(
        &composer,
        x,
        y + 96.0,
        format!("Hue {hue:.0}°"),
        12.5,
        scheme.onSurfaceVariant,
    );
    let target = state;
    EventModifier::pointerInput(0, move |event: &PointerInputEvent| {
        if matches!(event.phase, PointerPhase::Down | PointerPhase::Move) {
            let ratio = ((event.x - x) / strip_w).clamp(0.0, 1.0);
            target.set_hue(ratio * 360.0);
        }
        true
    })
    .applyTo(&composer, x, y + 48.0, strip_w, 40.0);

    Paint::rrect(&composer, x, y + 124.0, 88.0, 72.0, 10.0, Paint::hue_color(hue));
    Paint::text(&composer, x + 108.0, y + 148.0, "Preview", 13.0, scheme.onSurface);
}

/// 12 小时表盘状态：`hour` 存 0..11（显示时 +1）。
#[derive(Clone, Copy, Debug)]
pub struct TimePickerState {
    hour: MutableState<usize>,
}

impl TimePickerState {
    pub fn new(hour: MutableState<usize>) -> Self {
        Self { hour }
    }

    pub fn from_state(hour: MutableState<usize>) -> Self {
        Self::new(hour)
    }

    pub fn hour(&self) -> usize {
        self.hour.get().clamp(0, 11)
    }

    pub fn select_hour(&self, index: usize) {
        self.hour.set(index.clamp(0, 11));
    }
}

/// 12 小时表盘：点击数字即写入小时下标（内部自登记）。
#[allow(non_snake_case)]
#[composable]
pub fn TimePicker(modifier: Modifier, state: TimePickerState) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let hour = state.hour() + 1;
    let cx = x + width * 0.5;
    let cy = y + 150.0;
    Paint::rrect(&composer, cx - 92.0, cy - 92.0, 184.0, 184.0, 92.0, scheme.surfaceContainerHigh);
    for index in 0..12 {
        let angle = -FRAC_PI_2 + index as f32 * TAU / 12.0;
        let hx = cx + angle.cos() * 72.0;
        let hy = cy + angle.sin() * 72.0;
        Paint::centered_text(
            &composer,
            hx,
            hy,
            format!("{}", index + 1),
            13.0,
            if index + 1 == hour { scheme.primary } else { scheme.onSurfaceVariant },
        );
        let target = state;
        EventModifier::clickable(true, move || target.select_hour(index))
            .applyTo(&composer, hx - 18.0, hy - 10.0, 36.0, 30.0);
    }
    Paint::centered_text(
        &composer,
        cx,
        cy - 8.0,
        format!("{hour:02}:30"),
        22.0,
        scheme.onSurface,
    );
}

/// 月历网格状态：持有选中日（1..=days）。
#[derive(Clone, Copy, Debug)]
pub struct DatePickerState {
    day: MutableState<usize>,
}

impl DatePickerState {
    pub fn new(day: MutableState<usize>) -> Self {
        Self { day }
    }

    pub fn from_state(day: MutableState<usize>) -> Self {
        Self::new(day)
    }

    pub fn selected_day(&self) -> usize {
        self.day.get()
    }

    pub fn select_day(&self, day: usize) {
        self.day.set(day);
    }
}

/// Calendar 与 DatePicker 共用一份月历状态语义。
pub type CalendarState = DatePickerState;

/// 月历网格（私有组合实现）：绘制标题 / 星期 / 日期并自登记每个日期格。
#[composable]
fn MonthGrid(state: DatePickerState, title: String, days: usize, x: f32, y: f32, width: f32) {
    let scheme = currentColorScheme();
    let selected = state.selected_day().clamp(1, days.max(1));
    Paint::text(&composer, x + 16.0, y + 52.0, title, 14.0, scheme.primary);
    let cell = (width - 32.0) / 7.0;
    for (index, weekday) in ["M", "T", "W", "T", "F", "S", "S"].iter().enumerate() {
        Paint::centered_text(
            &composer,
            x + 16.0 + cell * index as f32 + cell * 0.5,
            y + 78.0,
            *weekday,
            11.0,
            scheme.onSurfaceVariant,
        );
    }
    for day in 1..=days {
        let row = (day - 1) / 7;
        let col = (day - 1) % 7;
        let cx = x + 16.0 + cell * col as f32 + cell * 0.5;
        let cy = y + 106.0 + row as f32 * 30.0;
        if day == selected {
            Paint::rrect(&composer, cx - 14.0, cy - 14.0, 28.0, 28.0, 14.0, scheme.primaryContainer);
        }
        Paint::centered_text(&composer, cx, cy - 8.0, format!("{day}"), 12.0, scheme.onSurface);
        let target = state;
        EventModifier::clickable(true, move || target.select_day(day))
            .applyTo(&composer, cx - 16.0, cy - 16.0, 32.0, 32.0);
    }
}

/// DatePicker：October 2026（31 天）的月历网格。
#[allow(non_snake_case)]
#[composable]
pub fn DatePicker(modifier: Modifier, state: DatePickerState) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    rustmp_call!(
        MonthGrid,
        state,
        "October 2026".to_string(),
        31_usize,
        x,
        y,
        width
    );
}

/// Calendar：May 2026（30 天）的月历网格。
#[allow(non_snake_case)]
#[composable]
pub fn Calendar(modifier: Modifier, state: CalendarState) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    rustmp_call!(
        MonthGrid,
        state,
        "May 2026".to_string(),
        30_usize,
        x,
        y,
        width
    );
}
