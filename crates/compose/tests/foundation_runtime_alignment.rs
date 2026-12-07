//! Foundation / Runtime 对齐 API 的无头验证。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use compose::foundation::{
    BlendMode, Color, ColorFilter, Density, DpOffset, DpSize, IntOffset, IntRect, IntSize,
    RoundedCornerShape, Shape, TextUnit, current_density, dp, sp,
};
use compose::layout::{Alignment, LayoutCoordinates, Modifier, TextStyle, create_root_node};
use compose::runtime::{
    Composition, CompositionLocal, CompositionLocalEntries, CompositionLocalProvider,
    DisposableEffect, LaunchedEffect, Recomposer, Snapshot, StateRead, composition_local_of,
    derived_state_from, mutable_state_list_of, mutable_state_map_of, mutable_state_of,
    remember_coroutine_scope, remember_with_keys,
};
use compose::semantics::{
    PROGRESS_BAR_RANGE_INFO, TOGGLEABLE_STATE, ProgressBarRangeInfo, SemanticsConfig, ToggleState,
};

#[test]
fn foundation_value_types_and_operators() {
    let a = dp(8.0) + dp(4.0);
    assert_eq!(a, dp(12.0));
    assert_eq!(dp(10.0) - dp(3.0), dp(7.0));
    assert_eq!(dp(4.0) * 2.0, dp(8.0));
    assert_eq!(dp(8.0) / 2.0, dp(4.0));
    assert_eq!(dp(16.0).to_px(2.0), 32.0);
    assert_eq!(dp(16.0).round_to_px(1.5), 24);

    assert_eq!(sp(16.0), TextUnit(16.0));
    let density = Density::new(2.0).with_font_scale(1.5);
    assert_eq!(density.sp_to_px(sp(10.0)), 30.0);
    assert_eq!(density.round_to_px(dp(5.0)), 10);

    assert_eq!(DpSize::all(dp(4.0)).width, dp(4.0));
    assert_eq!(DpOffset::new(dp(1.0), dp(2.0)).y, dp(2.0));
    assert_eq!(IntSize::new(3, 4).is_empty(), false);
    assert_eq!(IntRect::from_ltwh(1, 2, 3, 4).width(), 3);
    assert_eq!(IntOffset::new(5, 6).x, 5);
}

#[test]
fn text_style_uses_text_unit() {
    let style = TextStyle::new().size(sp(20.0));
    assert_eq!(style.size, TextUnit(20.0));
    let density = Density::new(2.0).with_font_scale(1.5);
    assert_eq!(style.size.to_px(&density), 60.0);
    // 字面量仍可传入，统一为 TextUnit。
    assert_eq!(TextStyle::new().size(16.0).size, TextUnit(16.0));
}

#[test]
fn local_density_default() {
    let root = compose::layout::add_node(
        compose::layout::Policy::Box(Alignment::TopStart),
        Modifier::new(),
    );
    let comp = Composition::new(root.clone());
    comp.set_content(|| {});
    Recomposer::recompose_pending();
    assert_eq!(current_density(), Density::default());
}

#[test]
fn composition_local_default_factory() {
    static LOCAL: compose::runtime::CompositionLocal<i32> =
        composition_local_of(|| 42);
    // 无 provide 时走默认工厂。
    assert_eq!(LOCAL.current(), 42);
}

#[test]
fn state_list_and_map() {
    let list = mutable_state_list_of::<i32>();
    assert!(list.is_empty());
    list.add(1);
    list.add(2);
    assert_eq!(list.len(), 2);
    assert_eq!(list.get(0), 1);
    assert_eq!(list.remove_at(0), 1);
    assert_eq!(list.snapshot(), vec![2]);

    let map = mutable_state_map_of::<&'static str, i32>();
    map.put("a", 1);
    map.put("b", 2);
    assert_eq!(map.get(&"a"), Some(1));
    assert_eq!(map.len(), 2);
    assert_eq!(map.remove(&"a"), Some(1));
    assert_eq!(map.get(&"a"), None);
}

#[test]
fn state_read_trait_and_as_state() {
    let mutable = mutable_state_of(7_i32);
    let readonly = mutable.as_state();
    let via_trait: i32 = readonly.read_state();
    assert_eq!(via_trait, 7);
}

#[test]
fn remember_coroutine_scope_and_snapshot_facade() {
    let root = compose::layout::add_node(
        compose::layout::Policy::Box(Alignment::TopStart),
        Modifier::new(),
    );
    let comp = Composition::new(root.clone());
    comp.set_content(|| {
        let _scope = remember_coroutine_scope();
    });
    Recomposer::recompose_pending();

    let (snap, value) = Snapshot::run(|| 5_i32);
    assert_eq!(value, 5);
    snap.dispose();
    let (_, ()) = Snapshot::run(|| {});
}

#[test]
fn layout_coordinates_value() {
    let coords = LayoutCoordinates::new(10.0, 20.0, 30.0, 40.0);
    assert_eq!(coords.position().x, 10.0);
    assert_eq!(coords.size().width, 30.0);
    assert_eq!(coords.bounds().height(), 40.0);
}

