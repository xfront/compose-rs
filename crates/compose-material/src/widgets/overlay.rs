//! Material compatibility facade for the core window overlay system.
//!
//! Overlay ownership, composition contexts, lifecycle and popup/dialog behavior
//! live in `compose::ui::window`. This module keeps the historical Material API
//! names and the small action-callback bridge used by existing widgets.
//!
//! 动作回调不再按 `u64` key 存在全局表：调用方传入当前节点，回调挂在节点上，
//! 随节点 GC 一起释放；同一类型多份状态由 `NodeData` 静态地址区分。

use std::rc::Rc;

use compose::layout::NodeRef;

pub use compose::ui::window::*;

compose::node_data! {
    /// 零次性动作回调（在 `Fn` 闭包里复用 `FnOnce` 语义的回调）。
    ACTION: Rc<dyn Fn()>;
    /// 带索引的动作回调（列表项关闭 / 选中）。
    INDEXED_ACTION: Rc<dyn Fn(usize)>;
}

/// 登记动作回调到当前节点。
#[compose::composable]
pub fn PutAction(node: &NodeRef, action: impl Fn() + 'static) {
    node.put_data(&ACTION, Rc::new(action));
}

/// 触发挂在该节点上的动作。
#[compose::composable]
pub fn RunAction(node: &NodeRef) {
    let action = node.data(&ACTION).map(|g| g.clone());
    if let Some(action) = action {
        action();
    }
}

/// 登记带索引的动作回调到当前节点。
#[compose::composable]
pub fn PutIndexedAction(node: &NodeRef, action: impl Fn(usize) + 'static) {
    node.put_data(&INDEXED_ACTION, Rc::new(action));
}

/// 触发挂在该节点上的带索引动作。
#[compose::composable]
pub fn RunIndexedAction(node: &NodeRef, index: usize) {
    let action = node.data(&INDEXED_ACTION).map(|g| g.clone());
    if let Some(action) = action {
        action(index);
    }
}
