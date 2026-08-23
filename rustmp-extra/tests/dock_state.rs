//! `dock_state.rs` 运行时模型 / 状态机 / 持久化测试。
//!
//! 注意：`DockState::new()` 内部创建 `MutableState`，必须在 `ComposeContext::new()`
//! 之后调用（memory e4127783：state id 注册依赖运行时上下文）。

use rustmp::ui::Modifier;
use rustmp::runtime::runtime::ComposeContext;
use rustmp::rustmp_call;
use rustmp_extra::{
    decodeNamedLayouts, dock_split_bounds, DockDragUi, DockState, encodeNamedLayouts, find_group,
    ratio_by_path, serialize_dock_node, split_at_path, DockArea,
    MemoryLayoutStorage, PointerButton, DockCapabilities, DockEdge, DockModel, DockNode,
    DockRegistry, DockRegion as Dir, DockTarget, DockableOptions, DockRect, DockingTheme,
    LayoutStorage, NodeIdGenerator, SplitOrientation, WindowBounds, WINDOW_MAIN,
};
use std::rc::Rc;

/// 注册测试面板，返回 id（确定性递增分配）。
fn panel(state: &DockState, title: &str) -> u64 {
    state.registerPanel(title, DockableOptions::default(), Rc::new(|_: DockRect| {}))
}

/// 注册一个 `CenterOnly`（只并标签）风格的测试面板。
fn panel_center_only(state: &DockState) -> u64 {
    state.registerPanel(
        "CC",
        DockableOptions { docking_style: rustmp_extra::DockingStyle::CenterOnly, ..Default::default() },
        Rc::new(|_: DockRect| {}),
    )
}

/// 注册一个 `limited_to_window` 的测试面板。
fn panel_locked(state: &DockState) -> u64 {
    state.registerPanel(
        "LK",
        DockableOptions { limited_to_window: true, ..Default::default() },
        Rc::new(|_: DockRect| {}),
    )
}

/// 建立 ComposeContext 并注册三个面板（a/b/c），返回状态与 id。
fn setup() -> (rustmp_extra::DockState, [u64; 3]) {
    let _context = ComposeContext::new();
    let state = DockState::new(DockModel::empty());
    let a = panel(&state, "a");
    let b = panel(&state, "b");
    let c = panel(&state, "c");
    state.reset(DockNode::tabs(&state.nodeIds(), &[a]));
    (state, [a, b, c])
}

/// 同 [`setup`]，但允许在 `dock_state` 之前补注册面板（注册表随状态自有）。
fn setup_with(init: impl FnOnce(&DockState)) -> (rustmp_extra::DockState, [u64; 3]) {
    let _context = ComposeContext::new();
    let state = DockState::new(DockModel::empty());
    let a = panel(&state, "a");
    let b = panel(&state, "b");
    let c = panel(&state, "c");
    init(&state);
    state.reset(DockNode::tabs(&state.nodeIds(), &[a]));
    (state, [a, b, c])
}

#[test]
fn dock_close_and_queries() {
    let (state, [a, b, _]) = setup();
    let _ids = state.nodeIds();
    state.dock(b, Some(a), Dir::East, 0.3);
    assert!(state.isDocked(a) && state.isDocked(b));
    assert!(state.isOpen(b) && !state.isFloating(b) && !state.isHidden(b));
    // East 停靠 → 根为水平分割，b 在右。
    match state.model().root.unwrap() {
        DockNode::Split { orientation, .. } => {
            assert_eq!(orientation, rustmp_extra::SplitOrientation::Horizontal);
        }
        _ => panic!("expected split"),
    }
    // 关闭：面板摘除、兄弟提升为根（单成员标签组）。
    state.close(a);
    assert!(!state.isOpen(a));
    assert_eq!(state.model().root.unwrap().collect_ids(), vec![b]);
}

