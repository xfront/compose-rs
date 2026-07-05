//! Material3 门面与主题/组件的对外 API 验证。

use rustmp::foundation::Offset;
use rustmp::material3::prelude::*;

const TRANSPARENT: Color = [0.0, 0.0, 0.0, 0.0];

fn primary_color(commands: &[DrawCmd]) -> Option<Color> {
    commands.iter().find_map(|command| match command {
        DrawCmd::RRect { color, .. } | DrawCmd::Rect { color, .. } => Some(*color),
        _ => None,
    })
}

#[test]
fn theme_defaults_and_accessors_are_public() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let scheme = darkColorScheme();
    context.recompose(window, |_| {
        rustmp_call!(MaterialTheme, scheme.clone(), Typography::default(), Shapes::default(), || {
            assert_eq!(currentColorScheme(), scheme);
            assert_eq!(currentTypography().bodyMedium.fontSize, 14.0);
            assert_eq!(currentShapes().medium, MaterialShape::Medium);
        });
    });
    assert_eq!(currentColorScheme(), lightColorScheme());
}

#[test]
fn interaction_source_changes_filled_button_color() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let scheme = lightColorScheme();
    let source = mutableInteractionSourceOf();
    let press = source.press(Offset::new(1.0, 1.0));

    context.recompose(window, |_| {
        rustmp_call!(MaterialTheme, scheme.clone(), Typography::default(), Shapes::default(), || {
            rustmp_call!(FilledButton, Modifier::default().then(Modifier::new().offset(0.0_f32, 0.0_f32).size(80.0_f32, 40.0_f32)), "OK".to_string(), true, source.clone());
        });
    });
    let commands = context.drawCommands(window);
    assert_ne!(primary_color(&commands), Some(scheme.primary));

    source.release(press);
    context.recompose(window, |_| {
        rustmp_call!(MaterialTheme, scheme.clone(), Typography::default(), Shapes::default(), || {
            rustmp_call!(FilledButton, Modifier::default().then(Modifier::new().offset(0.0_f32, 0.0_f32).size(80.0_f32, 40.0_f32)), "OK".to_string(), true, source.clone());
        });
    });
    let commands = context.drawCommands(window);
    assert_eq!(primary_color(&commands), Some(scheme.primary));
}

#[test]
fn provide_content_color_text_style_overrides_text_color() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let scheme = lightColorScheme();
    let override_color: Color = [1.0, 0.0, 0.0, 1.0];
    context.recompose(window, |_| {
        rustmp_call!(MaterialTheme, scheme.clone(), Typography::default(), Shapes::default(), || {
            rustmp_call!(ProvideContentColorTextStyle, override_color, Typography::default().titleLarge, || {
                rustmp_call!(TextWithCurrentStyle, Modifier::new().offset(0.0_f32, 0.0_f32), "Title".to_string());
            });
        });
    });
    let commands = context.drawCommands(window);
    assert!(commands.iter().any(|command| matches!(
        command,
        DrawCmd::Text { color, size, .. } if *color == override_color && *size == 22.0
    )));
}

#[test]
fn card_badge_and_snackbar_emit_expected_shapes() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let scheme = lightColorScheme();
    context.recompose(window, |_| {
        rustmp_call!(MaterialTheme, scheme.clone(), Typography::default(), Shapes::default(), || {
            rustmp_call!(Card, Modifier::new().offset(0.0_f32, 0.0_f32).size(100.0_f32, 80.0_f32), CardVariant::Filled, || {});
            rustmp_call!(Badge, Modifier::new().offset(0.0_f32, 100.0_f32).height(16.0_f32), "3".to_string(), scheme.error, scheme.onError);
            rustmp_call!(Snackbar, Modifier::new().offset(0.0_f32, 140.0_f32).size(200.0_f32, 40.0_f32), "Saved".to_string(), Some("Undo".to_string()));
        });
    });
    let commands = context.drawCommands(window);
    assert!(commands.iter().any(|command| matches!(
        command,
        DrawCmd::RRect { radius: 12.0, .. }
    )));
    assert!(commands.iter().any(|command| matches!(
        command,
        DrawCmd::RRect { radius, .. } if (*radius - 8.0).abs() < 0.001
    )));
    assert!(commands.iter().any(|command| matches!(
        command,
        DrawCmd::Text { text, .. } if text == "Saved"
    )));
}

#[test]
fn progress_and_toggle_button_draw_from_theme() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let scheme = lightColorScheme();
    let selected = mutableStateOf(false);
    context.recompose(window, |_| {
        rustmp_call!(MaterialTheme, scheme.clone(), Typography::default(), Shapes::default(), || {
            rustmp_call!(LinearProgressIndicator, Modifier::new().offset(0.0_f32, 0.0_f32).width(100.0_f32), Some(0.5_f32));
            rustmp_call!(CircularProgressIndicator, Modifier::new().offset(0.0_f32, 20.0_f32).size(40.0_f32, 40.0_f32), Some(0.5_f32));
            rustmp_call!(ToggleButton, Modifier::default().then(Modifier::new().offset(0.0_f32, 80.0_f32).size(80.0_f32, 40.0_f32)), "Toggle".to_string(), selected, true, mutableInteractionSourceOf());
        });
    });
    let commands = context.drawCommands(window);
    assert!(commands.iter().any(|command| matches!(
        command,
        DrawCmd::Rect { width, .. } if (*width - 50.0).abs() < 0.001
    )));
    assert!(commands.iter().any(|command| matches!(
        command,
        DrawCmd::RRect { color, .. } if *color == scheme.outline
    )));
    assert_eq!(selected.get(), false);
    assert_eq!(TRANSPARENT[3], 0.0);
}
