//! 回归：定向重组（advance_frame 的全局帧）在另一窗口的 WindowCtx 下运行时，
//! 被重组的作用域必须读到**自己归属**的 current_window token，而不是正在绘制的窗口。
//! 这是浮层/菜单串窗（viewer 的下拉菜单跑到主窗口）的根因。

use std::cell::RefCell;

use compose::foundation::Constraints;
use compose::layout::{Alignment, create_root_node, perform_layout, set_current_root};
use compose::runtime::{
    Composition, Recomposer, advance_frame, mutable_state_of, register_root_window,
    set_current_window_token, unregister_root_window,
};

const MAIN_TOKEN: u64 = 1001;
const VIEW_TOKEN: u64 = 2002;

thread_local! {
    static MAIN_SEEN: RefCell<Vec<Option<u64>>> = const { RefCell::new(Vec::new()) };
    static VIEW_SEEN: RefCell<Vec<Option<u64>>> = const { RefCell::new(Vec::new()) };
}

#[test]
fn recompose_scope_restores_its_own_window_token() {
    let main_rev = mutable_state_of(0u32);
    let view_rev = mutable_state_of(0u32);

    let main_root = create_root_node(Alignment::TopStart);
    {
        let rev = main_rev;
        let comp = Composition::new(main_root.clone());
        comp.set_content(move || {
            let _ = rev.get();
            MAIN_SEEN.with(|s| s.borrow_mut().push(compose::runtime::current_window_token()));
        });
    }
    let view_root = create_root_node(Alignment::TopStart);
    {
        let rev = view_rev;
        let comp = Composition::new(view_root.clone());
        comp.set_content(move || {
            let _ = rev.get();
            VIEW_SEEN.with(|s| s.borrow_mut().push(compose::runtime::current_window_token()));
        });
    }
    register_root_window(main_root.clone(), MAIN_TOKEN);
    register_root_window(view_root.clone(), VIEW_TOKEN);

    // 首次组合在各自 token 下进行（模拟 WindowCtx::enter）。
    set_current_window_token(Some(MAIN_TOKEN));
    set_current_root(Some(main_root.clone()));
    perform_layout(main_root.clone(), Constraints::tight(300.0, 200.0));
    set_current_root(None);
    set_current_window_token(Some(VIEW_TOKEN));
    set_current_root(Some(view_root.clone()));
    perform_layout(view_root.clone(), Constraints::tight(300.0, 200.0));
    set_current_root(None);
    set_current_window_token(None);

    MAIN_SEEN.with(|s| s.borrow_mut().clear());
    VIEW_SEEN.with(|s| s.borrow_mut().clear());

    // 让两个窗口的作用域都失效；然后在"主窗口 token"上下文里推进全局帧
    // （生产路径：pump() 在 WindowCtx::enter(主窗口) 内调用 advance_frame）。
    main_rev.set(1);
    view_rev.set(1);
    set_current_window_token(Some(MAIN_TOKEN));
    advance_frame(1.0 / 60.0);
    Recomposer::recompose_pending();
    set_current_window_token(None);

    let main_seen = MAIN_SEEN.with(|s| s.borrow().clone());
    let view_seen = VIEW_SEEN.with(|s| s.borrow().clone());
    assert!(!main_seen.is_empty(), "主窗口应被重组");
    assert!(!view_seen.is_empty(), "viewer 应被重组");
    assert!(
        main_seen.iter().all(|t| *t == Some(MAIN_TOKEN)),
        "主窗口 scope 应读到自己的 token, got {:?}", main_seen
    );
    assert!(
        view_seen.iter().all(|t| *t == Some(VIEW_TOKEN)),
        "viewer scope 即使在主窗口 token 下推进帧, 也应读到自己的 token, got {:?}",
        view_seen
    );

    unregister_root_window(main_root);
    unregister_root_window(view_root);
}