#[test]
fn tabs_switch_reorder_and_close_others() {
    let (state, [a, b, c]) = setup();
    let _ids = state.nodeIds();
    state.dock(b, Some(a), Dir::Center, 0.5); // 并入标签组
    state.dock(c, Some(a), Dir::Center, 0.5);
    assert_eq!(state.groupOf(a), vec![a, b, c]);
    // 组当前选中 = a（默认第一项）。
    assert_eq!(state.model().root.unwrap().active_panel(), Some(a));
    state.switchTab(c);
    assert_eq!(state.model().root.unwrap().active_panel(), Some(c));
    assert_eq!(state.activeDockable(), Some(c));
    // 关闭其他：只关可关闭面板（默认全可关）。
    state.closeOthers(a);
    assert_eq!(state.groupOf(a), vec![a]);
    // dockAsTab：插到组内指定位置。
    state.dockAsTab(b, a, 0);
    let ids = state.groupOf(a);
    assert_eq!(ids, vec![b, a]);
    // reorderTab：insert_index 为移除自身后的插入位置。
    state.reorderTab(b, 2);
    assert_eq!(state.groupOf(a), vec![a, b]);
    // closeAll：全部关闭后根为空。
    state.closeAll(a);
    assert!(state.model().root.is_none());
    assert!(!state.isOpen(a));
}

#[test]
fn split_ratio_updates() {
    let (state, [a, b, _]) = setup();
    let _ids = state.nodeIds();
    state.dock(b, Some(a), Dir::East, 0.3);
    // 根 H(0.7)：first = a 占 0.7。
    let root = state.model().root.unwrap();
    match &root {
        DockNode::Split { proportion, .. } => assert!((*proportion - 0.7).abs() < 1e-3),
        _ => panic!("expected split"),
    }
    state.setSplitRatio(&[], 0.4);
    let root = state.model().root.unwrap();
    match &root {
        DockNode::Split { proportion, .. } => assert!((*proportion - 0.4).abs() < 1e-3),
        _ => panic!("expected split"),
    }
}

#[test]
fn maximize_restore_roundtrip() {
    let (state, [a, b, _]) = setup();
    let _ids = state.nodeIds();
    state.dock(b, Some(a), Dir::East, 0.3);
    let before = state.model().root.clone().unwrap();
    state.maximize(b);
    assert!(state.isMaximized(b));
    match state.model().root.unwrap() {
        DockNode::Tabs { tabs, .. } => assert_eq!(tabs.len(), 1),
        _ => panic!("expected tabs"),
    }
    state.restore();
    assert!(state.model().maximized.is_none());
    // 结构相等（忽略节点 id）。
    assert_eq!(state.model().root.unwrap(), before);
    // toggleMaximize 切换两次回到原状。
    state.toggleMaximize(a);
    assert!(state.isMaximized(a));
    state.toggleMaximize(a);
    assert!(!state.isMaximized(a));
    assert_eq!(state.model().root.unwrap(), before);
}

#[test]
fn hide_to_edge_and_restore_from_edge_whole_tree() {
    let (state, [a, b, _]) = setup();
    let _ids = state.nodeIds();
    state.dock(b, Some(a), Dir::East, 0.3);
    let before = state.model().root.clone().unwrap();
    state.hideToEdge(b, DockEdge::Bottom);
    assert!(state.isHidden(b) && !state.isDocked(b));
    assert_eq!(state.model().hidden.len(), 1);
    // 整树还原：隐藏期间树未动 → 恢复前树恰为「原树减本组」。
    state.restoreFromEdge(b);
    assert!(!state.isHidden(b));
    assert_eq!(state.model().root.unwrap(), before);
}

#[test]
fn restore_from_edge_falls_back_when_layout_changed() {
    let (state, [a, b, c]) = setup();
    let _ids = state.nodeIds();
    state.dock(b, Some(a), Dir::East, 0.3);
    state.hideToEdge(a, DockEdge::Left);
    // 隐藏期间布局发生其它改动：加入 c。
    state.dock(c, Some(b), Dir::Center, 0.5);
    state.restoreFromEdge(a);
    // 整树还原不可用（当前树 ≠ 原树减 a），回退按 saved 兄弟插回；
    // saved.sibling = a 已不在树中 → 落到 first_id（b）中心并组。
    let ids = state.model().root.unwrap().collect_ids();
    // saved.sibling = a 已不在树中 → 回退按首面板中心并入（a 在最前）。
    assert_eq!(ids, vec![a, b, c]);
    assert!(!state.isHidden(a));
}

