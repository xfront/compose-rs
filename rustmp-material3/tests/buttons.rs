//! 阶段 18：按钮家族随「组件层归位 material3」从 rustmp-ui/tests/button.rs 迁入。
//! 断言从固定配色改为 MaterialTheme 配色与 InteractionSource 事件流交互态。

use rustmp::material3::common::overlay;
use rustmp::material3::prelude::*;
use rustmp_runtime::runtime::ComposeContext;

fn render<F: FnOnce()>(content: F) -> Vec<DrawCmd> {
    let context = ComposeContext::new();
    let window = context.createWindow();
    context.recompose(window, |_| {
        rustmp_call!(MaterialTheme, lightColorScheme(), Default::default(), Default::default(), content);
    });
    context.drawCommands(window)
}

fn pressed_scheme(base: Color) -> Color {
    overlay(base, [0.0, 0.0, 0.0, base[3]], 0.12)
}

/// M3 state layer：浅色主题叠黑、暗色主题叠白（与 `stateLayerTop` 一致）。
fn hovered_scheme(base: Color, dark: bool) -> Color {
    let top = if dark { [1.0, 1.0, 1.0, base[3]] } else { [0.0, 0.0, 0.0, base[3]] };
    overlay(base, top, 0.08)
}

#[test]
fn tonal_button_uses_secondary_container() {
    let scheme = lightColorScheme();
    let commands = render(|| {
        rustmp_call!(
            FilledTonalButton,
            0.0_f32,
            0.0_f32,
            120.0_f32,
            40.0_f32,
            "Tonal".to_string(),
            true,
            mutableInteractionSourceOf(),
        Modifier::default(),
        );
    });
    assert!(commands.iter().any(|command| matches!(
        command,
        DrawCmd::RRect { color, .. } if *color == scheme.secondaryContainer
    )));
    assert!(commands.iter().any(|command| matches!(
        command,
        DrawCmd::Text { color, .. } if *color == scheme.onSecondaryContainer
    )));
}

#[test]
fn text_button_draws_transparent_container_and_primary_label() {
    let scheme = lightColorScheme();
    let commands = render(|| {
        rustmp_call!(
            TextButton,
            0.0_f32,
            0.0_f32,
            120.0_f32,
            40.0_f32,
            "Text".to_string(),
            true,
            mutableInteractionSourceOf(),
        Modifier::default(),
        );
    });
    assert_eq!(commands.len(), 2);
    assert!(matches!(
        commands[0],
        DrawCmd::RRect { color, .. } if color[3] == 0.0
    ));
    assert!(matches!(
        commands[1],
        DrawCmd::Text { color, .. } if color == scheme.primary
    ));
}

#[test]
fn elevated_button_draws_elevation_scrim() {
    let scheme = lightColorScheme();
    let commands = render(|| {
        rustmp_call!(
            ElevatedButton,
            0.0_f32,
            0.0_f32,
            120.0_f32,
            40.0_f32,
            "Elevated".to_string(),
            true,
            mutableInteractionSourceOf(),
        Modifier::default(),
        );
    });
    assert_eq!(commands.len(), 3);
    assert!(matches!(
        commands[0],
        DrawCmd::RRect { y: 0.5, color, .. } if color[3] == 0.12
    ));
    assert!(matches!(
        commands[1],
        DrawCmd::RRect { color, .. } if color == scheme.surfaceContainerLow
    ));
    assert!(matches!(
        commands[2],
        DrawCmd::Text { color, .. } if color == scheme.primary
    ));
}

#[test]
fn icon_button_draws_round_container_and_icon() {
    let scheme = lightColorScheme();
    let commands = render(|| {
        rustmp_call!(
            IconButton,
            0.0_f32,
            0.0_f32,
            44.0_f32,
            "+".to_string(),
            true,
            mutableInteractionSourceOf(),
        Modifier::default(),
        );
    });
    assert_eq!(commands.len(), 2);
    assert!(matches!(
        commands[0],
        DrawCmd::RRect { radius, color, .. } if radius == 22.0 && color[3] == 0.0
    ));
    assert!(matches!(
        commands[1],
        DrawCmd::Text { size: 24.0, color, .. } if color == scheme.onSurfaceVariant
    ));
}

#[test]
fn fab_uses_primary_container_with_scrim() {
    let scheme = lightColorScheme();
    let commands = render(|| {
        rustmp_call!(
            FloatingActionButton,
            0.0_f32,
            0.0_f32,
            48.0_f32,
            "+".to_string(),
            true,
            mutableInteractionSourceOf(),
        Modifier::default(),
        );
    });
    assert_eq!(commands.len(), 3);
    assert!(matches!(
        commands[0],
        DrawCmd::RRect { y: 3.0, color, .. } if color[3] == 0.12
    ));
    assert!(matches!(
        commands[1],
        DrawCmd::RRect { color, .. } if color == scheme.primaryContainer
    ));
    assert!(matches!(
        commands[2],
        DrawCmd::Text { color, .. } if color == scheme.onPrimaryContainer
    ));
}

