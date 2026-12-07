//! Semantics 回归：语义树构建、显式/派生属性、合并规则、查询/命中/动作/焦点/JSON 导出。

use std::cell::Cell;
use std::rc::Rc;

use compose::foundation::Constraints;
use compose::layout::{
    Alignment, Modifier, Policy, ScrollInfo, add_node, create_root_node, perform_layout,
    scroll_metrics, with_content_scope,
};
use compose::runtime::{Composition, mutable_state_of, with_runtime};
use compose::semantics::{
    CHECKED, CONTENT_DESCRIPTION, ROLE, Role, SemanticsAction, TEXT, build_tree, with_tree,
    with_tree_mut,
};

fn boot(content: impl Fn() + 'static) -> compose::layout::NodeRef {
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(content);
    perform_layout(root.clone(), Constraints::tight(300.0, 300.0));
    let _ = build_tree(root.clone());
    root
}

#[test]
fn explicit_semantics_are_queryable() {
    boot(|| {
        let id = add_node(
            Policy::Leaf,
            Modifier::new()
                .size(40.0, 40.0)
                .content_description("Save button")
                .test_tag("save-btn")
                .role(Role::Button),
        );
        with_content_scope(id.clone(), || {});
    });
    with_tree(|tree| {
        let id = tree.find_by_test_tag("save-btn").expect("test_tag 可查");
        let n = tree.get(id.clone()).unwrap();
        assert_eq!(
            n.config.get(CONTENT_DESCRIPTION).as_deref(),
            Some("Save button")
        );
        assert_eq!(n.config.get(ROLE), Some(Role::Button));
        assert_eq!(n.label().as_deref(), Some("Save button"));
    });
}

#[test]
fn clickable_derives_button_role_and_click_action() {
    let clicked = Rc::new(Cell::new(0));
    let c = clicked.clone();
    boot(move || {
        let id = add_node(
            Policy::Leaf,
            Modifier::new().size(40.0, 40.0).test_tag("clickable"),
        );
        let c = c.clone();
        with_runtime(|rt| {
            id.clone().borrow_mut().on_click = Some(Box::new(move || c.set(c.get() + 1)))
        });
        with_content_scope(id.clone(), || {});
    });
    with_tree(|tree| {
        let id = tree.find_by_test_tag("clickable").expect("clickable 节点");
        let n = tree.get(id.clone()).expect("语义节点");
        assert_eq!(n.config.get(ROLE), Some(Role::Button));
        assert!(n.config.actions().contains(&SemanticsAction::Click));
    });
}

#[test]
fn long_click_action_is_derived_and_routed_to_handler() {
    let long_clicked = Rc::new(Cell::new(0));
    let c = long_clicked.clone();
    boot(move || {
        let id = add_node(
            Policy::Leaf,
            Modifier::new().size(40.0, 40.0).test_tag("long-clickable"),
        );
        let c = c.clone();
        let id_cap = id.clone();
        with_runtime(move |rt| {
            id_cap.clone().clone().borrow_mut().on_long_click = Some(Box::new(move || c.set(c.get() + 1)));
        });
        with_content_scope(id.clone(), || {});
    });
    with_tree(|tree| {
        let id = tree.find_by_test_tag("long-clickable").expect("长按节点");
        assert!(
            tree.get(id.clone())
                .unwrap()
                .config
                .actions()
                .contains(&SemanticsAction::LongClick)
        );
        tree.perform(id, SemanticsAction::LongClick).unwrap();
    });
    assert_eq!(long_clicked.get(), 1);
}

#[test]
fn text_from_draw_is_attached_to_semantics() {
    boot(|| {
        let id = add_node(
            Policy::Leaf,
            Modifier::new().size(100.0, 30.0).test_tag("text-node"),
        );
        with_runtime(|rt| {
            id.clone().borrow_mut().draw = Some(Box::new(|b, x, y, _, _| {
                b.draw_text(
                    x,
                    y,
                    "Hello Semantics",
                    &compose::layout::TextStyle::new(),
                    0.0,
                );
            }));
        });
        with_content_scope(id.clone(), || {});
    });
    with_tree(|tree| {
        let id = tree.find_by_test_tag("text-node").expect("text 节点");
        let n = tree.get(id.clone()).unwrap();
        assert_eq!(n.config.get(TEXT).as_deref(), Some("Hello Semantics"));
    });
}