#[test]
fn toggle_auto_hide_uses_nearest_edge() {
    let (state, [a, b, _]) = setup();
    let _ids = state.nodeIds();
    state.dock(b, Some(a), Dir::East, 0.3);
    // b 在 East → 最近边 Right。
    state.toggleAutoHide(b);
    assert_eq!(state.model().hidden[0].edge, DockEdge::Right);
    // 已隐藏 → toggle 即钉回。
    state.toggleAutoHide(b);
    assert!(!state.isHidden(b));
    assert!(state.isDocked(b));
    // peek 状态。
    state.expandFromEdge(a);
    assert_eq!(state.model().expanded, Some(a));
    state.collapseToEdge();
    assert!(state.model().expanded.is_none());
}

#[test]
fn float_unfloat_and_window_ops() {
    let (state, [a, b, c]) = setup();
    let _ids = state.nodeIds();
    state.dock(b, Some(a), Dir::Center, 0.5);
    state.dock(c, Some(a), Dir::East, 0.3);
    // floatPanel：整组一起浮起。
    state.floatPanel(a);
    assert!(state.isFloating(a) && state.isFloating(b));
    assert_eq!(state.model().floating.len(), 1);
    assert_eq!(state.model().floating[0].items(), vec![a, b]);
    assert!(state.isDocked(c)); // c 留在主窗
    // 浮窗 id 自 1 起，主窗仍是 0。
    assert_eq!(state.windowOf(a), Some(1));
    assert_eq!(state.windowOf(c), Some(WINDOW_MAIN));
    assert_eq!(state.windowIds(), vec![WINDOW_MAIN, 1]);
    // setFloatingRect 钳制最小尺寸。
    state.setFloatingRect(a, 10.0, 20.0, 5.0, 5.0);
    let f = &state.model().floating[0];
    assert_eq!((f.x, f.y), (10.0, 20.0));
    assert!(f.w >= 200.0 && f.h >= 150.0);
    // setWindowBounds 主窗口忽略。
    state.setWindowBounds(
        WINDOW_MAIN,
        WindowBounds { x: 1.0, y: 1.0, width: 1.0, height: 1.0 },
    );
    assert_eq!(state.windowBounds(WINDOW_MAIN), None);
    // unfloatPanel：整组按 saved 回靠。
    state.unfloatPanel(a);
    assert!(state.model().floating.is_empty());
    assert!(state.isDocked(a) && state.isDocked(b));
    assert_eq!(state.model().root.unwrap().collect_ids(), vec![a, b, c]);
    // toggleFloat 切换。
    state.toggleFloat(a);
    assert!(state.isFloating(a));
    state.toggleFloat(a);
    assert!(!state.isFloating(a));
}

#[test]
fn move_to_new_window_and_close_window() {
    let (state, [a, b, _]) = setup();
    let _ids = state.nodeIds();
    state.dock(b, Some(a), Dir::East, 0.3);
    let before = state.model().root.clone().unwrap();
    // moveToNewWindow 带边界 → 新浮动窗口按边界创建。
    state.moveToNewWindow(
        b,
        Some(WindowBounds { x: 40.0, y: 50.0, width: 300.0, height: 200.0 }),
    );
    assert_eq!(state.model().floating.len(), 1);
    let f = &state.model().floating[0];
    assert_eq!((f.x, f.y, f.w, f.h), (40.0, 50.0, 300.0, 200.0));
    // closeWindow：面板按 saved 回到主窗（树未变 → insert_relative 原位）。
    state.closeWindow(1);
    assert!(state.model().floating.is_empty());
    assert!(state.isDocked(b));
    assert_eq!(state.model().root.unwrap().collect_ids(), before.collect_ids());
    // restoreWindow 只取消属于该窗口的最大化。
    state.maximize(b);
    state.restoreWindow(2); // 不存在的窗口：不动
    assert!(state.isMaximized(b));
    state.restoreWindow(WINDOW_MAIN);
    assert!(!state.isMaximized(b));
}

#[test]
fn redock_floating_merges_into_main() {
    let (state, [a, b, c]) = setup();
    let _ids = state.nodeIds();
    state.dock(b, Some(a), Dir::Center, 0.5);
    state.floatPanel(a);
    assert!(state.isFloating(a));
    // 主窗仍留 c：回靠 East 产生整窗分割。
    state.dock(c, None, Dir::Center, 0.5);
    state.redockFloating(1, None, Dir::East, 0.4);
    assert!(state.model().floating.is_empty());
    assert!(state.isDocked(a));
    match state.model().root.unwrap() {
        DockNode::Split { orientation, .. } => {
            assert_eq!(orientation, rustmp_extra::SplitOrientation::Horizontal);
        }
        _ => panic!("expected split"),
    }
}

