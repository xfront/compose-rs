//! `dock_node.rs` 布局树 / 几何 / 序列化测试。

use rustmp_extra::{
    as_leaf, dock_direction_in_rect, dock_preview_rect, dock_split_bounds, edge_in_tree,
    find_group, find_tree_position, insert_relative, make_split, min_extent_along, parse_dock_node,
    prune_node, ratio_bounds, ratio_by_path, remap_container, remove_panel, reorder_in_group,
    serialize_dock_node, set_active, set_proportion_by_node_id, set_ratio_by_path, split_at_path,
    tabs_group, DockEdge, DockNode, DockRegistry, DockableOptions, DockRect, DockingTheme,
    DockingSettings, DockRegion as Dir, SplitOrientation,
};

/// 注册测试面板，返回 id（从 1 起确定性分配）。
fn panel(reg: &mut DockRegistry, min_size: Option<(f32, f32)>) -> u64 {
    reg.register(
        "P",
        DockableOptions { min_size, ..DockableOptions::default() },
        std::rc::Rc::new(|_: DockRect| {}),
    )
}

#[test]
fn tree_queries_and_group_semantics() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    let mut reg = rustmp_extra::DockRegistry::new();
    let a = panel(&mut reg, None);
    let b = panel(&mut reg, None);
    let c = panel(&mut reg, None);
    // S(H, Tabs(a,b), Leaf(c))
    let tree = DockNode::split(&ids, 
        SplitOrientation::Horizontal,
        0.5,
        DockNode::tabs(&ids, &[a, b]),
        DockNode::leaf(&ids, c),
    );
    assert_eq!(tree.collect_ids(), vec![a, b, c]);
    assert_eq!(tree.first_id(), Some(a));
    // 含 c 的组是右侧叶子。
    let group = find_group(&tree, c).unwrap();
    assert_eq!(group.group_panels(), vec![c]);
    assert_eq!(group.active_panel(), Some(c));
    // 含 a 的组是标签组，active 为第一个成员。
    let tabs = find_group(&tree, a).unwrap();
    assert_eq!(tabs.group_panels(), vec![a, b]);
    assert_eq!(tabs.active_panel(), Some(a));
    assert!(tree.find_node(tabs.id()).is_some());
    assert!(tree.find_leaf(b).is_some());
    assert!(tree.find_leaf(999).is_none());
    // 结构相等忽略节点 id：重建同形状树相等。
    let rebuilt = DockNode::split(&ids, 
        SplitOrientation::Horizontal,
        0.5,
        DockNode::tabs(&ids, &[a, b]),
        DockNode::leaf(&ids, c),
    );
    assert_eq!(tree, rebuilt);
    // 比例不同则不等。
    assert_ne!(
        tree,
        DockNode::split(&ids, SplitOrientation::Horizontal, 0.6, DockNode::tabs(&ids, &[a, b]), DockNode::leaf(&ids, c))
    );
}

#[test]
fn remove_panel_promotes_sibling_and_fixes_selection() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    let mut reg = rustmp_extra::DockRegistry::new();
    let a = panel(&mut reg, None);
    let b = panel(&mut reg, None);
    let c = panel(&mut reg, None);
    // 删除标签组成员：组保留、选中下标修正。
    let tabs = DockNode::tabs(&ids, &[a, b, c]);
    let after = remove_panel(tabs.clone(), a).unwrap();
    match &after {
        DockNode::Tabs { tabs, selected_index, .. } => {
            assert_eq!(tabs.len(), 2);
            // 原选中 0（a 被删）→ 回退 0（现在指向 b）。
            assert_eq!(*selected_index, 0);
        }
        _ => panic!("expected tabs"),
    }
    // 删空标签组 → None。
    let single = DockNode::tabs(&ids, &[b]);
    assert!(remove_panel(single, b).is_none());
    // Split 提升兄弟。
    let tree = DockNode::split(&ids, SplitOrientation::Horizontal, 0.4, DockNode::leaf(&ids, a), DockNode::leaf(&ids, c));
    let promoted = remove_panel(tree, a).unwrap();
    assert_eq!(promoted, DockNode::leaf(&ids, c));
    // 全空 → None。
    let solo = DockNode::leaf(&ids, a);
    assert!(remove_panel(solo, a).is_none());
}