#[test]
fn extended_fab_centers_label() {
    let label = "Extend";
    let commands = render(|| {
        rustmp_call!(
            ExtendedFloatingActionButton,
            0.0_f32,
            0.0_f32,
            160.0_f32,
            40.0_f32,
            label.to_string(),
            true,
            mutableInteractionSourceOf(),
        Modifier::default(),
        );
    });
    let text_width = rustmp::material3::estimateTextWidth(label, 14.0);
    assert!(matches!(
        commands[2],
        DrawCmd::Text { x, .. } if (x - (160.0 - text_width) / 2.0).abs() < 0.001
    ));
}

#[test]
fn toggle_button_selected_switches_container_and_border() {
    let scheme = lightColorScheme();
    // MutableState 必须在 ComposeContext 建立后创建，故放在 render 闭包内。
    let commands = render(|| {
        let selected = mutableStateOf(true);
        rustmp_call!(
            ToggleButton,
            0.0_f32,
            0.0_f32,
            120.0_f32,
            40.0_f32,
            "On".to_string(),
            selected,
            true,
            mutableInteractionSourceOf(),
        Modifier::default(),
        );
    });
    // 选中态走 filledColors：容器 primary、无描边。
    assert_eq!(commands.len(), 2);
    assert!(matches!(
        commands[0],
        DrawCmd::RRect { color, .. } if color == scheme.primary
    ));

    let commands = render(|| {
        let deselected = mutableStateOf(false);
        rustmp_call!(
            ToggleButton,
            0.0_f32,
            0.0_f32,
            120.0_f32,
            40.0_f32,
            "Off".to_string(),
            deselected,
            true,
            mutableInteractionSourceOf(),
        Modifier::default(),
        );
    });
    // 未选中态走 outlinedColors：外框 outline + 内缩填充 + primary 文字。
    assert_eq!(commands.len(), 3);
    assert!(matches!(
        commands[0],
        DrawCmd::RRect { color, .. } if color == scheme.outline
    ));
}

#[test]
fn pressed_event_darkens_container() {
    let scheme = lightColorScheme();
    let commands = render(|| {
        let source = mutableInteractionSourceOf();
        source.press(rustmp::material3::foundation::Offset::zero());
        rustmp_call!(
            FilledButton,
            0.0_f32,
            0.0_f32,
            120.0_f32,
            40.0_f32,
            "Pressed".to_string(),
            true,
            source,
            Modifier::default(),
        );
    });
    let expected = pressed_scheme(scheme.primary);
    assert!(commands.iter().any(|command| matches!(
        command,
        DrawCmd::RRect { color, .. } if *color == expected
    )));
    assert!(commands.iter().all(|command| !matches!(
        command,
        DrawCmd::RRect { color, .. } if *color == scheme.primary
    )));
}

#[test]
fn hover_event_tints_container() {
    let scheme = lightColorScheme();
    let commands = render(|| {
        let source = mutableInteractionSourceOf();
        source.enterHover();
        rustmp_call!(
            FilledButton,
            0.0_f32,
            0.0_f32,
            120.0_f32,
            40.0_f32,
            "Hover".to_string(),
            true,
            source,
            Modifier::default(),
        );
    });
    assert!(commands.iter().any(|command| matches!(
        command,
        DrawCmd::RRect { color, .. } if *color == hovered_scheme(scheme.primary, false)
    )));
}

#[test]
fn hover_state_layer_is_white_in_dark_theme() {
    let scheme = darkColorScheme();
    let context = ComposeContext::new();
    let window = context.createWindow();
    context.recompose(window, |_| {
        rustmp_call!(MaterialTheme, scheme.clone(), Default::default(), Default::default(), || {
            let source = mutableInteractionSourceOf();
            source.enterHover();
            rustmp_call!(
                FilledButton,
                0.0_f32,
                0.0_f32,
                120.0_f32,
                40.0_f32,
                "Hover".to_string(),
                true,
                source,
                Modifier::default(),
            );
        });
    });
    let commands = context.drawCommands(window);
    let expected = hovered_scheme(scheme.primary, true);
    assert!(commands.iter().any(|command| matches!(
        command,
        DrawCmd::RRect { color, .. } if *color == expected
    )), "暗色主题 hover 应叠白色 state layer");
}

#[test]
fn disabled_toggle_uses_faded_outline_and_content() {
    let scheme = lightColorScheme();
    let commands = render(|| {
        let deselected = mutableStateOf(false);
        rustmp_call!(
            ToggleButton,
            0.0_f32,
            0.0_f32,
            120.0_f32,
            40.0_f32,
            "Off".to_string(),
            deselected,
            false,
            mutableInteractionSourceOf(),
        Modifier::default(),
        );
    });
    assert!(commands.iter().any(|command| matches!(
        command,
        DrawCmd::RRect { color, .. } if *color == withAlpha(scheme.outline, 0.12)
    )));
    assert!(commands.iter().any(|command| matches!(
        command,
        DrawCmd::Text { color, .. } if *color == withAlpha(scheme.primary, 0.38)
    )));
}

#[test]
fn estimate_text_width_matches_char_count() {
    assert_eq!(rustmp::material3::estimateTextWidth("Hello", 20.0), 55.0);
    assert_eq!(rustmp::material3::estimateTextWidth("", 20.0), 0.0);
}