#[test]
fn can_dock_validates_styles_and_windows() {
    let mut cc = 0u64;
    let mut lk = 0u64;
    let (state, [a, b, _]) = setup_with(|env| {
        cc = panel_center_only(env);
        lk = panel_locked(env);
    });
    let _ids = state.nodeIds();
    state.dock(b, Some(a), Dir::East, 0.3);
    // CenterOnly 面板不允许边区停靠。
    assert!(!state.canDock(cc, DockTarget::root(), Dir::East));
    assert!(state.canDock(cc, DockTarget::root(), Dir::Center));
    // limited_to_window：浮动窗口里的面板不能跨窗停靠到主窗。
    state.dock(lk, Some(a), Dir::Center, 0.5);
    state.floatPanel(lk);
    assert_eq!(state.windowOf(lk), Some(1));
    assert!(!state.canDock(
        lk,
        DockTarget::root(),
        Dir::Center
    ));
    // 回靠后（同窗）允许。
    state.unfloatPanel(lk);
    assert!(state.canDock(lk, DockTarget::root(), Dir::Center));
}

#[test]
fn dock_to_resolves_targets() {
    let mut d = 0u64;
    let mut e = 0u64;
    let (state, [a, b, c]) = setup_with(|env| {
        d = panel(env, "d");
        e = panel(env, "e");
    });
    let _ids = state.nodeIds();
    state.dock(b, Some(a), Dir::East, 0.3);
    // Root 停靠用 KT 默认比例 0.25（新面板在南占 0.25 → first 占 0.75）。
    assert!(state.dockTo(c, DockTarget::root(), Dir::South, None));
    match state.model().root.unwrap() {
        DockNode::Split { orientation, proportion, .. } => {
            assert_eq!(orientation, rustmp_extra::SplitOrientation::Vertical);
            assert!((proportion - 0.75).abs() < 1e-3);
        }
        _ => panic!("expected split"),
    }
    // OnDockable 目标。
    assert!(state.dockTo(d, DockTarget::OnDockable(c), Dir::Center, None));
    assert!(state.groupOf(c).contains(&d));
    // Anchor 目标（无占位无成员）→ 退化窗口根停靠。
    assert!(state.dockTo(e, DockTarget::Anchor(7), Dir::Center, None));
    assert!(state.isDocked(e));
}

#[test]
fn ensure_anchor_is_idempotent() {
    let (state, [_a, _b, _c]) = setup();
    let _ids = state.nodeIds();
    assert!(state.ensureAnchor(5, Dir::West, 0.2));
    // 已存在（占位）→ false。
    assert!(!state.ensureAnchor(5, Dir::West, 0.2));
    let root = state.model().root.unwrap();
    assert!(root.contains_anchor(5));
    // 有成员占用同一锚点也算存在。
    let mut anchored = 0u64;
    let (state, _) = setup_with(|env| {
        anchored = env.registerPanel(
            "anchored",
            DockableOptions { anchor: Some(5), ..Default::default() },
            Rc::new(|_: DockRect| {}),
        );
    });
    let _ = anchored;
    assert!(!state.ensureAnchor(5, Dir::North, 0.2));
}

#[test]
fn node_id_addressed_tab_ops() {
    let (state, [a, b, c]) = setup();
    let _ids = state.nodeIds();
    state.dock(b, Some(a), Dir::Center, 0.5);
    state.dock(c, Some(a), Dir::East, 0.3);
    // 标签组节点 id。
    let tabs_id = find_group(&state.model().root.unwrap(), a).unwrap().id();
    assert!(state.selectTab(tabs_id, 1));
    // active_panel 语义只对标签组节点有效（Split 返回 None），经 find_group 断言。
    assert_eq!(find_group(&state.model().root.unwrap(), a).unwrap().active_panel(), Some(b));
    assert!(state.moveTab(tabs_id, 0, 1));
    assert_eq!(state.model().root.unwrap().collect_ids(), vec![b, a, c]);
    // 分割比例按节点 id。
    let split_id = split_at_path(&state.model().root.unwrap(), &[]).unwrap().id();
    assert!(state.setSplitProportion(split_id, 0.6));
    match state.model().root.unwrap() {
        DockNode::Split { proportion, .. } => assert!((proportion - 0.6).abs() < 1e-3),
        _ => panic!("expected split"),
    }
    assert!(state.resetSplitProportion(split_id));
    match state.model().root.unwrap() {
        DockNode::Split { proportion, .. } => assert!((proportion - 0.5).abs() < 1e-3),
        _ => panic!("expected split"),
    }
    // 越界 / 不存在 → false。
    assert!(!state.selectTab(tabs_id, 99));
    assert!(!state.moveTab(9999, 0, 1));
}

