//! Material compatibility facade for the core window overlay system.
//!
//! Overlay ownership, composition contexts, lifecycle and popup/dialog behavior
//! live in `compose::ui::window`. This module keeps the historical Material API
//! names and the small action-callback bridge used by existing widgets.

use std::cell::RefCell;
use std::collections::HashMap;

pub use compose::ui::window::*;

thread_local! {
    /// 零次性动作回调表（在 `Fn` 闭包里复用 `FnOnce` 语义的回调）。
    static ACTION_CB: RefCell<HashMap<u64, Box<dyn Fn()>>> = RefCell::new(HashMap::new());
    /// 带索引的动作回调表（列表项关闭 / 选中）。
    static IDX_CB: RefCell<HashMap<u64, Box<dyn Fn(usize)>>> = RefCell::new(HashMap::new());
}

/// 登记动作回调（`Fn` 闭包内需要调用一次性回调时使用）。
pub fn PutAction(key: u64, action: impl Fn() + 'static) {
    ACTION_CB.with(|m| {
        m.borrow_mut().insert(key, Box::new(action));
    });
}

/// 触发 [`PutAction`] 登记的动作。
pub fn RunAction(key: u64) {
    let action = ACTION_CB.with(|m| m.borrow_mut().remove(&key));
    if let Some(action) = action {
        action();
        ACTION_CB.with(|m| {
            m.borrow_mut().entry(key).or_insert(action);
        });
    }
}

/// 登记带索引的动作回调。
pub fn PutIndexedAction(key: u64, action: impl Fn(usize) + 'static) {
    IDX_CB.with(|m| {
        m.borrow_mut().insert(key, Box::new(action));
    });
}

/// 触发 [`PutIndexedAction`] 登记的动作。
pub fn RunIndexedAction(key: u64, index: usize) {
    let action = IDX_CB.with(|m| m.borrow_mut().remove(&key));
    if let Some(action) = action {
        action(index);
        IDX_CB.with(|m| {
            m.borrow_mut().entry(key).or_insert(action);
        });
    }
}
