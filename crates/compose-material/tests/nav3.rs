//! Navigation 3（状态驱动导航栈）回归：
//! 1) 栈顶 entry 渲染 / push 换页 / 返回键弹栈；
//! 2) 自定义 on_back 接管返回；
//! 3) 装饰器包裹内容 + entry 弹出后 on_pop 回调；
//! 4) DialogSceneStrategy 走平台对话框，返回键先关对话框再弹栈；
//! 5) 自定义 SceneStrategy（双栏）同时组合多个 entry。

use std::cell::{Cell, RefCell};

use compose::foundation::Constraints;
use compose::layout::{
    Alignment, Arrangement, Box, Column, CrossAxisAlignment, DrawCmd, Modifier, NodeRef, Row,
    TextStyle, create_root_node, draw_tree, perform_layout, set_viewport,
};
use compose::material::{ColorScheme, MaterialTheme};
use compose::runtime::{Composition, Recomposer, advance_frame};
use compose::ui::window::DialogProperties;
use compose_material::nav3::{
    DialogSceneStrategy, NavBackStack, NavDisplay, NavEntry, NavEntryDecorator, NavTransition,
    Scene, SceneStrategy, SinglePaneSceneStrategy, dialog_metadata, dispatch_back,
};
use compose_material::{OverlayHost, Text};

