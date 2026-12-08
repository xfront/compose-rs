//! Core window overlay lifecycle, composition-context and positioning tests.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use compose::foundation::{Constraints, Offset, Rect, Size};
use compose::layout::{
    Alignment, Box, Modifier, NodeRef, PopupPositionProvider, create_root_node, dispatch_press_down,
    dispatch_press_up, hit_test, node_abs_rect, perform_layout, set_viewport, set_viewport_for,
};
use compose::runtime::{
    Composition, CompositionLocal, Recomposer, ScopeId, focused_scope, mutable_state_of, set_focus,
    with_runtime,
};
use compose::ui::window::{
    CenterPopupPosition, Dialog, DialogProperties, LayoutDirection, Overlay, OverlayHost,
    PopupProperties, PopupWithPosition, PutOverlayContent, call_overlay_content,
    close_all_overlays, close_overlay, dispatch_back, open_overlay, overlay_node, overlay_scope,
};

const A: u64 = 0x4f56_4541;
const B: u64 = 0x4f56_4542;
const CALLBACK_A: u64 = 0x4f56_4543;
const CALLBACK_B: u64 = 0x4f56_4544;

fn win() -> Constraints {
    Constraints::tight(400.0, 300.0)
}

fn layout(root: NodeRef) {
    set_viewport(400.0, 300.0);
    set_viewport_for(root.clone(), 400.0, 300.0);
    perform_layout(root, win());
}

fn host(root: NodeRef) -> NodeRef {
    with_runtime(|rt| rt.node(root).borrow().children[0].id())
}

fn host_children(root: NodeRef) -> Vec<NodeRef> {
    let host = host(root);
    with_runtime(|rt| rt.node(host).borrow().children.iter().map(|c| c.id()).collect())
}

thread_local! {
static LOCAL: CompositionLocal<String> = CompositionLocal::new();
static LOCAL_LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
static DISMISSES: Cell<usize> = const { Cell::new(0) };
static CALLBACK_LOG: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
static PENDING_CALLS: Cell<usize> = const { Cell::new(0) };
static POSITION: RefCell<Option<(Rect, Size, LayoutDirection, Size)>> = const { RefCell::new(None) };
static BASE_FOCUS: Cell<Option<ScopeId>> = const { Cell::new(None) };
}

fn bump_dismiss() {
    DISMISSES.with(|n| n.set(n.get() + 1));
}

#[test]
fn callback_taken_during_close_is_not_restored() {
    CALLBACK_LOG.with(|log| log.borrow_mut().clear());
    PutOverlayContent(CALLBACK_A, || {
        CALLBACK_LOG.with(|log| log.borrow_mut().push("old"));
        PutOverlayContent(CALLBACK_A, || {
            CALLBACK_LOG.with(|log| log.borrow_mut().push("replacement"));
        });
    });
    call_overlay_content(CALLBACK_A);
    call_overlay_content(CALLBACK_A);
    close_overlay(CALLBACK_A);

    PutOverlayContent(CALLBACK_B, || {
        CALLBACK_LOG.with(|log| log.borrow_mut().push("closing"));
        close_overlay(CALLBACK_B);
    });
    call_overlay_content(CALLBACK_B);
    call_overlay_content(CALLBACK_B);

    assert_eq!(
        CALLBACK_LOG.with(|log| log.borrow().clone()),
        vec!["old", "replacement", "closing"]
    );
}

#[test]
fn clearing_pending_anonymous_overlays_removes_callbacks() {
    PENDING_CALLS.with(|n| n.set(0));
    let key = open_overlay(|| {
        PENDING_CALLS.with(|n| n.set(n.get() + 1));
    });
    close_all_overlays();
    call_overlay_content(key);
    assert_eq!(PENDING_CALLS.with(|n| n.get()), 0);
}