#[test]
fn layout_serialization_prunes_unknown_panels() {
    let (state, [a, b, _]) = setup();
    let ids = state.nodeIds();
    state.dock(b, Some(a), Dir::East, 0.3);
    let text = state.saveLayout();
    // 含未注册面板的存档：prune 剔除未知叶子（部分保留）。
    let bad = serialize_dock_node(&DockNode::tabs(&ids, &[a, 4242]));
    assert!(state.restoreLayout(&bad));
    assert_eq!(state.model().root.unwrap().collect_ids(), vec![a]);
    // 正常存档 → true 且恢复。
    assert!(state.restoreLayout(&text));
    let ids = state.model().root.unwrap().collect_ids();
    assert_eq!(ids, vec![a, b]);
}

#[test]
fn full_state_roundtrip_mdl2() {
    let (state, [a, b, c]) = setup();
    let ids = state.nodeIds();
    state.dock(b, Some(a), Dir::East, 0.3);
    state.dock(c, Some(b), Dir::East, 0.3);
    // c 是独立组：整组浮起；a 的组随后整组隐藏。
    state.floatPanel(c);
    state.hideToEdge(a, DockEdge::Bottom);
    let text = state.saveFullState();
    assert!(text.starts_with("mdl2\n"));
    // 打乱现状后整体恢复。
    state.reset(DockNode::leaf(&ids, a));
    assert!(state.restoreFullState(&text));
    let m = state.model();
    assert_eq!(m.root.unwrap().collect_ids(), vec![b]);
    assert_eq!(m.floating.len(), 1);
    assert_eq!(m.floating[0].items(), vec![c]);
    assert_eq!(m.hidden.len(), 1);
    assert_eq!(m.hidden[0].items, vec![a]);
    assert_eq!(m.hidden[0].edge, DockEdge::Bottom);
    // 未注册面板的完整状态 → decode 后全空 → None。
    let bogus = "mdl2\ntree=T(1,4242)\n";
    assert!(rustmp_extra::DockState::decodeModelWith(bogus, &DockRegistry::new(), &NodeIdGenerator::new(), &mut |id| Some(id)).is_none());
}

#[test]
fn named_layouts_save_restore_prune() {
    let (state, [a, b, _]) = setup();
    let ids = state.nodeIds();
    state.dock(b, Some(a), Dir::East, 0.3);
    let layouts = state.layouts();
    assert!(layouts.save("work"));
    assert!(layouts.contains("work"));
    // 改动布局后恢复快照。
    state.reset(DockNode::leaf(&ids, a));
    assert!(layouts.restore("work"));
    assert_eq!(state.model().root.unwrap().collect_ids(), vec![a, b]);
    // 注销面板后的恢复：stale 被剔除而非失败。
    // 注册表状态化后，未注册的快照 id 一律按 stale 剪枝为空树。
    assert!(layouts.restore("work"));
    assert!(layouts.names().contains(&"work".to_string()));
    assert!(!layouts.remove("missing"));
    assert!(layouts.remove("work"));
    assert!(!layouts.contains("work"));
}