#[test]
fn merge_descendants_combines_text_and_hides_children() {
    boot(|| {
        let parent = add_node(
            Policy::Box(Alignment::TopStart),
            Modifier::new().merge_descendants().test_tag("merged"),
        );
        with_content_scope(parent, || {
            for label in ["Hello", "World"] {
                let child = add_node(Policy::Leaf, Modifier::new().size(40.0, 20.0));
                let l = label.to_string();
                with_runtime(|rt| {
                    child.clone().borrow_mut().draw = Some(Box::new(move |b, x, y, _, _| {
                        b.draw_text(x, y, &l, &compose::layout::TextStyle::new(), 0.0);
                    }));
                });
                with_content_scope(child.clone(), || {});
            }
        });
    });
    with_tree(|tree| {
        let id = tree.find_by_test_tag("merged").expect("merged 节点");
        let root = tree.get(id.clone()).unwrap();
        let text = root.config.get(TEXT).unwrap_or_default();
        assert!(
            text.contains("Hello") && text.contains("World"),
            "应合并后代文本: {text}"
        );
        assert!(root.children.is_empty(), "合并后后代不单独暴露");
    });
}

#[test]
fn merge_descendants_includes_nested_text() {
    boot(|| {
        let parent = add_node(
            Policy::Box(Alignment::TopStart),
            Modifier::new()
                .merge_descendants()
                .test_tag("merged-parent"),
        );
        with_content_scope(parent, || {
            let child = add_node(Policy::Box(Alignment::TopStart), Modifier::new());
            with_content_scope(child, || {
                let grandchild = add_node(Policy::Leaf, Modifier::new().size(80.0, 20.0));
                with_runtime(|rt| {
                    grandchild.clone().borrow_mut().draw = Some(Box::new(|b, x, y, _, _| {
                        b.draw_text(x, y, "Nested text", &compose::layout::TextStyle::new(), 0.0);
                    }));
                });
                with_content_scope(grandchild, || {});
            });
        });
    });
    with_tree(|tree| {
        let id = tree.find_by_test_tag("merged-parent").unwrap();
        let node = tree.get(id.clone()).unwrap();
        assert_eq!(node.config.get(TEXT).as_deref(), Some("Nested text"));
        assert!(node.children.is_empty());
    });
}

#[test]
fn merge_descendants_combines_properties_and_routes_actions_to_child() {
    let clicked = Rc::new(Cell::new(0));
    let c = clicked.clone();
    boot(move || {
        let parent = add_node(
            Policy::Box(Alignment::TopStart),
            Modifier::new()
                .merge_descendants()
                .test_tag("merged-action")
                .content_description("parent"),
        );
        let c = c.clone();
        with_content_scope(parent, move || {
            let child = add_node(
                Policy::Leaf,
                Modifier::new().size(40.0, 20.0).semantics(|config| {
                    config.set(CHECKED, true);
                }),
            );
            let c = c.clone();
            let child_cap = child.clone();
            with_runtime(move |rt| {
                child_cap.clone().clone().borrow_mut().on_click = Some(Box::new(move || c.set(c.get() + 1)));
            });
            with_content_scope(child.clone(), || {});
        });
    });
    with_tree(|tree| {
        let id = tree.find_by_test_tag("merged-action").unwrap();
        assert_eq!(tree.get(id.clone()).unwrap().config.get(CHECKED), Some(true));
        assert!(
            tree.get(id.clone())
                .unwrap()
                .config
                .actions()
                .contains(&SemanticsAction::Click)
        );
        tree.perform(id, SemanticsAction::Click).unwrap();
    });
    assert_eq!(clicked.get(), 1);
}

#[test]
fn clear_and_set_semantics_cuts_subtree() {
    boot(|| {
        let parent = add_node(
            Policy::Box(Alignment::TopStart),
            Modifier::new()
                .test_tag("card")
                .clear_and_set_semantics(|c| {
                    c.set(CONTENT_DESCRIPTION, "Card".to_string());
                    c.set(CHECKED, true);
                }),
        );
        with_content_scope(parent, || {
            let child = add_node(
                Policy::Leaf,
                Modifier::new().size(40.0, 20.0).test_tag("hidden-child"),
            );
            with_content_scope(child.clone(), || {});
        });
    });
    with_tree(|tree| {
        assert!(
            tree.find_by_test_tag("hidden-child").is_none(),
            "后代语义应被清除"
        );
        let id = tree.find_by_test_tag("card").expect("card 节点");
        let root = tree.get(id.clone()).unwrap();
        assert_eq!(root.config.get(CHECKED), Some(true));
    });
}

