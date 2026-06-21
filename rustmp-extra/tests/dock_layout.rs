//! `dock_layout.rs` 窗口列表持久化模型 / `dl1` 序列化 / 声明式 DSL 测试。
//!
//! 本文件的模型操作（`DockModel`/`FloatingPanel`/DSL）均为纯值变换，
//! 不创建 `MutableState`，因此无需 `ComposeContext`。

use rustmp_extra::{
    dock_layout, parse_dock_layout_text, serialize_dock_layout, DockLayout, DockModel, DockNode,
    DockRegion, DockWindow, FloatingPanel, MaximizedState, SplitOrientation, WindowBounds,
    WindowKind, WINDOW_MAIN,
};

#[test]
fn dl1_roundtrip_preserves_windows() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    let main_tree = DockNode::split(&ids, 
        SplitOrientation::Vertical,
        0.5,
        DockNode::leaf(&ids, 1),
        DockNode::leaf(&ids, 2),
    );
    let saved_tree = DockNode::tabs(&ids, &[1, 2]);
    let layout = DockLayout {
        windows: vec![
            DockWindow {
                id: WINDOW_MAIN,
                kind: WindowKind::Main,
                root: Some(main_tree),
                maximized: Some(MaximizedState { dockable_id: 1, saved_root: Some(saved_tree) }),
                bounds: None,
            },
            DockWindow {
                id: 1,
                kind: WindowKind::Floating,
                root: Some(DockNode::tabs(&ids, &[3])),
                maximized: None,
                bounds: Some(WindowBounds { x: 10.0, y: 20.0, width: 300.0, height: 200.0 }),
            },
        ],
    };
    assert!(layout.isValid());
    let text = serialize_dock_layout(&layout);
    assert!(text.starts_with("dl1\n"));
    let back = parse_dock_layout_text(&text, &ids).unwrap();
    assert!(back.isValid());
    // 节点 id 忽略、f32 经 Display 最短表示往返精确。
    assert_eq!(back, layout);
    assert_eq!(back.windowOf(3), Some(1));
    assert_eq!(back.windowOf(1), Some(WINDOW_MAIN));

    // 空布局往返 + 非法文本。
    let empty = DockLayout::empty();
    assert!(empty.isValid());
    assert_eq!(parse_dock_layout_text(&serialize_dock_layout(&empty), &ids).unwrap(), empty);
    assert!(parse_dock_layout_text("bogus", &ids).is_none());
    assert!(parse_dock_layout_text("dl1\nw=0;X;-;-;-;-", &ids).is_none());
}

#[test]
fn dl1_invariants_are_checked() {
    let _ids = rustmp_extra::NodeIdGenerator::new();
    // windows[0] 必须是主窗口。
    let bad = DockLayout {
        windows: vec![DockWindow {
            id: WINDOW_MAIN,
            kind: WindowKind::Floating,
            root: None,
            maximized: None,
            bounds: None,
        }],
    };
    assert!(!bad.isValid());
    // 窗口 id 重复。
    let dup = DockLayout {
        windows: vec![
            DockWindow {
                id: WINDOW_MAIN,
                kind: WindowKind::Main,
                root: None,
                maximized: None,
                bounds: None,
            },
            DockWindow {
                id: WINDOW_MAIN,
                kind: WindowKind::Floating,
                root: None,
                maximized: None,
                bounds: None,
            },
        ],
    };
    assert!(!dup.isValid());
    // 空窗口列表非法。
    assert!(!DockLayout { windows: Vec::new() }.isValid());
}

#[test]
fn from_model_and_apply_to_roundtrip() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    // 主窗 H 分割 + 一个浮动组 + 最大化状态。
    let mut m = DockModel::new(DockNode::split(&ids, 
        SplitOrientation::Horizontal,
        0.7,
        DockNode::leaf(&ids, 1),
        DockNode::leaf(&ids, 2),
    ));
    m.floating
        .push(FloatingPanel::from_items(&ids, 1, vec![3], 3, 5.0, 6.0, 400.0, 300.0, None));
    m.maximized = Some(2);
    m.saved_before_maximize = Some(DockNode::tabs(&ids, &[1, 2]));

    let layout = DockLayout::fromModel(&m);
    assert!(layout.isValid());
    assert_eq!(layout.windows.len(), 2);
    assert_eq!(layout.mainWindow().kind, WindowKind::Main);
    assert_eq!(
        layout.mainWindow().maximized.as_ref().unwrap().dockable_id,
        2
    );
    let fw = layout.window(1).unwrap();
    assert_eq!(fw.kind, WindowKind::Floating);
    assert_eq!(
        fw.bounds.unwrap(),
        WindowBounds { x: 5.0, y: 6.0, width: 400.0, height: 300.0 }
    );
    assert_eq!(layout.windowOf(3), Some(1));
    assert_eq!(layout.windowOf(1), Some(WINDOW_MAIN));
    assert_eq!(layout.windowOf(9), None);

    // applyTo 写回：主窗树 / 最大化 / 浮动组全部还原。
    let mut m2 = DockModel::empty();
    layout.applyTo(&mut m2);
    assert_eq!(m2.root, m.root);
    assert_eq!(m2.maximized, m.maximized);
    assert_eq!(m2.saved_before_maximize, m.saved_before_maximize);
    assert_eq!(m2.floating.len(), 1);
    assert_eq!(m2.floating[0].id, 1);
    assert_eq!((m2.floating[0].x, m2.floating[0].y), (5.0, 6.0));
    assert_eq!(m2.floating[0].root.collect_ids(), vec![3]);
    // 再投影回窗口列表 → 与第一次投影相等（投影是幂等的窗口视图）。
    assert_eq!(DockLayout::fromModel(&m2), layout);
}

