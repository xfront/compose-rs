//! desktop 多窗口与非模态对话框的无头验证。

use rustmp_runtime::prelude::*;
use rustmp::desktop::{DesktopApp, WindowConfig};

#[test]
fn open_window_and_non_modal_dialog_are_separate_runtime_windows() {
    let mut app = DesktopApp::new();
    let main_window = app.openWindow(WindowConfig::new("main").size(800, 600), || {});
    let dialog = app.openDialog(
        main_window,
        WindowConfig::dialog("dialog", main_window).size(400, 300),
        || {},
    );

    assert_eq!(app.windowCount(), 2);
    assert_eq!(app.context.windowCount(), 2);
    assert_eq!(app.parent(dialog), Some(main_window));
    assert!(app.isDialog(dialog));
    assert!(!app.isDialog(main_window));
}

#[test]
fn closing_dialog_does_not_close_parent() {
    let mut app = DesktopApp::new();
    let main_window = app.openWindow(WindowConfig::new("main"), || {});
    let dialog = app.openDialog(main_window, WindowConfig::dialog("dialog", main_window), || {});

    assert!(app.closeWindow(dialog));
    assert_eq!(app.windowCount(), 1);
    assert_eq!(app.context.windowCount(), 1);
    assert_eq!(app.parent(main_window), None);
}

#[test]
fn has_modal_tracks_open_and_closed_dialogs() {
    use rustmp::desktop::{DesktopApp, WindowConfig};
    let mut app = DesktopApp::new();
    let main_window = app.openWindow(WindowConfig::new("main"), || {});
    assert!(!app.hasModal());

    let dialog = app.openModalDialog(
        main_window,
        WindowConfig::modal("modal", main_window),
        || {},
    );
    assert!(app.hasModal());
    assert!(app.hasModalChild(main_window));

    assert!(app.closeWindow(dialog));
    assert!(!app.hasModal());
    assert!(!app.hasModalChild(main_window));
    // 关掉后仍可再次打开。
    let again = app.openModalDialog(
        main_window,
        WindowConfig::modal("modal again", main_window),
        || {},
    );
    assert!(app.hasModal());
    assert!(app.closeWindow(again));
}

#[test]
fn states_created_after_desktop_app_are_valid() {
    // 回归测试：DesktopApp::new() 会重置 thread-local runtime。
    // MutableState 必须在它之后创建，否则 ID 指向已废弃的 arena 并在读取时 panic。
    let mut app = DesktopApp::new();
    let page = mutableStateOf(1_u32);
    let counter = mutableStateOf(0_u32);

    assert_eq!(page.get(), 1);
    assert_eq!(counter.get(), 0);

    app.setState(page, 2);
    assert_eq!(page.get(), 2);

    let window = app.openWindow(WindowConfig::new("main"), || {});
    app.setState(counter, 42);
    assert_eq!(counter.get(), 42);
    assert_eq!(page.get(), 2);
    let _ = window;
}