#[test]
fn semantic_focus_and_hit_test_work() {
    boot(|| {
        for i in 0..3 {
            let id = add_node(
                Policy::Leaf,
                Modifier::new()
                    .size(30.0, 30.0)
                    .test_tag(format!("item-{i}")),
            );
            with_runtime(|rt| id.clone().borrow_mut().on_click = Some(Box::new(|| {})));
            with_content_scope(id.clone(), || {});
        }
    });
    compose::semantics::with_tree_mut(|tree| {
        let order = tree.linear_order();
        assert_eq!(order.len(), 3, "可交互节点应按 DFS 进入焦点顺序");
        let first = tree.focus_next().expect("首个焦点");
        assert_eq!(first, order[0]);
        let second = tree.focus_next().expect("下一个焦点");
        assert_eq!(second, order[1]);
        let hit = tree.hit_test(10.0, 10.0).expect("坐标命中");
        assert!(tree.get(hit).is_some());
    });
}

#[test]
fn hit_test_uses_visual_zorder_and_performs_topmost_action() {
    let bottom_hits = Rc::new(Cell::new(0));
    let top_hits = Rc::new(Cell::new(0));
    let bottom = bottom_hits.clone();
    let top = top_hits.clone();
    boot(move || {
        let parent = add_node(
            Policy::Box(Alignment::TopStart),
            Modifier::new().size(100.0, 100.0),
        );
        let pairs = [("bottom", bottom.clone()), ("top", top.clone())];
        with_content_scope(parent, move || {
            for &(tag, ref hits) in &pairs {
                let id = add_node(
                    Policy::Leaf,
                    Modifier::new().size(100.0, 100.0).test_tag(tag),
                );
                let hits = hits.clone();
                let id_cap = id.clone();
                with_runtime(move |rt| {
                    id_cap.clone().clone().borrow_mut().on_click = Some(Box::new(move || {
                        hits.set(hits.get() + 1);
                    }));
                });
                with_content_scope(id.clone(), || {});
            }
        });
    });

    compose::semantics::with_tree(|tree| {
        let hit = tree.hit_test(10.0, 10.0).expect("重叠区域应命中");
        assert_eq!(
            tree.get(hit)
                .unwrap()
                .config
                .get(compose::semantics::TEST_TAG)
                .as_deref(),
            Some("top"),
            "后绘制的语义节点应先命中"
        );
        tree.perform(hit, SemanticsAction::Click).unwrap();
    });
    assert_eq!(top_hits.get(), 1);
    assert_eq!(bottom_hits.get(), 0);
}

#[test]
fn no_hit_subtree_is_skipped_by_semantic_hit_test_but_keeps_actions() {
    let bottom_hits = Rc::new(Cell::new(0));
    let decorative_hits = Rc::new(Cell::new(0));
    let bottom = bottom_hits.clone();
    let decorative = decorative_hits.clone();
    boot(move || {
        let parent = add_node(
            Policy::Box(Alignment::TopStart),
            Modifier::new().size(100.0, 100.0),
        );
        let bottom = bottom.clone();
        with_content_scope(parent, move || {
            let id = add_node(
                Policy::Leaf,
                Modifier::new().size(100.0, 100.0).test_tag("bottom"),
            );
            let bottom = bottom.clone();
            let id_cap = id.clone();
            with_runtime(move |rt| {
                id_cap.clone().clone().borrow_mut().on_click =
                    Some(Box::new(move || bottom.set(bottom.get() + 1)));
            });
            with_content_scope(id.clone(), || {});
        });
        let decorative = decorative.clone();
        let overlay = add_node(
            Policy::Box(Alignment::TopStart),
            Modifier::new().size(100.0, 100.0).no_hit(),
        );
        with_content_scope(overlay, move || {
            let id = add_node(
                Policy::Leaf,
                Modifier::new().size(100.0, 100.0).test_tag("decorative"),
            );
            let decorative = decorative.clone();
            let value = id.clone();
            with_runtime(move |rt| {
                value.clone().borrow_mut().on_click =
                    Some(Box::new(move || decorative.set(decorative.get() + 1)));
            });
            with_content_scope(id.clone(), || {});
        });
    });

    with_tree(|tree| {
        let hit = tree.hit_test(10.0, 10.0).expect("命中下方节点");
        assert_eq!(
            tree.get(hit)
                .unwrap()
                .config
                .get(compose::semantics::TEST_TAG)
                .as_deref(),
            Some("bottom")
        );
        let decorative = tree.find_by_test_tag("decorative").expect("装饰子树仍可见");
        tree.perform(decorative, SemanticsAction::Click).unwrap();
    });
    assert_eq!(bottom_hits.get(), 0);
    assert_eq!(decorative_hits.get(), 1);
}

#[test]
fn focus_next_on_empty_tree_is_safe() {
    boot(|| {});
    with_tree_mut(|tree| {
        tree.set_focus(compose::semantics::SemanticsNodeId(99));
        assert!(tree.focus_next().is_none());
        assert!(tree.focused().is_none());
    });
}

