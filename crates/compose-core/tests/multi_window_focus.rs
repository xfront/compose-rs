//! 多窗口焦点 / 悬停隔离的回归测试。
//!
//! 焦点与悬停在运行时里是全局单份（节点 / 作用域 id 本身全局唯一），但失焦事件
//! 按窗口分别到达。若无差别清理，A 失焦与 B 获焦 / B 悬停在同一轮交叠时会把 B
//! 刚建立的状态清掉。这里在「两个组合根」的无头条件下验证按根隔离语义。

use std::cell::Cell;
use std::rc::Rc;

use compose::layout::{
    add_node, current_root, dispatch_hover_at, dispatch_hover_left, set_current_root, Modifier,
    NodeRef, Policy,
};
use compose::material::ColorScheme;
use compose::render::Kernel;
use compose::runtime::{
    clear_focus_in_window, current_node, focused_scope, register_root_window, set_focus,
    unregister_root_window, with_runtime, NavKey, ScopeId,
};

struct Win {
    kernel: Kernel,
    node: Rc<std::cell::RefCell<Option<NodeRef>>>,
    focus_scope: Rc<std::cell::RefCell<Option<ScopeId>>>,
    hover_left: Rc<Cell<i32>>,
}

/// 建一个「窗口」：唯一根 + 一个组合期登记的节点，节点带键盘/悬停处理器。
fn window(token: u64) -> Win {
    let node = Rc::new(std::cell::RefCell::new(None::<NodeRef>));
    let focus_scope = Rc::new(std::cell::RefCell::new(None::<ScopeId>));
    let hover_left = Rc::new(Cell::new(0));
    let (n2, fs2, hl2) = (node.clone(), focus_scope.clone(), hover_left.clone());
    let kernel = Kernel::new(ColorScheme::light(), move || {
        let id = add_node(Policy::Leaf, Modifier::new().size(10.0, 10.0));
        with_runtime(|rt| {
            id.borrow_mut().key_handler = Some(Box::new(|_: NavKey| {}));
            let c = hl2.clone();
            id.borrow_mut().hover_handler = Some(Box::new(move |on: bool| {
                if !on {
                    c.set(c.get() + 1);
                }
            }));
        });
        *n2.borrow_mut() = Some(id.clone());
        // focusable 语义：建一个内容作用域作为焦点目标（其 key_handler 在节点上）。
        *fs2.borrow_mut() = Some(compose::layout::with_content_scope(id, || {}));
    });
    register_root_window(kernel.root.clone(), token);
    Win { kernel, node, focus_scope, hover_left }
}

fn in_root<F: FnOnce() -> R, R>(root: NodeRef, f: F) -> R {
    let prev = current_root();
    set_current_root(Some(root));
    let r = f();
    set_current_root(prev);
    r
}

#[test]
fn clear_focus_in_window_only_clears_the_matching_window() {
    let a = window(1);
    let b = window(2);
    let sid_b = b.focus_scope.borrow().unwrap();
    set_focus(sid_b);
    assert_eq!(focused_scope(), Some(sid_b));

    // A 窗口失焦不应清掉属于 B 的焦点（同轮交叠串扰）。
    assert!(!clear_focus_in_window(1), "A 没有焦点，清除应返回 false");
    assert_eq!(focused_scope(), Some(sid_b), "B 的焦点必须保留");

    // B 窗口失焦才真正清掉。
    assert!(clear_focus_in_window(2), "B 持有焦点，清除应返回 true");
    assert_eq!(focused_scope(), None);

    unregister_root_window(a.kernel.root);
    unregister_root_window(b.kernel.root);
}

#[test]
fn hover_left_in_one_root_does_not_clear_the_other() {
    let a = window(1);
    let b = window(2);
    let node_b = b.node.borrow().clone().unwrap();

    // 先在 B 建立悬停（模拟 B 的 CursorMoved 先到）。
    in_root(b.kernel.root.clone(), || dispatch_hover_at(node_b));
    assert_eq!(b.hover_left.get(), 0);

    // A 的 CursorLeft（在 A 根上下文里）不得误清 B 的悬停。
    in_root(a.kernel.root.clone(), dispatch_hover_left);
    assert_eq!(b.hover_left.get(), 0, "A 失焦不应触发 B 的 hover leave");
    assert_eq!(a.hover_left.get(), 0, "A 自己没有悬停，leave 计数应为 0");

    // B 自己的 leave 才生效。
    in_root(b.kernel.root.clone(), dispatch_hover_left);
    assert_eq!(b.hover_left.get(), 1, "B 的 hover leave 应正常触发");

    unregister_root_window(a.kernel.root);
    unregister_root_window(b.kernel.root);
}