#[test]
fn insert_relative_center_merges_and_upgrades_tabs() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    let mut reg = rustmp_extra::DockRegistry::new();
    let a = panel(&mut reg, None);
    let b = panel(&mut reg, None);
    let c = panel(&mut reg, None);
    // CENTER 到单叶子 → 升级标签组（目标在前）。
    let upgraded = insert_relative(&ids, DockNode::leaf(&ids, a), a, DockNode::leaf(&ids, b), Dir::Center, 0.5);
    assert_eq!(upgraded.group_panels(), vec![a, b]);
    // CENTER 到标签组 → 追加去重。
    let merged = insert_relative(&ids, upgraded, b, DockNode::tabs(&ids, &[c, a]), Dir::Center, 0.5);
    assert_eq!(merged.group_panels(), vec![a, b, c]);
    // 选中保持指向原 target 组选中（b 在 index 1）。
    match &merged {
        DockNode::Tabs { selected_index, .. } => assert_eq!(*selected_index, 0),
        _ => panic!("expected tabs"),
    }
}

#[test]
fn insert_relative_edges_create_splits_with_ratio_semantics() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    let mut reg = rustmp_extra::DockRegistry::new();
    let a = panel(&mut reg, None);
    let b = panel(&mut reg, None);
    // NORTH：新面板在上，占 proportion 份额。
    let north = insert_relative(&ids, DockNode::leaf(&ids, a), a, DockNode::leaf(&ids, b), Dir::North, 0.3);
    match &north {
        DockNode::Split { orientation, proportion, first, second, .. } => {
            assert_eq!(*orientation, SplitOrientation::Vertical);
            assert!((*proportion - 0.3).abs() < 1e-3);
            assert_eq!(first.collect_ids(), vec![b]);
            assert_eq!(second.collect_ids(), vec![a]);
        }
        _ => panic!("expected split"),
    }
    // EAST：existing 在左（1-r），新面板在右。
    let east = make_split(&ids, DockNode::leaf(&ids, a), DockNode::leaf(&ids, b), Dir::East, 0.3);
    match &east {
        DockNode::Split { orientation, proportion, first, second, .. } => {
            assert_eq!(*orientation, SplitOrientation::Horizontal);
            assert!((*proportion - 0.7).abs() < 1e-3);
            assert_eq!(first.collect_ids(), vec![a]);
            assert_eq!(second.collect_ids(), vec![b]);
        }
        _ => panic!("expected split"),
    }
    // 比例钳制。
    let clamped = make_split(&ids, DockNode::leaf(&ids, a), DockNode::leaf(&ids, b), Dir::West, 0.001);
    match &clamped {
        DockNode::Split { proportion, .. } => assert!((*proportion - 0.05).abs() < 1e-3),
        _ => panic!("expected split"),
    }
}

#[test]
fn ratio_paths_and_node_id_addressing() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    let mut reg = rustmp_extra::DockRegistry::new();
    let a = panel(&mut reg, None);
    let b = panel(&mut reg, None);
    let c = panel(&mut reg, None);
    // 根 H(0.6)：first = V(0.4)[a, b]，second = Leaf(c)。
    let mut tree = DockNode::split(&ids, 
        SplitOrientation::Horizontal,
        0.6,
        DockNode::split(&ids, SplitOrientation::Vertical, 0.4, DockNode::leaf(&ids, a), DockNode::leaf(&ids, b)),
        DockNode::leaf(&ids, c),
    );
    assert_eq!(ratio_by_path(&tree, &[]), Some(0.6));
    assert_eq!(ratio_by_path(&tree, &[1]), None); // second 是叶子
    assert_eq!(ratio_by_path(&tree, &[0]), Some(0.4));
    set_ratio_by_path(&mut tree, &[0], 0.9);
    assert_eq!(ratio_by_path(&tree, &[0]), Some(0.9));
    // 越界钳制。
    set_ratio_by_path(&mut tree, &[], 1.5);
    assert!((ratio_by_path(&tree, &[]).unwrap() - 0.95).abs() < 1e-3);
    // 按节点 id 寻址内层 V。
    let inner_id = split_at_path(&tree, &[0]).unwrap().id();
    assert!(set_proportion_by_node_id(&mut tree, inner_id, 0.25));
    assert_eq!(ratio_by_path(&tree, &[0]), Some(0.25));
    assert!(!set_proportion_by_node_id(&mut tree, 9999, 0.5));
}