#[test]
fn shape_and_color_filter_values() {
    let shape = Shape::rounded(dp(8.0));
    assert_eq!(shape.radius_px(2.0), 16.0);
    assert_eq!(Shape::Rectangle.radius_px(2.0), 0.0);

    let corners = RoundedCornerShape::new(dp(1.0), dp(2.0), dp(3.0), dp(4.0));
    assert_eq!(corners.radii_px(2.0), [2.0, 4.0, 6.0, 8.0]);

    let tint = ColorFilter::tint(Color::rgb(1.0, 0.0, 0.0));
    let tinted = tint.apply(Color::rgba(0.2, 0.3, 0.4, 0.5));
    assert_eq!(tinted.r, 1.0);
    assert_eq!(tinted.g, 0.0);
    assert_eq!(tinted.a, 0.5);

    let blend = ColorFilter::blend(Color::rgb(0.5, 1.0, 0.0), BlendMode::Modulate);
    let blended = blend.apply(Color::rgb(0.4, 0.8, 0.6));
    assert_eq!(blended.r, 0.2);
    assert_eq!(blended.g, 0.8);
}

#[test]
fn standard_semantics_properties_are_typed() {
    let mut config = SemanticsConfig::new();
    config
        .set(TOGGLEABLE_STATE, ToggleState::Indeterminate)
        .set(PROGRESS_BAR_RANGE_INFO, ProgressBarRangeInfo::new(3.0, 0.0, 10.0, 10));
    assert_eq!(
        config.get(TOGGLEABLE_STATE),
        Some(ToggleState::Indeterminate)
    );
    assert_eq!(
        config.get(PROGRESS_BAR_RANGE_INFO).map(|info| info.current),
        Some(3.0)
    );
}

#[test]
fn composition_local_provider_and_pascal_case_effects() {
    static LOCAL_NUM: CompositionLocal<i32> = composition_local_of(|| -1);
    static LOCAL_TEXT: CompositionLocal<String> = composition_local_of(|| "default".to_string());

    let events = Rc::new(RefCell::new(Vec::<String>::new()));
    let launched = Rc::new(Cell::new(0usize));
    let key = mutable_state_of(0i32);

    let comp = Composition::new(create_root_node(Alignment::TopStart));
    let log = events.clone();
    let launches = launched.clone();
    comp.set_content(move || {
        let k = key.get();
        let log = log.clone();
        let launches = launches.clone();
        CompositionLocalProvider(
            CompositionLocalEntries::new()
                .provide(&LOCAL_NUM, k)
                .provide(&LOCAL_TEXT, "provided".to_string()),
            move || {
                log.borrow_mut()
                    .push(format!("{}:{}", LOCAL_NUM.current(), LOCAL_TEXT.current()));
                let launched_counter = launches.clone();
                LaunchedEffect(k as u64, move |_| {
                    launched_counter.set(launched_counter.get() + 1);
                    async {}
                });
                let log = log.clone();
                DisposableEffect(k as u64, move |guard| {
                    let log = log.clone();
                    guard.on_dispose(move || log.borrow_mut().push(format!("dispose:{k}")));
                });
            },
        );
    });

    assert_eq!(&*events.borrow(), &["0:provided".to_string()]);
    assert_eq!(launched.get(), 1);

    key.set(1);
    Recomposer::recompose_pending();
    assert_eq!(
        &*events.borrow(),
        &["0:provided".to_string(), "1:provided".to_string(), "dispose:0".to_string()]
    );
    assert_eq!(launched.get(), 2);
    comp.dispose();
    assert_eq!(
        &*events.borrow(),
        &[
            "0:provided".to_string(),
            "1:provided".to_string(),
            "dispose:0".to_string(),
            "dispose:1".to_string(),
        ]
    );
}

#[test]
fn rememberWithKeys_and_derived_state_from() {
    let key_a = mutable_state_of(1u64);
    let key_b = mutable_state_of(2u64);
    let tick = mutable_state_of(0i32);
    let source = mutable_state_of(3i32);

    let inits = Rc::new(Cell::new(0usize));
    let seen = Rc::new(RefCell::new(Vec::<(String, i32)>::new()));
    let comp = Composition::new(create_root_node(Alignment::TopStart));
    let init_counter = inits.clone();
    let observed = seen.clone();
    comp.set_content(move || {
        let _ = tick.get();
        let a = key_a.get();
        let b = key_b.get();
        let init_counter = init_counter.clone();
        let label = remember_with_keys(&[a, b], move || {
            init_counter.set(init_counter.get() + 1);
            format!("{a}-{b}")
        });
        let doubled = derived_state_from(source.clone(), |v| v * 2);
        observed.borrow_mut().push((label, doubled.get()));
    });

    assert_eq!(inits.get(), 1);
    assert_eq!(&*seen.borrow(), &[("1-2".to_string(), 6)]);

    tick.set(1);
    Recomposer::recompose_pending();
    assert_eq!(inits.get(), 1, "键未变化时不得重新初始化");

    key_b.set(9);
    Recomposer::recompose_pending();
    assert_eq!(inits.get(), 2);
    assert_eq!(
        &*seen.borrow(),
        &[
            ("1-2".to_string(), 6),
            ("1-2".to_string(), 6),
            ("1-9".to_string(), 6),
        ]
    );

    source.set(5);
    Recomposer::recompose_pending();
    assert_eq!(
        &*seen.borrow(),
        &[
            ("1-2".to_string(), 6),
            ("1-2".to_string(), 6),
            ("1-9".to_string(), 6),
            ("1-9".to_string(), 10),
        ]
    );
    comp.dispose();
}
