//! 阶段 7：控件层接入验证（XxxImpl 转发 + CompositionLocal 状态）。
//! 组件随「阶段 18：组件层归位 material3」迁入 rustmp-material3，本文件只改门面路径。

use rustmp_runtime::prelude::*;
use rustmp::material3::{InputActions, TextFieldHost, TextFieldState};

#[test]
fn public_composable_forwards_to_impl_and_reads_composition_local() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let value = mutableStateOf(String::new());
    let local = context.createLocal(TextFieldState::new(value));
    let mut log = Vec::new();

    context.recompose(window, |_| {
        rustmp_call!(
            TextFieldHost,
            local,
            value,
            InputActions::focused(true),
            &mut log
        );
    });
    assert!(log[0].starts_with("field[8]:"), "log: {}", log[0]);
    assert!(log[0].contains("focused=true"), "log: {}", log[0]);

    context.recompose(window, |_| {
        rustmp_call!(
            TextFieldHost,
            local,
            value,
            InputActions::char('a'),
            &mut log
        );
    });
    assert!(log[1].contains(":a:focused=false:local=0"), "log: {}", log[1]);
}

#[test]
fn text_field_without_host_uses_local_default() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let value = mutableStateOf(String::from("seed"));
    let local = context.createLocal(TextFieldState::new(value));
    let mut log = Vec::new();

    context.recompose(window, |_| {
        rustmp_call!(
            rustmp::material3::TextField,
            local,
            InputActions::char('b'),
            &mut log
        );
    });

    assert!(log[0].contains("seedb"), "log: {}", log[0]);
}