#[test]
fn reorder_and_select_in_group() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    let mut reg = rustmp_extra::DockRegistry::new();
    let a = panel(&mut reg, None);
    let b = panel(&mut reg, None);
    let c = panel(&mut reg, None);
    let mut tree = DockNode::tabs(&ids, &[a, b, c]);
    set_active(&mut tree, c);
    match &tree {
        DockNode::Tabs { selected_index, .. } => assert_eq!(*selected_index, 2),
        _ => panic!("expected tabs"),
    }
    reorder_in_group(&mut tree, a, 2);
    match &tree {
        DockNode::Tabs { tabs, selected_index, .. } => {
            assert_eq!(tabs.iter().map(|t| t.first_id().unwrap()).collect::<Vec<_>>(), vec![b, c, a]);
            // 与参考实现一致：重排只动列表，selected_index 数值保持不变。
            assert_eq!(*selected_index, 2);
        }
        _ => panic!("expected tabs"),
    }
}

#[test]
fn find_tree_position_recurses_to_deepest_split() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    let mut reg = rustmp_extra::DockRegistry::new();
    let a = panel(&mut reg, None);
    let b = panel(&mut reg, None);
    let c = panel(&mut reg, None);
    // 根 H：first = V[a, b]，second = Leaf(c)。
    let tree = DockNode::split(&ids, 
        SplitOrientation::Horizontal,
        0.6,
        DockNode::split(&ids, SplitOrientation::Vertical, 0.4, DockNode::leaf(&ids, a), DockNode::leaf(&ids, b)),
        DockNode::leaf(&ids, c),
    );
    // c 的直接父分割是根：兄弟在 first 侧，c 在 a 的东边 → East、ratio 为 c（second）侧份额 1-0.6。
    let pos = find_tree_position(&tree, c).unwrap();
    assert_eq!(pos.sibling, a);
    assert_eq!(pos.direction, Dir::East);
    assert!((pos.ratio - 0.4).abs() < 1e-3);
    // b 的直接父分割是内层 V：兄弟 a → South、ratio=1-0.4（必须递归到最深分割，
    // 而不是停在根层把 c 当兄弟）。
    let pos = find_tree_position(&tree, b).unwrap();
    assert_eq!(pos.sibling, a);
    assert_eq!(pos.direction, Dir::South);
    assert!((pos.ratio - 0.6).abs() < 1e-3);
    // a 同理 → North、ratio=0.4。
    let pos = find_tree_position(&tree, a).unwrap();
    assert_eq!(pos.direction, Dir::North);
    assert!((pos.ratio - 0.4).abs() < 1e-3);
}

#[test]
fn edge_in_tree_follows_nearest_fork() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    let mut reg = rustmp_extra::DockRegistry::new();
    let a = panel(&mut reg, None);
    let b = panel(&mut reg, None);
    let c = panel(&mut reg, None);
    // 根 H：first = V[a, b]，second = Leaf(c)。
    let tree = DockNode::split(&ids, 
        SplitOrientation::Horizontal,
        0.6,
        DockNode::split(&ids, SplitOrientation::Vertical, 0.4, DockNode::leaf(&ids, a), DockNode::leaf(&ids, b)),
        DockNode::leaf(&ids, c),
    );
    // c 在根 second（Horizontal）→ Right。
    assert_eq!(edge_in_tree(&tree, c, None), Some(DockEdge::Right));
    // b 在内层 V second → Bottom。
    assert_eq!(edge_in_tree(&tree, b, None), Some(DockEdge::Bottom));
    // a 在内层 V first → Top。
    assert_eq!(edge_in_tree(&tree, a, None), Some(DockEdge::Top));
    // 底部区内再左右拆分：仍判 Bottom。
    let deep = DockNode::split(&ids, 
        SplitOrientation::Vertical,
        0.5,
        DockNode::leaf(&ids, a),
        DockNode::split(&ids, SplitOrientation::Horizontal, 0.5, DockNode::leaf(&ids, b), DockNode::leaf(&ids, c)),
    );
    assert_eq!(edge_in_tree(&deep, b, None), Some(DockEdge::Bottom));
    assert_eq!(edge_in_tree(&deep, a, None), Some(DockEdge::Top));
}

#[test]
fn split_bounds_geometry_single_source() {
    let _ids = rustmp_extra::NodeIdGenerator::new();
    let _reg = rustmp_extra::DockRegistry::new();
    // splitter = 4.0：H(0.5) 在 400x200 → first (0,0,198,200)，second (202,0,198,200)。
    let (f, s) = dock_split_bounds(&DockingTheme::default(), SplitOrientation::Horizontal, 0.5, (0.0, 0.0, 400.0, 200.0));
    assert_eq!(f, (0.0, 0.0, 198.0, 200.0));
    assert_eq!(s, (202.0, 0.0, 198.0, 200.0));
    // V(0.25) 在 400x200 → first (0,0,400,48)，second (0,52,400,148)。
    let (f, s) = dock_split_bounds(&DockingTheme::default(), SplitOrientation::Vertical, 0.25, (0.0, 0.0, 400.0, 200.0));
    assert_eq!(f, (0.0, 0.0, 400.0, 48.0));
    assert_eq!(s, (0.0, 52.0, 400.0, 148.0));
}