#[test]
fn storage_backends_and_named_layout_encoding() {
    let (state, [a, b, _]) = setup();
    let ids = state.nodeIds();
    state.dock(b, Some(a), Dir::East, 0.3);
    let layouts = state.layouts();
    layouts.save("one");
    layouts.save("two");
    // dln1 往返：正文含换行（mdl2 多行）。
    let mut map = std::collections::HashMap::new();
    map.insert("one".to_string(), state.saveFullState());
    map.insert("two".to_string(), "mdl2\ntree=T(1,2)\n".to_string());
    let encoded = encodeNamedLayouts(&map);
    let decoded = decodeNamedLayouts(&encoded).unwrap();
    assert_eq!(decoded.len(), 2);
    assert_eq!(decoded["two"], "mdl2\ntree=T(1,2)\n");
    assert!(decodeNamedLayouts("bogus").is_none());
    // Memory 存储往返（实例自有）。
    let mem = MemoryLayoutStorage::default();
    mem.clear();
    state.saveLayoutTo(&mem, "session");
    assert!(mem.load_layout("session").is_some());
    state.reset(DockNode::leaf(&ids, a));
    assert!(state.restoreLayoutFrom(&mem, "session"));
    assert_eq!(state.model().root.unwrap().collect_ids(), vec![a, b]);
    // 命名布局集合经存储往返。
    state.saveNamedLayoutsTo(&mem, "group");
    state.restoreNamedLayoutsFrom(&mem, "group");
    assert_eq!(state.layouts().names(), vec!["one", "two"]);
    assert!(state.restoreLayoutFrom(&mem, "no-such-key") == false);
    mem.clear();
}

#[test]
fn capabilities_and_active_dockable() {
    let (state, [a, b, _]) = setup();
    let _ids = state.nodeIds();
    state.dock(b, Some(a), Dir::East, 0.3);
    let cap = state.capabilities(a);
    assert_eq!(cap, DockCapabilities::all());
    // 未注册面板 → 全禁。
    assert_eq!(state.capabilities(4242), DockCapabilities::none());
    // active 默认 seed 到根第一项；关闭后回落。
    assert_eq!(state.activeDockable(), Some(a));
    state.setActiveDockable(b);
    assert_eq!(state.activeDockable(), Some(b));
    state.close(b);
    assert_eq!(state.activeDockable(), Some(a));
}

#[test]
fn show_and_hide_semantics() {
    let (state, [a, b, _]) = setup();
    let _ids = state.nodeIds();
    state.dock(b, Some(a), Dir::Center, 0.5);
    // hide → undock；show → 重新插入主窗。
    state.hide(b);
    assert!(!state.isOpen(b));
    state.show(b);
    assert!(state.isDocked(b));
    // 未注册面板 show 无操作。
    state.show(4242);
    assert!(!state.isOpen(4242));
}

#[test]
fn vertical_splitter_drag_updates_own_horizontal_ratio_only() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let state = DockState::new(DockModel::empty());
    let a = panel(&state, "split-a");
    let b = panel(&state, "split-b");
    let c = panel(&state, "split-c");
    let d = panel(&state, "split-d");
    let ids = state.nodeIds();
    let inner = DockNode::split(&ids, 
        SplitOrientation::Vertical,
        0.72,
        DockNode::tabs(&ids, &[a]),
        DockNode::tabs(&ids, &[b]),
    );
    let outer = DockNode::split(&ids, 
        SplitOrientation::Horizontal,
        0.78,
        inner,
        DockNode::tabs(&ids, &[c]),
    );
    let root = DockNode::split(&ids, 
        SplitOrientation::Horizontal,
        0.22,
        DockNode::tabs(&ids, &[d]),
        outer,
    );
    state.reset(root);
    context.recompose(window, |_| {
        rustmp_call!(DockArea, Modifier::new().offset(0.0, 0.0).size(1000.0, 600.0), state.clone());
    });

    let sp = DockingTheme::default().splitter_width;
    let (_, outer_rect) = dock_split_bounds(&DockingTheme::default(), SplitOrientation::Horizontal, 0.22, (0.0, 0.0, 1000.0, 600.0));
    let (outer_first, _) = dock_split_bounds(&DockingTheme::default(), SplitOrientation::Horizontal, 0.78, outer_rect);
    let start_x = outer_first.0 + outer_first.2 + sp / 2.0;
    let target_x = outer_rect.0 + 0.80 * outer_rect.2 - sp / 2.0;
    state.pointerMove(start_x, 300.0);
    state.pointerDown(PointerButton::Left, start_x, 300.0);
    state.pointerMove(target_x, 300.0);
    state.pointerUp(PointerButton::Left, target_x, 300.0);

    let model = state.model();
    let root = model.root.as_ref().expect("dock root");
    let outer_ratio = ratio_by_path(root, &[1]).unwrap();
    let inner_ratio = ratio_by_path(root, &[1, 0]).unwrap();
    assert!((outer_ratio - 0.80).abs() < 0.01, "outer ratio = {outer_ratio}");
    assert_eq!(inner_ratio, 0.72, "inner vertical ratio must stay unchanged");
}