#[test]
fn overlay_identity_and_zorder_survive_host_recomposition() {
    let root = create_root_node(Alignment::TopStart);
    let rev = mutable_state_of(0u32);
    let overlay_rev = mutable_state_of(0u32);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        let _ = rev.get();
        OverlayHost(Modifier::new().fill_max_size(), move || {
            Box(
                Modifier::new().size(400.0, 300.0),
                Alignment::TopStart,
                move || {
                    Overlay(A, true, move || {
                        let _ = overlay_rev.get();
                        Box(Modifier::new().size(40.0, 20.0), Alignment::TopStart, || {});
                    });
                    Overlay(B, true, move || {
                        Box(Modifier::new().size(60.0, 30.0), Alignment::TopStart, || {});
                    });
                },
            );
        });
    });
    layout(root.clone());

    let a = overlay_node(A).expect("overlay A");
    let b = overlay_node(B).expect("overlay B");
    let a_scope = overlay_scope(A).unwrap();
    let b_scope = overlay_scope(B).unwrap();
    let children = host_children(root.clone());
    assert_eq!(children.len(), 3, "content + A + B");
    assert_eq!(children[1], a);
    assert_eq!(children[2], b, "后注册的浮层必须在上层");

    rev.set(1);
    Recomposer::recompose_pending();
    layout(root.clone());

    assert_eq!(overlay_node(A), Some(a.clone()), "宿主重组不得重建浮层节点");
    assert_eq!(overlay_node(B), Some(b.clone()));
    assert_eq!(
        overlay_scope(A),
        Some(a_scope),
        "宿主重组不得重建组合上下文"
    );
    assert_eq!(overlay_scope(B), Some(b_scope));
    let children_after = host_children(root.clone());
    assert_eq!(children_after.len(), 3);
    assert_eq!(children_after[1], a);
    assert_eq!(children_after[2], b);

    overlay_rev.set(1);
    Recomposer::recompose_pending();
    layout(root);
    assert_eq!(overlay_node(A), Some(a), "浮层自身重组不得替换根节点");
    assert_eq!(overlay_scope(A), Some(a_scope));
}

#[test]
fn conditional_overlay_is_disposed_without_host_teardown() {
    let root = create_root_node(Alignment::TopStart);
    let open = mutable_state_of(true);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        OverlayHost(Modifier::new().fill_max_size(), move || {
            Box(
                Modifier::new().size(400.0, 300.0),
                Alignment::TopStart,
                move || {
                    Overlay(A, open.get(), move || {
                        Box(Modifier::new().size(40.0, 20.0), Alignment::TopStart, || {});
                    });
                },
            );
        });
    });
    layout(root.clone());
    assert!(overlay_scope(A).is_some());
    assert_eq!(host_children(root.clone()).len(), 2);

    open.set(false);
    Recomposer::recompose_pending();
    layout(root.clone());

    assert!(overlay_scope(A).is_none(), "关闭后独立组合必须销毁");
    assert!(overlay_node(A).is_none());
    assert_eq!(host_children(root).len(), 1, "宿主只保留内容子节点");
}

#[test]
fn nested_overlay_inherits_parent_composition_local() {
    LOCAL_LOG.with(|l| l.borrow_mut().clear());
    let root = create_root_node(Alignment::TopStart);
    let rev = mutable_state_of(0u32);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        let _ = rev.get();
        LOCAL.with(|local| {
            local.provides("outer".to_string(), move || {
                OverlayHost(Modifier::new().fill_max_size(), move || {
                    Overlay(A, true, move || {
                        LOCAL_LOG
                            .with(|log| log.borrow_mut().push(LOCAL.with(|local| local.current())));
                        Overlay(B, true, move || {
                            LOCAL_LOG.with(|log| {
                                log.borrow_mut().push(LOCAL.with(|local| local.current()))
                            });
                            Box(Modifier::new().size(20.0, 20.0), Alignment::TopStart, || {});
                        });
                        Box(Modifier::new().size(40.0, 40.0), Alignment::TopStart, || {});
                    });
                });
            });
        });
    });
    layout(root.clone());
    assert_eq!(
        LOCAL_LOG.with(|l| l.borrow().clone()),
        vec!["outer", "outer"]
    );
    assert!(overlay_scope(B).is_some());

    rev.set(1);
    Recomposer::recompose_pending();
    Recomposer::recompose_pending();
    layout(root);

    assert!(overlay_scope(A).is_some(), "父浮层必须保留");
    assert!(overlay_scope(B).is_some(), "嵌套浮层不得被宿主轮次误剪");
    let log = LOCAL_LOG.with(|l| l.borrow().clone());
    assert!(log.iter().all(|value| value == "outer"), "{log:?}");
}

struct FixedProvider;

