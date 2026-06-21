//! 应用动作队列：让组合期登记的命中区能把「需要 &mut DesktopApp」的副作用
//! 投递给 desktop 的事件骨架执行。
//!
//! runtime 的 `registerHit` 闭包是 `Fn()`，只能写 `MutableState`，拿不到宿主。
//! 但 story 的部分点击要开窗口 / 关窗口 / 窗口管理 / 触发菜单动作。过去靠 story
//! 的 `Click` 枚举 + `dispatchClick` 大 match 在事件期完成；现在改为：组合期闭包
//! 调 `postAppAction` 投递一个带 `&mut DesktopApp` 的闭包，desktop 在控件命中后
//! 统一 `drainAppActions` 执行。`Click` 枚举与 `dispatchClick` 随之删除。

use std::cell::RefCell;
use std::rc::Rc;

use crate::DesktopApp;
use rustmp_runtime::runtime::{extension, WindowId};

/// 一个应用级动作：在事件期由 desktop 调用，可访问宿主与窗口 id。
pub type AppAction = Rc<dyn Fn(&mut DesktopApp, WindowId)>;

#[derive(Default)]
struct AppActionQueue {
    pending: Vec<AppAction>,
}

fn queue() -> Rc<RefCell<AppActionQueue>> {
    extension::<AppActionQueue>()
}

/// 组合期（或其它闭包上下文）投递一个应用级动作。
pub fn postAppAction(action: impl Fn(&mut DesktopApp, WindowId) + 'static) {
    queue().borrow_mut().pending.push(Rc::new(action));
}

/// 事件期排空并执行全部待处理动作（FIFO，与登记顺序一致）。
pub fn drainAppActions(app: &mut DesktopApp, window: WindowId) {
    let pending = std::mem::take(&mut queue().borrow_mut().pending);
    for action in pending {
        action(app, window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustmp_runtime::prelude::mutableStateOf;

    #[test]
    fn post_and_drain_actions_run_in_order() {
        // DesktopApp::new 会重置 state arena，须先建 app 再建 state。
        let mut app = DesktopApp::new();
        let queue = queue();
        queue.borrow_mut().pending.clear();
        let log = mutableStateOf(String::new());
        let l = log;
        postAppAction(move |_, _| l.set(format!("{}a", l.peek())));
        let l = log;
        postAppAction(move |_, _| l.set(format!("{}b", l.peek())));
        drainAppActions(&mut app, WindowId(1));
        assert_eq!(log.get(), "ab");
        // 排空后再投递仍可执行。
        let l = log;
        postAppAction(move |_, _| l.set(format!("{}c", l.peek())));
        drainAppActions(&mut app, WindowId(1));
        assert_eq!(log.get(), "abc");
    }
}
