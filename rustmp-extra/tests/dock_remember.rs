//! `rememberDockState` —— 组合期记住已注册面板与布局状态（位置 / 比例等）。

use rustmp::ui::Modifier;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rustmp::runtime::runtime::{ComposeContext, WindowId};
use rustmp::rustmp_call;
use rustmp_extra::{
    ratio_by_path, rememberDockState, rememberDockStateWith, DockArea, DockDirection,
    DockState, DockModel, DockNode, DockRect, DockTheme, DockableOptions,
    DockingTheme, PanelId,
};

fn panel(dock: &DockState, title: &str) -> PanelId {
    dock.registerPanel(title, DockableOptions::default(), Rc::new(|_: DockRect| {}))
}

/// 首次组合的装配：注册两个面板并给出初始标签组，附带返回面板 id 表。
fn build(dock: &DockState, calls: &Rc<Cell<u32>>) -> (DockNode, Vec<PanelId>) {
    calls.set(calls.get() + 1);
    let a = panel(dock, "A");
    let b = panel(dock, "B");
    (DockNode::tabs(&dock.nodeIds(), &[a, b]), vec![a, b])
}

/// 组合一趟：记忆会话 → 祖先提供主题 → 绘制停靠区，并把会话交给测试观察。
fn compose(
    context: &ComposeContext,
    window: WindowId,
    calls: Rc<Cell<u32>>,
    seen: Rc<RefCell<Vec<(DockState, Vec<PanelId>)>>>,
) {
    context.recompose(window, move |_| {
        let (dock, ids) = rememberDockStateWith(|dock| build(dock, &calls));
        seen.borrow_mut().push((dock.clone(), ids));
        rustmp_call!(DockTheme, dock.clone(), DockingTheme::standard(), || {
            rustmp_call!(DockArea, Modifier::new().offset(0.0, 0.0).size(800.0_f32, 600.0_f32), dock);
        });
    });
}

/// 组合一趟（简洁版入口）：只记忆会话句柄，面板 id 由注册表读回。
fn compose_simple(
    context: &ComposeContext,
    window: WindowId,
    calls: Rc<Cell<u32>>,
    seen: Rc<RefCell<Vec<DockState>>>,
) {
    context.recompose(window, move |_| {
        let dock = rememberDockState(|dock| build(dock, &calls).0);
        seen.borrow_mut().push(dock.clone());
        rustmp_call!(DockTheme, dock.clone(), DockingTheme::standard(), || {
            rustmp_call!(DockArea, Modifier::new().offset(0.0, 0.0).size(800.0_f32, 600.0_f32), dock);
        });
    });
}

#[test]
fn remember_dock_state_runs_init_once_and_keeps_session() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let calls = Rc::new(Cell::new(0_u32));
    let seen: Rc<RefCell<Vec<(DockState, Vec<PanelId>)>>> = Rc::new(RefCell::new(Vec::new()));

    for _ in 0..3 {
        compose(&context, window, calls.clone(), seen.clone());
    }

    assert_eq!(calls.get(), 1, "注册面板与构造初始布局只在首次组合执行");
    let seen = seen.borrow();
    assert_eq!(seen.len(), 3);
    let (first, ids) = &seen[0];
    assert_eq!(ids, &vec![1, 2], "面板 id 跨重组稳定");
    assert_eq!(first.registry().ids(), *ids, "注册表不重复注册");
    for (dock, later_ids) in seen.iter() {
        assert_eq!(
            dock.localDockingTheme().raw(),
            first.localDockingTheme().raw(),
            "祖先 DockTheme 与 DockArea 始终共用同一份会话句柄"
        );
        assert_eq!(dock.registry().ids(), first.registry().ids());
        assert_eq!(later_ids, ids, "rememberDockStateWith 的附带产物也被记住");
    }
    assert!(first.isDocked(ids[0]));
}

#[test]
fn remember_dock_state_keeps_layout_position_across_recompositions() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let calls = Rc::new(Cell::new(0_u32));
    let seen: Rc<RefCell<Vec<DockState>>> = Rc::new(RefCell::new(Vec::new()));

    compose_simple(&context, window, calls.clone(), seen.clone());
    let dock = seen.borrow()[0].clone();
    let ids = dock.registry().ids();
    assert!(ratio_by_path(dock.model().root.as_ref().unwrap(), &[]).is_none());

    // 用户调整工作区：把 B 停靠到 A 的东侧（0.3），并覆盖显示标题。
    dock.dock(ids[1], Some(ids[0]), DockDirection::East, 0.3);
    dock.setPanelTitle(ids[1], "B / 已移动");
    let before: DockModel = dock.model();

    compose_simple(&context, window, calls.clone(), seen.clone());
    assert_eq!(calls.get(), 1, "重组不得重跑 init 装配");
    let seen = seen.borrow();
    assert_eq!(seen.len(), 2);
    let again = &seen[1];
    assert_eq!(again.registry().ids(), ids, "简洁版入口同样不重复注册");
    let after = again.model();
    assert_eq!(
        ratio_by_path(after.root.as_ref().unwrap(), &[]),
        ratio_by_path(before.root.as_ref().unwrap(), &[]),
        "分割比例（位置状态）跨重组保持，不被初始树覆盖"
    );
    let ratio = ratio_by_path(after.root.as_ref().unwrap(), &[]).unwrap();
    assert!(ratio > 0.0 && ratio < 1.0, "布局应已变为带比例的分割树");
    assert_eq!(after.root.as_ref().unwrap().collect_ids(), before.root.as_ref().unwrap().collect_ids());
    assert_eq!(
        again.registry().info(ids[1]).unwrap().title,
        "B / 已移动",
        "面板信息状态也在同一会话中保持"
    );
}