impl PopupPositionProvider for FixedProvider {
    fn calculate_position(
        &self,
        anchor_bounds: Rect,
        window_size: Size,
        layout_direction: LayoutDirection,
        popup_content_size: Size,
    ) -> Offset {
        POSITION.with(|p| {
            *p.borrow_mut() = Some((
                anchor_bounds,
                window_size,
                layout_direction,
                popup_content_size,
            ));
        });
        Offset::new(30.0, 40.0)
    }
}

#[test]
fn popup_position_provider_receives_layout_inputs() {
    POSITION.with(|p| *p.borrow_mut() = None);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        OverlayHost(Modifier::new().fill_max_size(), move || {
            Box(
                Modifier::new().size(400.0, 300.0),
                Alignment::TopStart,
                move || {
                    PopupWithPosition(
                        || {},
                        PopupProperties {
                            dismiss_on_click_outside: false,
                            ..PopupProperties::default()
                        },
                        FixedProvider,
                        move || {
                            Box(Modifier::new().size(80.0, 20.0), Alignment::TopStart, || {});
                        },
                    );
                },
            );
        });
    });
    layout(root.clone());

    let popup = host_children(root).last().unwrap().clone();
    let (x, y, w, h) = node_abs_rect(popup);
    assert_eq!((x, y, w, h), (30.0, 40.0, 80.0, 20.0));
    let (anchor, window, direction, content) = POSITION.with(|p| p.borrow().unwrap());
    assert_eq!(window, Size::new(400.0, 300.0));
    assert_eq!(direction, LayoutDirection::Ltr);
    assert_eq!(content, Size::new(80.0, 20.0));
    assert_eq!(anchor.width(), 0.0);
    assert_eq!(anchor.height(), 0.0);
}

#[cfg(any(
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_env = "ohos"
))]
#[test]
fn dialog_is_centered_and_outside_press_dismisses() {
    DISMISSES.with(|n| n.set(0));
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        OverlayHost(Modifier::new().fill_max_size(), move || {
            Dialog(
                bump_dismiss,
                DialogProperties {
                    use_platform_default_width: false,
                    ..DialogProperties::default()
                },
                move || {
                    Box(
                        Modifier::new().size(100.0, 40.0),
                        Alignment::TopStart,
                        || {},
                    );
                },
            );
        });
    });
    layout(root.clone());

    let children = host_children(root.clone());
    assert_eq!(children.len(), 4, "content + dim + scrim + dialog");
    let (x, y, w, h) = node_abs_rect(children.last().unwrap().clone());
    assert_eq!((x, y, w, h), (150.0, 130.0, 100.0, 40.0));

    // 平台对话框自带全窗遮罩（32% 黑），且不参与命中（命中仍落点击拦截层）。
    let dim = children[1].clone();
    let (dx, dy, dw, dh) = node_abs_rect(dim);
    assert_eq!((dx, dy, dw, dh), (0.0, 0.0, 400.0, 300.0));

    let (target, lx, ly) = hit_test(root, 10.0, 10.0).expect("outside dialog hits scrim");
    dispatch_press_down(target.clone(), lx, ly);
    assert!(dispatch_press_up(Some((target, lx, ly)), lx, ly));
    assert_eq!(DISMISSES.with(|n| n.get()), 1);
}

#[cfg(any(
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_env = "ohos"
))]
#[test]
fn dialog_uses_platform_default_width_when_requested() {
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(|| {
        OverlayHost(Modifier::new().fill_max_size(), || {
            Dialog(bump_dismiss, DialogProperties::default(), || {
                Box(
                    Modifier::new().size(100.0, 40.0),
                    Alignment::TopStart,
                    || {},
                );
            });
        });
    });
    layout(root.clone());

    let children = host_children(root);
    let (x, y, w, h) = node_abs_rect(children.last().unwrap().clone());
    assert_eq!((x, y, w, h), (0.0, 130.0, 400.0, 40.0));
}