#[test]
fn semantic_focus_action_syncs_runtime_and_survives_tree_rebuild() {
    let root = boot(|| {
        compose::layout::focusable(
            Modifier::new().size(80.0, 40.0).test_tag("keyboard-focus"),
            || {},
            |_| {},
            || {},
        );
    });
    with_tree(|tree| {
        let id = tree.find_by_test_tag("keyboard-focus").unwrap();
        assert!(
            tree.get(id.clone())
                .unwrap()
                .config
                .actions()
                .contains(&SemanticsAction::Focus)
        );
        tree.perform(id, SemanticsAction::Focus).unwrap();
        assert_eq!(tree.focused(), Some(id.clone()));
    });
    assert!(compose::runtime::focused_scope().is_some());

    let _ = build_tree(root);
    with_tree(|tree| {
        let id = tree.find_by_test_tag("keyboard-focus").unwrap();
        assert_eq!(tree.focused(), Some(id.clone()));
    });
    assert!(compose::layout::dispatch_key(
        compose::runtime::NavKey::Down
    ));
}

#[test]
fn semantic_click_reports_failed_dispatch() {
    boot(|| {
        let id = add_node(
            Policy::Leaf,
            Modifier::new()
                .size(40.0, 40.0)
                .test_tag("missing-handler")
                .semantics(|config| {
                    config.add_action(SemanticsAction::Click);
                }),
        );
        with_content_scope(id.clone(), || {});
    });
    with_tree(|tree| {
        let id = tree.find_by_test_tag("missing-handler").unwrap();
        assert_eq!(
            tree.perform(id, SemanticsAction::Click),
            Err(compose::semantics::SemanticsError::ActionFailed),
        );
    });
}

#[test]
fn semantic_scroll_action_updates_real_scroll_offset() {
    let root = boot(|| {
        let id = add_node(
            Policy::Box(Alignment::TopStart),
            Modifier::new().size(100.0, 100.0).test_tag("scroll"),
        );
        with_runtime(|rt| {
            id.clone().borrow_mut().scroll = Some(ScrollInfo {
                vertical: true,
                offset: 0.0,
                content_size: 0.0,
                sticky: None,
            });
        });
        with_content_scope(id.clone(), || {});
    });
    let _ = build_tree(root.clone());
    let source = with_tree(|tree| {
        let id = tree.find_by_test_tag("scroll").unwrap();
        tree.get(id.clone()).unwrap().source.clone().unwrap()
    });
    with_runtime(|rt| {
        source.clone().borrow_mut()
            .scroll
            .as_mut()
            .unwrap()
            .content_size = 300.0
    });
    let _ = build_tree(root.clone());
    with_tree(|tree| {
        let id = tree.find_by_test_tag("scroll").unwrap();
        tree.perform_scroll(id, 50.0).unwrap();
    });
    assert_eq!(scroll_metrics(source.clone()), Some((50.0, 300.0, 100.0)));

    let _ = build_tree(root);
    with_tree(|tree| {
        let id = tree.find_by_test_tag("scroll").unwrap();
        tree.perform(id, SemanticsAction::Scroll).unwrap();
    });
    assert_eq!(scroll_metrics(source).unwrap().0, 130.0);
}

#[test]
fn semantic_set_text_action_updates_bound_state() {
    let value = mutable_state_of("before".to_string());
    boot(move || {
        let id = add_node(
            Policy::Leaf,
            Modifier::new().size(100.0, 30.0).test_tag("editor"),
        );
        with_runtime(|rt| id.clone().borrow_mut().text_value = Some(value));
        with_content_scope(id.clone(), || {});
    });
    with_tree(|tree| {
        let id = tree.find_by_test_tag("editor").unwrap();
        assert_eq!(
            tree.perform(id, SemanticsAction::SetText),
            Err(compose::semantics::SemanticsError::MissingActionArgument),
        );
        tree.perform_set_text(id, "after").unwrap();
    });
    assert_eq!(value.read_clone(), "after");
}

#[test]
fn json_snapshot_contains_semantic_properties() {
    boot(|| {
        let id = add_node(
            Policy::Leaf,
            Modifier::new()
                .size(40.0, 40.0)
                .content_description("Icon")
                .role(Role::Image),
        );
        with_content_scope(id.clone(), || {});
    });
    let json = with_tree(|t| t.to_json());
    assert!(
        json.contains("\"content_description\":\""),
        "JSON 应含语义属性: {json}"
    );
    assert!(json.contains("Icon"), "JSON 应含标签值");
    assert!(json.contains("\"role\":\"image\""), "JSON 应含角色: {json}");
}