#[test]
fn overlay_and_hover_share_consolidated_state() {
    let (state, ids) = setup();
    state.openMenu(Some(ids[0]), 10.0, 20.0);
    assert_eq!(state.menu().panel, Some(ids[0]));
    assert_eq!(state.tabDropdown(), None);
    state.openTabDropdown(ids[1], 30.0, 40.0);
    assert_eq!(state.menu().panel, None, "右键菜单与标签下拉互斥");
    assert_eq!(state.tabDropdown(), Some((ids[1], 30.0, 40.0)));
    state.closeMenu();
    assert_eq!(state.tabDropdown(), Some((ids[1], 30.0, 40.0)), "关菜单不应误清下拉");
    state.closeTabDropdown();
    assert_eq!(state.tabDropdown(), None);

    state.setHoverTab(ids[2]);
    assert_eq!(state.hoverTab(), ids[2], "悬停标签并入 hot 槽");
    state.cancelDrag();
    assert_eq!(state.hoverTab(), 0, "cancelDrag 清掉瞬时悬停");
    assert_eq!(state.menu().panel, None);
}

#[test]
fn reset_and_restore_clear_all_transient_state() {
    let (state, ids) = setup();
    let snapshot = state.capture();
    let text = state.saveFullState();
    for restore in 0..3 {
        state.openMenu(Some(ids[0]), 1.0, 2.0);
        state.setDrag(DockDragUi { source: Some(ids[0]), ..DockDragUi::idle() });
        state.setHoverTab(ids[1]);
        match restore {
            0 => state.reset(DockNode::tabs(&state.nodeIds(), &[ids[0]])),
            1 => state.restoreCapture(&snapshot),
            _ => assert!(state.restoreFullStateWith(&text, &mut Some)),
        }
        assert_eq!(state.drag().source, None, "restore={restore}: 拖拽反馈应清空");
        assert_eq!(state.menu().panel, None, "restore={restore}: 浮层应清空");
        assert_eq!(state.tabDropdown(), None, "restore={restore}: 下拉应清空");
        assert_eq!(state.hoverTab(), 0, "restore={restore}: 悬停应清空");
    }
}

#[test]
fn reset_cancels_inflight_splitter_drag() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let state = DockState::new(DockModel::empty());
    let a = panel(&state, "ghost-a");
    let b = panel(&state, "ghost-b");
    let ids = state.nodeIds();
    let tree = || {
        DockNode::split(
            &ids,
            SplitOrientation::Horizontal,
            0.3,
            DockNode::tabs(&ids, &[a]),
            DockNode::tabs(&ids, &[b]),
        )
    };
    state.reset(tree());
    context.recompose(window, |_| {
        rustmp_call!(DockArea, Modifier::new().offset(0.0, 0.0).size(1000.0, 600.0), state.clone());
    });
    let th = DockingTheme::default();
    let (first, _) =
        dock_split_bounds(&th, SplitOrientation::Horizontal, 0.3, (0.0, 0.0, 1000.0, 600.0));
    let start_x = first.0 + first.2 + th.splitter_width / 2.0;
    state.pointerMove(start_x, 300.0);
    state.pointerDown(PointerButton::Left, start_x, 300.0);
    state.pointerMove(start_x + 100.0, 300.0);
    let moved = ratio_by_path(state.model().root.as_ref().unwrap(), &[]).unwrap();
    assert!(moved > 0.3, "拖拽应已改变比例: {moved}");

    // 拖拽进行中重置布局：统一清理必须带走拖拽会话，后续 DragMove 不得再改比例。
    state.reset(tree());
    state.pointerMove(start_x + 300.0, 300.0);
    let after = ratio_by_path(state.model().root.as_ref().unwrap(), &[]).unwrap();
    assert_eq!(after, 0.3, "reset 后不得残留幽灵拖拽: {after}");
}