#[test]
fn focusable_popup_traps_and_restores_focus() {
    BASE_FOCUS.with(|id| id.set(None));
    let open = mutable_state_of(true);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        OverlayHost(Modifier::new().fill_max_size(), move || {
            Box(
                Modifier::new().size(400.0, 300.0),
                Alignment::TopStart,
                move || {
                    BASE_FOCUS.with(|id| {
                        let base =
                            compose::layout::focusable(Modifier::new(), || {}, |_| {}, || {});
                        id.set(Some(base));
                        set_focus(base);
                    });
                    if open.get() {
                        PopupWithPosition(
                            move || open.set(false),
                            PopupProperties {
                                focusable: true,
                                ..PopupProperties::default()
                            },
                            CenterPopupPosition,
                            move || {
                                Box(
                                    Modifier::new().size(100.0, 40.0),
                                    Alignment::TopStart,
                                    || {},
                                );
                            },
                        );
                    }
                },
            );
        });
    });
    layout(root);
    let base = BASE_FOCUS.with(|id| id.get().unwrap());
    assert!(focused_scope().is_some_and(|scope| scope != base));

    set_focus(base);
    assert_ne!(focused_scope(), Some(base), "焦点不得逃出可聚焦 popup");

    open.set(false);
    Recomposer::recompose_pending();
    assert_eq!(focused_scope(), Some(base));
}

#[test]
fn outside_press_restores_focus_after_click_clears_it() {
    BASE_FOCUS.with(|id| id.set(None));
    let open = mutable_state_of(true);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        OverlayHost(Modifier::new().fill_max_size(), move || {
            Box(
                Modifier::new().size(400.0, 300.0),
                Alignment::TopStart,
                move || {
                    BASE_FOCUS.with(|id| {
                        let base =
                            compose::layout::focusable(Modifier::new(), || {}, |_| {}, || {});
                        id.set(Some(base));
                        set_focus(base);
                    });
                    if open.get() {
                        PopupWithPosition(
                            move || open.set(false),
                            PopupProperties {
                                focusable: true,
                                ..PopupProperties::default()
                            },
                            CenterPopupPosition,
                            move || {
                                Box(
                                    Modifier::new().size(100.0, 40.0),
                                    Alignment::TopStart,
                                    || {},
                                );
                            },
                        );
                    }
                },
            );
        });
    });
    layout(root.clone());
    let base = BASE_FOCUS.with(|id| id.get().unwrap());

    let (target, lx, ly) = hit_test(root, 10.0, 10.0).expect("outside popup hits scrim");
    dispatch_press_down(target.clone(), lx, ly);
    assert!(dispatch_press_up(Some((target, lx, ly)), lx, ly));
    assert_eq!(focused_scope(), None, "scrim 点击先清除页面焦点");
    Recomposer::recompose_pending();
    assert_eq!(focused_scope(), Some(base), "关闭后仍恢复原焦点");
}

#[test]
fn closing_popup_clears_focus_when_previous_scope_was_disposed() {
    BASE_FOCUS.with(|id| id.set(None));
    let base_open = mutable_state_of(true);
    let popup_open = mutable_state_of(true);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        OverlayHost(Modifier::new().fill_max_size(), move || {
            Box(
                Modifier::new().size(400.0, 300.0),
                Alignment::TopStart,
                move || {
                    if base_open.get() {
                        BASE_FOCUS.with(|id| {
                            let base =
                                compose::layout::focusable(Modifier::new(), || {}, |_| {}, || {});
                            id.set(Some(base));
                            set_focus(base);
                        });
                    }
                    if popup_open.get() {
                        PopupWithPosition(
                            move || popup_open.set(false),
                            PopupProperties {
                                focusable: true,
                                dismiss_on_click_outside: false,
                                ..PopupProperties::default()
                            },
                            CenterPopupPosition,
                            move || {},
                        );
                    }
                },
            );
        });
    });
    layout(root);
    assert!(focused_scope().is_some());

    base_open.set(false);
    Recomposer::recompose_pending();
    popup_open.set(false);
    Recomposer::recompose_pending();
    assert_eq!(focused_scope(), None, "不得保留已销毁的焦点作用域");
}

