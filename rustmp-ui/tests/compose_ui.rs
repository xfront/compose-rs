//! compose/ui 基础 API 的对外验证。

use rustmp::ui::prelude::*;

#[test]
fn unit_and_geometry_types_are_public() {
    let density = Density::new(2.0, 1.5);
    assert_eq!(Dp(8.0).roundToPx(density.density), 16);
    assert_eq!(TextUnit::sp(10.0).toPx(density.density, density.fontScale), 30.0);
    let rect = Rect::fromOffsetSize(Offset::new(1.0, 2.0), Size::new(10.0, 20.0));
    assert_eq!(rect.center(), Offset::new(6.0, 12.0));
    assert_eq!(IntRect::fromOffsetSize(IntOffset::new(1, 2), IntSize::new(3, 4)).width(), 3);
}

#[test]
fn compose_units_match_special_semantics() {
    assert_eq!(Dp::HAIRLINE.value(), 0.0);
    assert_eq!(Dp::INFINITY.roundToPx(1.0), Constraints::INFINITY);
    assert_eq!(TextUnit::em(2.0).unitType(), TextUnitType::Em);
    assert_eq!(Density::DEFAULT.textUnitToPx(TextUnit::sp(12.0)), 12.0);
    assert_eq!(IntOffset::ZERO, IntOffset::new(0, 0));
    assert_eq!(IntSize::ZERO.toIntRect(), IntRect::ZERO);

    let a = IntRect::new(0, 0, 10, 10);
    let miss = a.intersect(IntRect::new(20, 20, 30, 30));
    assert!(miss.isEmpty());
    assert_eq!(miss.width(), -10);
    assert!(!a.overlaps(IntRect::new(20, 20, 30, 30)));

    let rect = Rect::fromOffsetSize(Offset::zero(), Size::new(-4.0, 2.0));
    assert_eq!(rect.width(), -4.0);
    assert!(rect.isEmpty());
}

#[test]
fn draw_scope_lowers_compose_shapes_to_draw_commands() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    context.recompose(window, |composer| {
        let scope = DrawScope::new(composer, Size::new(100.0, 50.0));
        scope.drawRect(0.0, 0.0, 100.0, 50.0, [1.0; 4]);
        scope.drawRoundRect(0.0, 0.0, 40.0, 20.0, CornerRadius::new(6.0, 6.0), [0.0, 0.0, 1.0, 1.0]);
        scope.drawText("ui".to_string(), Offset::new(1.0, 2.0), 12.0, [1.0; 4]);
    });
    let commands = context.drawCommands(window);
    assert_eq!(commands.len(), 3);
    assert!(matches!(commands[1], DrawCmd::RRect { radius, .. } if radius == 6.0));
    assert!(matches!(commands[2], DrawCmd::Text { .. }));
}

#[test]
fn modifier_node_chain_exposes_attach_lifecycle() {
    let ui = UiModifier::from(paddingAll(4.0)).then(drawModifier(DrawCmd::Rect {
        x: 0.0, y: 0.0, width: 1.0, height: 1.0, color: [1.0; 4],
    }));
    let mut chain = ModifierNodeChain::new();
    chain.attach(&ui);
    assert_eq!(chain.attachedCount(), 2);
    assert_eq!(chain.drawCommands().len(), 1);
    chain.detach();
    assert!(chain.drawCommands().is_empty());
}

#[test]
fn semantics_pointer_focus_and_window_apis_are_public() {
    let _context = ComposeContext::new();
    let mut config = SemanticsConfig::new();
    config.set(testTagKey(), "node".to_string());
    assert_eq!(config.get("TestTag"), Some("node"));

    let event = PointerEvent::new(PointerEventType::Press, PointerEventPass::Main).withChange(
        PointerInputChange::new(
            PointerId(1),
            PointerEventType::Press,
            Offset::new(1.0, 1.0),
            true,
            Offset::zero(),
            false,
        ),
    );
    assert_eq!(pointerEventToActions(&event), vec![InputActions::focused(true)]);

    let manager = FocusManager::new(mutableStateOf(FocusState::Unfocused));
    assert!(manager.takeFocus());

    let insets = WindowInsets::new(1, 2, 3, 4);
    assert_eq!(insets.consume(WindowInsetsSides::horizontal()).left, 0);

    let back_handler = BackHandler::new(mutableStateOf(true));
    assert!(back_handler.dispatch(BackEvent {
        touchX: 0.0,
        touchY: 0.0,
        progress: 1.0,
        swipeEdge: SwipeEdge::Left,
    }));
}

#[test]
fn layout_algorithms_are_public() {
    assert_eq!(Arrangement::SpaceBetween.arrange(20, &[4, 4]), vec![0, 16]);
    assert_eq!(Alignment::Center.align(10, 20, LayoutDirection::Ltr), 5);
    let result = ColumnMeasurePolicy::new(Arrangement::SpacedBy(5)).measure(
        &[Measurable::new(10, 10), Measurable::new(20, 20)],
        Constraints::new(0, 100, 0, 100),
    );
    assert_eq!(result.height, 35);
    assert_eq!(result.children[1].y, 15);
}
