//! extra 标准控件测试：状态写入与交互登记均由控件内部完成。

use rustmp::ui::Modifier;
use rustmp::extra::{
    ButtonGroup, ColorPicker, ColorPickerState, ComboBox, ComboBoxState, Rating,
};
use rustmp::runtime::prelude::{
    dispatchPointer, hitInteraction, mutableStateOf, ComposeContext, PointerPhase,
};
use rustmp::rustmp_call;

#[test]
fn button_group_registers_each_segment_and_writes_selection() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let selected = mutableStateOf(0_usize);
    let labels = ["Day", "Week", "Month"].iter().map(|s| s.to_string()).collect::<Vec<_>>();
    context.recompose(window, |_| {
        rustmp_call!(ButtonGroup, Modifier::new().offset(0.0, 0.0).size(300.0, 44.0), selected, labels.as_slice());
    });

    assert!(hitInteraction(window, 40.0, 22.0));
    assert_eq!(selected.get(), 0);
    assert!(hitInteraction(window, 230.0, 22.0));
    assert_eq!(selected.get(), 2);
}

#[test]
fn combo_box_toggles_and_selects_from_registered_regions() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let choice = mutableStateOf(0_usize);
    let expanded = mutableStateOf(false);
    let state = ComboBoxState::from_states(choice, expanded);
    let options = ["Kotlin", "Rust", "Swift"].iter().map(|s| s.to_string()).collect::<Vec<_>>();

    context.recompose(window, |_| {
        rustmp_call!(ComboBox, Modifier::new().offset(10.0, 10.0).width(240.0), state, options.as_slice());
    });
    assert!(hitInteraction(window, 120.0, 20.0));
    assert!(state.expanded());

    context.recompose(window, |_| {
        rustmp_call!(ComboBox, Modifier::new().offset(10.0, 10.0).width(240.0), state, options.as_slice());
    });
    assert!(hitInteraction(window, 120.0, 120.0));
    assert_eq!(state.selected(), 2);
    assert!(!state.expanded());
}

#[test]
fn rating_clicks_stars_and_clamps_out_of_range_state() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let value = mutableStateOf(9_usize);
    context.recompose(window, |_| {
        rustmp_call!(Rating, Modifier::new().offset(0.0, 0.0), value);
    });

    assert!(hitInteraction(window, 158.0, 70.0));
    assert_eq!(value.get(), 3);
}

#[test]
fn color_pointer_input_maps_absolute_x_to_hue() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let hue = mutableStateOf(0.0_f32);
    let state = ColorPickerState::from_state(hue);
    context.recompose(window, |_| {
        rustmp_call!(ColorPicker, Modifier::new().offset(0.0, 0.0).width(200.0), state);
    });

    assert!(dispatchPointer(window, PointerPhase::Down, 150.0, 60.0));
    assert!((state.hue() - 270.0).abs() < 0.01);
    assert!(dispatchPointer(window, PointerPhase::Move, 50.0, 60.0));
    assert!((state.hue() - 90.0).abs() < 0.01);
    assert!(dispatchPointer(window, PointerPhase::Up, 50.0, 60.0));
}