#[test]
fn back_dismisses_top_popup_by_host_zorder_not_key_order() {
    BASE_FOCUS.with(|id| id.set(None));
    let a_open = mutable_state_of(false);
    let b_open = mutable_state_of(true);
    let dismissed = Rc::new(Cell::new(0u8));
    let dismissed_outer = dismissed.clone();
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        let dismissed_outer = dismissed_outer.clone();
        Box(
            Modifier::new().size(400.0, 300.0),
            Alignment::TopStart,
            move || {
                BASE_FOCUS.with(|id| {
                    let base = compose::layout::focusable(Modifier::new(), || {}, |_| {}, || {});
                    id.set(Some(base));
                    set_focus(base);
                });
                let dismissed_a = dismissed_outer.clone();
                OverlayHost(Modifier::new().fill_max_size(), move || {
                    if a_open.get() {
                        let dismissed_a = dismissed_a.clone();
                        PopupWithPosition(
                            move || {
                                dismissed_a.set(1);
                                a_open.set(false);
                            },
                            PopupProperties {
                                focusable: true,
                                dismiss_on_click_outside: false,
                                ..PopupProperties::default()
                            },
                            CenterPopupPosition,
                            move || {},
                        );
                    }
                });
                let dismissed_b = dismissed_outer.clone();
                OverlayHost(Modifier::new().fill_max_size(), move || {
                    if b_open.get() {
                        let dismissed_b = dismissed_b.clone();
                        PopupWithPosition(
                            move || {
                                dismissed_b.set(2);
                                b_open.set(false);
                            },
                            PopupProperties {
                                focusable: true,
                                dismiss_on_click_outside: false,
                                ..PopupProperties::default()
                            },
                            CenterPopupPosition,
                            move || {},
                        );
                    }
                });
            },
        );
    });
    layout(root.clone());
    let base = BASE_FOCUS.with(|id| id.get().unwrap());
    assert!(focused_scope().is_some_and(|scope| scope != base));

    a_open.set(true);
    Recomposer::recompose_pending();
    layout(root.clone());
    assert!(dispatch_back());
    assert_eq!(dismissed.get(), 2, "后创建的 Host 在视觉上层");
    assert!(a_open.get());
    assert!(!b_open.get());
    Recomposer::recompose_pending();
    layout(root.clone());
    let lower_focus = focused_scope().expect("lower host popup becomes the focus trap");
    assert!(lower_focus != base);
    set_focus(base);
    assert_eq!(focused_scope(), Some(lower_focus));

    assert!(dispatch_back());
    assert_eq!(dismissed.get(), 1);
    Recomposer::recompose_pending();
    layout(root);
    assert_eq!(focused_scope(), Some(base));
}

#[test]
fn back_dismisses_only_top_popup_and_restores_focus() {
    DISMISSES.with(|n| n.set(0));
    BASE_FOCUS.with(|id| id.set(None));
    let lower_open = mutable_state_of(true);
    let upper_open = mutable_state_of(false);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        OverlayHost(Modifier::new().fill_max_size(), move || {
            Box(
                Modifier::new().size(400.0, 300.0),
                Alignment::TopStart,
                move || {
                    BASE_FOCUS.with(|id| {
                        let base =
                            compose::layout::focusable(Modifier::new(), || {}, |_| {}, || {});
                        id.set(Some(base));
                        set_focus(base);
                    });
                    if lower_open.get() {
                        PopupWithPosition(
                            move || {
                                bump_dismiss();
                                lower_open.set(false);
                            },
                            PopupProperties {
                                focusable: true,
                                ..PopupProperties::default()
                            },
                            CenterPopupPosition,
                            move || {},
                        );
                    }
                    if upper_open.get() {
                        PopupWithPosition(
                            move || {
                                bump_dismiss();
                                upper_open.set(false);
                            },
                            PopupProperties {
                                focusable: true,
                                ..PopupProperties::default()
                            },
                            CenterPopupPosition,
                            move || {},
                        );
                    }
                },
            );
        });
    });
    layout(root.clone());
    let base = BASE_FOCUS.with(|id| id.get().unwrap());
    let lower_focus = focused_scope().expect("lower popup owns initial focus");
    assert!(lower_focus != base);

    upper_open.set(true);
    Recomposer::recompose_pending();
    layout(root.clone());
    assert!(dispatch_back());
    assert_eq!(DISMISSES.with(|n| n.get()), 1);
    Recomposer::recompose_pending();
    layout(root.clone());
    assert_eq!(focused_scope(), Some(lower_focus));

    assert!(dispatch_back());
    assert_eq!(DISMISSES.with(|n| n.get()), 2);
    Recomposer::recompose_pending();
    layout(root);
    assert_eq!(focused_scope(), Some(base));
    assert!(!dispatch_back());
}