fn dialog_props() -> DialogProperties {
    DialogProperties {
        use_platform_default_width: false,
        ..DialogProperties::default()
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum Route {
    Home,
    Detail,
    Confirm,
}

fn provider(key: &Route) -> NavEntry<Route> {
    let entry = |title: &'static str| {
        NavEntry::new(key.clone(), move |_| {
            Text(title, TextStyle::new(), Modifier::new())
        })
    };
    match key {
        Route::Home => entry("Home"),
        Route::Detail => entry("Detail"),
        Route::Confirm => entry("Confirm?").metadata(dialog_metadata(dialog_props())),
    }
}

fn frames(root: NodeRef, n: usize) {
    for _ in 0..n {
        advance_frame(1.0 / 60.0);
        Recomposer::recompose_pending();
        perform_layout(root.clone(), Constraints::tight(400.0, 600.0));
    }
}

fn texts(root: NodeRef) -> Vec<String> {
    draw_tree(root)
        .into_iter()
        .filter_map(|cmd| match cmd {
            DrawCmd::Text { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

fn mount(stack: NavBackStack<Route>) -> NodeRef {
    set_viewport(400.0, 600.0);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        MaterialTheme(ColorScheme::light(), move || {
            OverlayHost(Modifier::new().fill_max_size(), move || {
                NavDisplay(stack)
                    .scene_strategies(vec![DialogSceneStrategy(), SinglePaneSceneStrategy()])
                    .transition(NavTransition::fade())
                    .pop_transition(NavTransition::fade())
                    .entry_provider(provider)
                    .show();
            });
        });
    });
    frames(root.clone(), 2);
    root
}

#[test]
fn push_renders_new_entry_and_back_pops() {
    let stack = NavBackStack::new(vec![Route::Home]);
    let root = mount(stack);
    assert!(texts(root.clone()).iter().any(|t| t == "Home"));

    stack.push(Route::Detail);
    frames(root.clone(), 30);
    let shown = texts(root.clone());
    assert!(shown.iter().any(|t| t == "Detail"), "push 后应显示 Detail: {shown:?}");
    assert!(!shown.iter().any(|t| t == "Home"), "单窗格不应继续组合历史 entry");

    assert!(dispatch_back(), "NavDisplay 应登记返回处理");
    frames(root.clone(), 30);
    assert!(
        texts(root).iter().any(|t| t == "Home"),
        "返回后应回到 Home"
    );
}

#[test]
fn custom_on_back_receives_back() {
    thread_local! {
        static HITS: Cell<u32> = const { Cell::new(0) };
    }
    fn bump() {
        HITS.with(|hits| hits.set(hits.get() + 1));
    }

    HITS.with(|hits| hits.set(0));
    set_viewport(400.0, 600.0);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    let stack = NavBackStack::new(vec![Route::Home, Route::Detail]);
    comp.set_content(move || {
        MaterialTheme(ColorScheme::light(), move || {
            OverlayHost(Modifier::new().fill_max_size(), move || {
                NavDisplay(stack)
                    .entry_provider(provider)
                    .on_back(bump)
                    .show();
            });
        });
    });
    frames(root, 30);
    assert!(dispatch_back());
    assert_eq!(HITS.with(|hits| hits.get()), 1, "自定义 on_back 应被调用");
    assert_eq!(stack.len(), 2, "自定义 on_back 不弹栈（由调用方决定语义）");
}

#[test]
fn decorator_wraps_content_and_reports_pop() {
    thread_local! {
        static POPS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    POPS.with(|pops| pops.borrow_mut().clear());
    set_viewport(400.0, 600.0);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    let stack = NavBackStack::new(vec![Route::Home]);
    comp.set_content(move || {
        MaterialTheme(ColorScheme::light(), move || {
            OverlayHost(Modifier::new().fill_max_size(), move || {
                let decorator = NavEntryDecorator::new(
                    |entry: &NavEntry<Route>, inner: std::rc::Rc<dyn Fn()>| {
                        let content_key = entry.content_key.clone();
                        Column(
                            Modifier::new(),
                            Arrangement::Start,
                            CrossAxisAlignment::Start,
                            move || {
                                Text(
                                    format!("[{content_key}]"),
                                    TextStyle::new(),
                                    Modifier::new(),
                                );
                                inner();
                            },
                        );
                    },
                )
                .on_pop(|key: &Route| POPS.with(|pops| pops.borrow_mut().push(format!("{key:?}"))));
                NavDisplay(stack)
                    .entry_provider(provider)
                    .decorators(vec![decorator])
                    .show();
            });
        });
    });
    frames(root.clone(), 2);
    assert!(
        texts(root.clone()).iter().any(|t| t.starts_with('[')),
        "装饰器内容应包裹 entry"
    );

    stack.push(Route::Detail);
    frames(root.clone(), 30);
    assert!(texts(root.clone()).iter().any(|t| t == "Detail"));

    assert!(dispatch_back());
    frames(root, 40);
    let pops = POPS.with(|pops| pops.borrow().clone());
    assert_eq!(pops, vec!["Detail".to_string()], "弹出后应回调 on_pop");
}

#[cfg(any(
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_env = "ohos"
))]
#[test]
fn dialog_scene_renders_in_dialog_and_dismiss_pops() {
    let stack = NavBackStack::new(vec![Route::Home, Route::Confirm]);
    let root = mount(stack);

    // 对话框：全窗 32% 遮罩 + 内容贴合尺寸并居中（回归：装饰器曾用
    // fill_max_size 把弹层撑满窗口，导致居中算出 (0,0) 贴左上）。
    let cmds = draw_tree(root.clone());
    let dim = cmds.iter().any(|c| {
        matches!(c, DrawCmd::FillRect { x, y, w, h, .. }
            if *x <= 0.5 && *y <= 0.5 && *w >= 400.0 && *h >= 600.0)
    });
    assert!(dim, "对话框应绘制全窗遮罩");
    let (tx, ty) = cmds
        .iter()
        .find_map(|c| match c {
            DrawCmd::Text { x, y, text, .. } if text == "Confirm?" => Some((*x, *y)),
            _ => None,
        })
        .expect("对话框内容应绘制");
    assert!(
        tx > 100.0 && ty > 100.0,
        "对话框应居中而非贴窗口左上，实际: ({tx}, {ty})"
    );

    let shown = texts(root.clone());
    assert!(shown.iter().any(|t| t == "Home"), "底层场景应保留: {shown:?}");
    assert!(shown.iter().any(|t| t == "Confirm?"), "对话框内容应显示: {shown:?}");

    // 平台返回键：先关最上层对话框（dismiss → on_back → 弹栈）。
    assert!(compose::ui::window::dispatch_back());
    frames(root.clone(), 40);
    let shown = texts(root);
    assert!(!shown.iter().any(|t| t == "Confirm?"), "对话框应已关闭: {shown:?}");
    assert!(shown.iter().any(|t| t == "Home"));
    assert_eq!(stack.len(), 1, "dismiss 应弹掉对话框 entry");
}

#[test]
fn custom_scene_strategy_can_compose_multiple_entries() {
    fn two_pane() -> SceneStrategy<Route> {
        SceneStrategy::new(|entries, _scope| {
            if entries.len() < 2 {
                return None;
            }
            let left = entries[0].clone();
            let right = entries.last().unwrap().clone();
            let all = entries.to_vec();
            Some(Scene::new(all, move || {
                let left = left.clone();
                let right = right.clone();
                Row(
                    Modifier::new().fill_max_size(),
                    Arrangement::Start,
                    CrossAxisAlignment::Start,
                    move || {
                        Box(Modifier::new().weight(1.0, true), Alignment::TopStart, {
                            let left = left.clone();
                            move || left.Content()
                        });
                        Box(Modifier::new().weight(1.0, true), Alignment::TopStart, {
                            let right = right.clone();
                            move || right.Content()
                        });
                    },
                );
            }))
        })
    }

    set_viewport(400.0, 600.0);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    let stack = NavBackStack::new(vec![Route::Home, Route::Detail]);
    comp.set_content(move || {
        MaterialTheme(ColorScheme::light(), move || {
            OverlayHost(Modifier::new().fill_max_size(), move || {
                NavDisplay(stack)
                    .scene_strategies(vec![two_pane()])
                    .entry_provider(provider)
                    .show();
            });
        });
    });
    frames(root.clone(), 2);
    let shown = texts(root);
    assert!(shown.iter().any(|t| t == "Home"), "左栏应组合 Home: {shown:?}");
    assert!(shown.iter().any(|t| t == "Detail"), "右栏应组合 Detail: {shown:?}");
}
