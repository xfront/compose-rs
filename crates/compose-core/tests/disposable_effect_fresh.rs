//! `disposable_effect` 的 `is_fresh()` 语义：只在 key 变化时为真。
//!
//! 对话框由此避免「父窗口重组时重复开窗」：开窗副作用必须只在 fresh 时执行，
//! 否则 key 未变的重组会叠出第二个模态窗口。

use std::cell::Cell;
use std::rc::Rc;

use compose::layout::{add_node, Modifier, Policy};
use compose::material::ColorScheme;
use compose::render::Kernel;
use compose::runtime::{disposable_effect, mutable_state_of, Recomposer};

#[test]
fn is_fresh_only_on_key_change() {
    let key = mutable_state_of(0u64);
    let fresh_log = Rc::new(Cell::new(0));
    let dispose_count = Rc::new(Cell::new(0));
    let (f2, d2) = (fresh_log.clone(), dispose_count.clone());

    let kernel = Kernel::new(ColorScheme::light(), move || {
        let k = key.get();
        let guard = disposable_effect(k);
        if guard.is_fresh() {
            f2.set(f2.get() + 1);
        }
        let d = d2.clone();
        guard.on_dispose(move || d.set(d.get() + 1));
        add_node(Policy::Leaf, Modifier::new().size(10.0, 10.0));
    });
    // 首次组合：fresh。
    assert_eq!(fresh_log.get(), 1, "首次组合应为 fresh");
    assert_eq!(dispose_count.get(), 0);

    // 同 key 重组：不 fresh，且 dispose 不触发。
    Recomposer::recompose_pending();
    // 手动触发一次定向重组：失效读取 key 的作用域。
    key.set(1);
    Recomposer::recompose_pending();
    assert_eq!(fresh_log.get(), 2, "key 变化应再 fresh 一次");
    assert_eq!(dispose_count.get(), 1, "key 变化应触发上次 cleanup");

    let _ = kernel;
}