#[test]
fn direction_in_rect_five_zones() {
    let _ids = rustmp_extra::NodeIdGenerator::new();
    let rect = (0.0, 0.0, 100.0, 100.0);
    let t = 0.28;
    // 中心 → Center（合并标签）。
    assert_eq!(dock_direction_in_rect(rect, 50.0, 50.0), Dir::Center);
    // 上/下带（先判上下）。
    assert_eq!(dock_direction_in_rect(rect, 50.0, 100.0 * t * 0.5), Dir::North);
    assert_eq!(dock_direction_in_rect(rect, 50.0, 100.0 * (1.0 - t * 0.5)), Dir::South);
    // 左/右带。
    assert_eq!(dock_direction_in_rect(rect, 100.0 * t * 0.5, 50.0), Dir::West);
    assert_eq!(dock_direction_in_rect(rect, 100.0 * (1.0 - t * 0.5), 50.0), Dir::East);
    // 角落归 N/S。
    assert_eq!(dock_direction_in_rect(rect, 5.0, 5.0), Dir::North);
    assert_eq!(dock_direction_in_rect(rect, 5.0, 95.0), Dir::South);
    // 空矩形 → Center。
    assert_eq!(dock_direction_in_rect((0.0, 0.0, 0.0, 0.0), 5.0, 5.0), Dir::Center);
}

#[test]
fn preview_rect_is_half_or_full() {
    let _ids = rustmp_extra::NodeIdGenerator::new();
    let rect = (0.0, 0.0, 100.0, 100.0);
    assert_eq!(dock_preview_rect(rect, Dir::North), (0.0, 0.0, 100.0, 50.0));
    assert_eq!(dock_preview_rect(rect, Dir::South), (0.0, 50.0, 100.0, 50.0));
    assert_eq!(dock_preview_rect(rect, Dir::West), (0.0, 0.0, 50.0, 100.0));
    assert_eq!(dock_preview_rect(rect, Dir::East), (50.0, 0.0, 50.0, 100.0));
    assert_eq!(dock_preview_rect(rect, Dir::Center), rect);
}

#[test]
fn min_extent_same_axis_sums_cross_axis_maxes() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    let mut reg = rustmp_extra::DockRegistry::new();
    let a = panel(&mut reg, Some((100.0, 40.0)));
    let b = panel(&mut reg, None);
    let settings = DockingSettings::default(); // 60/60
    // 同轴（H 分割沿宽）：累加。
    let tree = DockNode::split(&ids, SplitOrientation::Horizontal, 0.5, DockNode::leaf(&ids, a), DockNode::leaf(&ids, b));
    assert!((min_extent_along(&reg, &tree, true, settings) - 160.0).abs() < 1e-3);
    // 异轴（V 分割沿宽）：取最大。
    let tree = DockNode::split(&ids, SplitOrientation::Vertical, 0.5, DockNode::leaf(&ids, a), DockNode::leaf(&ids, b));
    assert!((min_extent_along(&reg, &tree, true, settings) - 100.0).abs() < 1e-3);
    // Tabs 取最大。
    let tree = DockNode::tabs(&ids, &[a, b]);
    assert!((min_extent_along(&reg, &tree, false, settings) - 60.0).abs() < 1e-3);
}

#[test]
fn ratio_bounds_clamp_and_midpoint_degenerate() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    let mut reg = rustmp_extra::DockRegistry::new();
    let a = panel(&mut reg, None);
    let b = panel(&mut reg, None);
    let settings = DockingSettings::default();
    let tree = DockNode::split(&ids, SplitOrientation::Horizontal, 0.5, DockNode::leaf(&ids, a), DockNode::leaf(&ids, b));
    // 400 宽，min 60：lo=0.15、hi=0.85。
    let (lo, hi) = ratio_bounds(&reg, Some(&tree), &[], true, 400.0, settings);
    assert!((lo - 0.15).abs() < 1e-3 && (hi - 0.85).abs() < 1e-3);
    // 100 宽放不下两侧 60 → 锁定中点。
    let (lo, hi) = ratio_bounds(&reg, Some(&tree), &[], true, 100.0, settings);
    assert_eq!((lo, hi), (0.5, 0.5));
    // 无根 / 非 Split 路径 → 默认区间。
    assert_eq!(ratio_bounds(&reg, None, &[], true, 400.0, settings), (0.05, 0.95));
}

