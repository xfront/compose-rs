//! Application 全局对象无头测试。

use compose::layout::{Alignment, create_root_node};
use compose::prelude::*;
use compose::runtime::{Composition, Recomposer};
use compose_material::Text;
use std::cell::RefCell;

thread_local! {
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn log(msg: String) {
    LOG.with(|l| l.borrow_mut().push(msg));
}

fn logged() -> Vec<String> {
    LOG.with(|l| l.borrow().clone())
}

#[test]
fn application_clones_share_same_data() {
    let app = Application::new(0u32);
    let other = app.clone();

    app.set(7);
    assert_eq!(other.get(), 7);

    other.with_mut(|v| *v += 1);
    assert_eq!(app.get(), 8);
}

#[test]
fn local_application_provides_to_composition() {
    LOG.with(|l| l.borrow_mut().clear());
    let root = create_root_node(Alignment::TopStart);
    let app = Application::new(3u32);
    let provided = app.clone();
    let comp = Composition::new(root);

    comp.set_content(move || {
        LocalApplication::<u32>::provides(provided.clone(), || {
            let current = LocalApplication::<u32>::current();
            current.with_mut(|v| *v += 1);
            log(format!("app:{}", current.get()));
        });
    });

    Recomposer::recompose_pending();
    assert_eq!(app.get(), 4);
    assert_eq!(logged(), vec!["app:4"]);
}

struct Globals {
    clicks: MutableState<u32>,
}

#[test]
fn application_state_drives_recomposition() {
    LOG.with(|l| l.borrow_mut().clear());
    let root = create_root_node(Alignment::TopStart);
    let app = Application::new(Globals {
        clicks: mutable_state_of(0),
    });
    let provided = app.clone();
    let comp = Composition::new(root);

    comp.set_content(move || {
        let app = provided.clone();
        LocalApplication::<Globals>::provides(app, || {
            let clicks = LocalApplication::<Globals>::current().with(|g| g.clicks);
            let n = clicks.get();
            log(format!("n:{n}"));
            Text(format!("{n}"), TextStyle::new(), Modifier::new());
        });
    });

    Recomposer::recompose_pending();
    assert_eq!(logged(), vec!["n:0"]);

    app.with(|g| g.clicks).set(2);
    Recomposer::recompose_pending();
    assert_eq!(logged(), vec!["n:0", "n:2"]);
}

#[test]
fn global_application_is_visible_outside_composition() {
    Application::<u32>::clear_global();
    let app = Application::new(9u32);
    Application::set_global(app.clone());

    assert_eq!(LocalApplication::<u32>::try_current().unwrap().get(), 9);
    Application::<u32>::global().set(10);
    assert_eq!(app.get(), 10);

    Application::<u32>::clear_global();
}