#[test]
fn dsl_builds_model_and_layout() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    let (explorer, output, props, terminal, floating_panel) = (1u64, 2, 3, 4, 5);
    let spec = dock_layout(&ids, |l| {
        l.main(|m| {
            m.row(0.25, |c| c.dock(explorer));
            m.col(0.7, |c| {
                c.dock(terminal);
                c.tabs(&[output, props]);
            });
        });
        l.floatingWindow(
            WindowBounds { x: 80.0, y: 80.0, width: 320.0, height: 240.0 },
            |f| f.dock(floating_panel),
        );
    });

    let model = spec.toModel();
    // 主窗：H(0.25/0.95, Leaf(explorer), V(0.5, Leaf(terminal), Tabs[output, props]))。
    match model.root.unwrap() {
        DockNode::Split { orientation, proportion, first, second, .. } => {
            assert_eq!(orientation, SplitOrientation::Horizontal);
            assert!((proportion - 0.25 / 0.95).abs() < 1e-3);
            assert_eq!(first.collect_ids(), vec![explorer]);
            match *second {
                DockNode::Split { orientation: o2, proportion: p2, first: f2, second: s2, .. } => {
                    assert_eq!(o2, SplitOrientation::Vertical);
                    assert!((p2 - 0.5).abs() < 1e-3);
                    assert_eq!(f2.collect_ids(), vec![terminal]);
                    assert_eq!(s2.collect_ids(), vec![output, props]);
                }
                _ => panic!("expected vertical split"),
            }
        }
        _ => panic!("expected horizontal split"),
    }
    // 浮动窗口：id 按声明顺序自 1 分配。
    assert_eq!(model.floating.len(), 1);
    assert_eq!(model.floating[0].id, 1);
    assert_eq!((model.floating[0].x, model.floating[0].y), (80.0, 80.0));
    assert_eq!(model.floating[0].root.collect_ids(), vec![floating_panel]);

    // 窗口列表视图。
    let layout = spec.toLayout();
    assert!(layout.isValid());
    assert_eq!(layout.windows.len(), 2);
    assert_eq!(layout.windowOf(floating_panel), Some(1));
}

#[test]
fn dsl_builder_helpers() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    // displaySelected：多面板并成标签组并指定选中项。
    let spec = dock_layout(&ids, |l| l.displaySelected(&[1, 2, 3], 1));
    match spec.main.unwrap() {
        DockNode::Tabs { tabs, selected_index, .. } => {
            assert_eq!(tabs.len(), 3);
            assert_eq!(selected_index, 1);
        }
        _ => panic!("expected tabs"),
    }

    // dockOn：停靠到已有面板的东侧（existing 保持 first，占比 1 - proportion）。
    let spec = dock_layout(&ids, |l| {
        l.dock(1);
        l.dockOn(1, DockRegion::East, 2, 0.3);
    });
    match spec.main.unwrap() {
        DockNode::Split { orientation, proportion, first, second, .. } => {
            assert_eq!(orientation, SplitOrientation::Horizontal);
            assert!((proportion - 0.7).abs() < 1e-3);
            assert_eq!(first.collect_ids(), vec![1]);
            assert_eq!(second.collect_ids(), vec![2]);
        }
        _ => panic!("expected split"),
    }

    // anchorAtRoot：主窗西缘放锚点占位（group 在西 → first 占 proportion）。
    let spec = dock_layout(&ids, |l| {
        l.dock(1);
        l.anchorAtRoot(DockRegion::West, 5, 0.2);
    });
    match spec.main.unwrap() {
        DockNode::Split { orientation, proportion, first, second, .. } => {
            assert_eq!(orientation, SplitOrientation::Horizontal);
            assert!((proportion - 0.2).abs() < 1e-3);
            assert!(matches!(*first, DockNode::Anchor { anchor_id: 5, .. }));
            assert_eq!(second.collect_ids(), vec![1]);
        }
        _ => panic!("expected split"),
    }

    // dockOn 的 lead 不在布局里 → 退化为停靠到主窗首面板。
    let spec = dock_layout(&ids, |l| {
        l.dock(1);
        l.dockOn(9, DockRegion::South, 2, 0.3);
    });
    match spec.main.unwrap() {
        DockNode::Split { orientation, proportion, .. } => {
            assert_eq!(orientation, SplitOrientation::Vertical);
            // South → first = existing 占 1 - 0.3。
            assert!((proportion - 0.7).abs() < 1e-3);
        }
        _ => panic!("expected split"),
    }
}