#[test]
fn serialize_parse_roundtrip_and_legacy_formats() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    let mut reg = rustmp_extra::DockRegistry::new();
    let a = panel(&mut reg, None);
    let b = panel(&mut reg, None);
    let c = panel(&mut reg, None);
    let tree = DockNode::split(&ids, 
        SplitOrientation::Horizontal,
        0.6,
        DockNode::tabs(&ids, &[a, b]),
        DockNode::split(&ids, SplitOrientation::Vertical, 0.3, DockNode::leaf(&ids, c), DockNode::anchor(&ids, 5)),
    );
    let text = serialize_dock_node(&tree);
    let parsed = parse_dock_node(&text, &ids).unwrap();
    assert_eq!(parsed, tree);
    // 结构文本可读。
    assert!(text.starts_with("S("));
    assert!(text.contains("T(") && text.contains("A(") && text.contains("L("));
    // 旧格式：T(id1,id2|active) 无节点 id，形如 "T(1,2|2)"。
    let legacy_tabs = format!("T({},{}|{})", a, b, b);
    let parsed = parse_dock_node(&legacy_tabs, &ids).unwrap();
    match &parsed {
        DockNode::Tabs { tabs, selected_index, .. } => {
            assert_eq!(tabs.len(), 2);
            assert_eq!(*selected_index, 1); // 激活 b
        }
        _ => panic!("expected tabs"),
    }
    // 旧格式：S(H,ratio,c1,c2) 无节点 id。
    let legacy_split = format!("S(H,0.5,L(1,{}),L(2,{}))", a, b);
    let parsed = parse_dock_node(&legacy_split, &ids).unwrap();
    assert!(matches!(parsed, DockNode::Split { orientation: SplitOrientation::Horizontal, .. }));
    // 格式错误 → None。
    assert!(parse_dock_node("X(1)", &ids).is_none());
    assert!(parse_dock_node("S(H,0.5,L(1,", &ids).is_none());
    assert!(parse_dock_node("", &ids).is_none());
}

#[test]
fn prune_and_remap_drop_unregistered() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    let mut reg = rustmp_extra::DockRegistry::new();
    let a = panel(&mut reg, None);
    let b = panel(&mut reg, None);
    let tree = DockNode::split(&ids, 
        SplitOrientation::Horizontal,
        0.5,
        DockNode::tabs(&ids, &[a, b]),
        DockNode::leaf(&ids, b),
    );
    // 只保留 a：b 侧被清、空组提升。
    let pruned = prune_node(tree.clone(), &|id| id == a).unwrap();
    assert_eq!(pruned.collect_ids(), vec![a]);
    // 锚点恒保留。
    let with_anchor = DockNode::leaf(&ids, a);
    let pruned = prune_node(with_anchor, &|_| false);
    assert!(pruned.is_none());
    // remap：a→a、b→丢弃（不存在）。
    let mut resolve = |id: u64| if id == a { Some(id) } else { None };
    let remapped = remap_container(tree, &mut resolve, &|id| reg.exists(id)).unwrap();
    assert_eq!(remapped.collect_ids(), vec![a]);
}

#[test]
fn tabs_group_selects_active_panel() {
    let ids = rustmp_extra::NodeIdGenerator::new();
    let mut reg = rustmp_extra::DockRegistry::new();
    let a = panel(&mut reg, None);
    let b = panel(&mut reg, None);
    let group = tabs_group(&ids, &[a, b, a], b);
    match &group {
        DockNode::Tabs { tabs, selected_index, .. } => {
            assert_eq!(tabs.len(), 3);
            assert_eq!(*selected_index, 1);
        }
        _ => panic!("expected tabs"),
    }
    // 单叶子组摊平。
    let leaf = as_leaf(DockNode::tabs(&ids, &[b]));
    assert!(matches!(leaf, DockNode::Leaf { .. }));
    let kept = as_leaf(DockNode::tabs(&ids, &[a, b]));
    assert!(matches!(kept, DockNode::Tabs { .. }));
}

#[test]
fn panel_registry_provides_info() {
    let _ids = rustmp_extra::NodeIdGenerator::new();
    let mut reg = rustmp_extra::DockRegistry::new();
    let id = panel(&mut reg, Some((120.0, 80.0)));
    let info = reg.info(id).unwrap();
    assert_eq!(info.id, id);
    assert_eq!(info.title, "P");
    assert_eq!(info.options.min_size, Some((120.0, 80.0)));
    assert!(reg.info(999).is_none());
}
