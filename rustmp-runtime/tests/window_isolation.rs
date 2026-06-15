use rustmp_runtime::prelude::*;
use rustmp_runtime::{composable, rustmp_call};

#[composable]
fn WindowA() {
    composer.draw(DrawCmd::Text {
        x: 0.0,
        y: 0.0,
        text: "WINDOW_A".to_string(),
        size: 12.0,
        color: [0.0, 0.0, 0.0, 1.0],
    });
}

#[composable]
fn WindowB() {
    composer.draw(DrawCmd::Text {
        x: 0.0,
        y: 0.0,
        text: "WINDOW_B".to_string(),
        size: 12.0,
        color: [0.0, 0.0, 0.0, 1.0],
    });
}

#[composable]
fn LocalReader(local: CompositionLocal<&'static str>, out: std::rc::Rc<std::cell::RefCell<String>>) {
    let value = currentLocal(local);
    *out.borrow_mut() = value.to_string();
}

#[test]
fn provider_values_are_isolated_per_window() {
    let context = ComposeContext::new();
    let local = compositionLocalOf("default");
    let first = context.createWindow();
    let second = context.createWindow();
    let out1 = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let out2 = std::rc::Rc::new(std::cell::RefCell::new(String::new()));

    context.recompose(first, |_| {
        let out = out1.clone();
        rustmp_call!(CompositionLocalProvider, local, "first", move || {
            rustmp_call!(LocalReader, local, out);
        });
    });
    context.recompose(second, |_| {
        let out = out2.clone();
        rustmp_call!(CompositionLocalProvider, local, "second", move || {
            rustmp_call!(LocalReader, local, out);
        });
    });
    assert_eq!(*out1.borrow(), "first");
    assert_eq!(*out2.borrow(), "second");
}

#[test]
fn each_window_keeps_its_own_commands() {
    let context = ComposeContext::new();
    let main = context.createWindow();
    let child = context.createWindow();
    context.recompose(main, |_| { rustmp_call!(WindowA); });
    context.recompose(child, |_| { rustmp_call!(WindowB); });
    let text = |window| {
        context.drawCommands(window).into_iter().find_map(|cmd| match cmd {
            DrawCmd::Text { text, .. } => Some(text),
            _ => None,
        })
    };
    assert_eq!(text(main), Some("WINDOW_A".to_string()));
    assert_eq!(text(child), Some("WINDOW_B".to_string()));
}
