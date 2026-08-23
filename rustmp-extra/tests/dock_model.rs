//! `dock_model.rs` 契约层测试。

use rustmp_extra::{
    DockRegion, DockTarget, DockingSettings, DockingStyle, EmptyAnchorVisibility, NodeIdGenerator,
    TabPreference, region_is_allowed,
};

#[test]
fn dock_region_index_roundtrip_and_edge() {
    for v in 0..5u8 {
        let region = DockRegion::from_index(v).unwrap();
        assert_eq!(region.index(), v);
    }
    assert!(DockRegion::from_index(5).is_none());
    assert!(DockRegion::North.is_edge());
    assert!(DockRegion::South.is_edge());
    assert!(DockRegion::East.is_edge());
    assert!(DockRegion::West.is_edge());
    assert!(!DockRegion::Center.is_edge());
    // KT 顺序：Center = 0。
    assert_eq!(DockRegion::Center.kt_index(), 0);
    assert_eq!(DockRegion::West.kt_index(), 4);
}

#[test]
fn docking_style_allows_region_is_bidirectional() {
    // 双向校验：任一侧不允许即拒绝。
    assert!(region_is_allowed(DockRegion::North, DockingStyle::Horizontal, DockingStyle::Both));
    assert!(!region_is_allowed(DockRegion::East, DockingStyle::Horizontal, DockingStyle::Both));
    assert!(!region_is_allowed(DockRegion::North, DockingStyle::Both, DockingStyle::Vertical));
    assert!(region_is_allowed(DockRegion::Center, DockingStyle::CenterOnly, DockingStyle::Both));
    assert!(!region_is_allowed(DockRegion::West, DockingStyle::CenterOnly, DockingStyle::Both));
    assert!(region_is_allowed(DockRegion::West, DockingStyle::Vertical, DockingStyle::Vertical));
}

#[test]
fn tab_preference_variants() {
    assert!(TabPreference::TopAlways.always_display_tabs());
    assert!(TabPreference::BottomAlways.always_display_tabs());
    assert!(!TabPreference::Top.always_display_tabs());
    assert!(TabPreference::Bottom.is_bottom());
    assert!(TabPreference::BottomAlways.is_bottom());
    assert!(!TabPreference::Top.is_bottom());
    assert!(!TabPreference::Default.is_bottom());
}

#[test]
fn docking_settings_resolve_and_builders() {
    let settings = DockingSettings::default();
    // 面板显式值优先。
    assert_eq!(settings.resolve(TabPreference::Bottom), TabPreference::Bottom);
    // Default 跟随全局默认（默认 Top）。
    assert_eq!(settings.resolve(TabPreference::Default), TabPreference::Top);
    // 默认不塌缩空锚点。
    assert!(!settings.collapses_empty_anchors());
    let custom = DockingSettings::default()
        .with_min_pane(120.0, 90.0)
        .with_default_tab_preference(TabPreference::BottomAlways);
    assert_eq!(custom.min_pane_w, 120.0);
    assert_eq!(custom.min_pane_h, 90.0);
    assert!(!custom.collapses_empty_anchors());
    let collapsing = DockingSettings {
        collapsed_anchor_thickness: 6.0,
        ..DockingSettings::default()
    };
    assert!(collapsing.collapses_empty_anchors());
    assert!(custom.always_display_tabs());
    assert_eq!(custom.resolve(TabPreference::Default), TabPreference::BottomAlways);
}

#[test]
fn node_id_generator_counts_from_base() {
    let generator = NodeIdGenerator::with_base(1000);
    assert_eq!(generator.next(), 1001);
    assert_eq!(generator.next(), 1002);
    // 会话基址生成器：基址高 16 位、低位留给计数器。
    let session = NodeIdGenerator::new();
    let first = session.next();
    assert_eq!(first & 0xFFFF, 1);
}

#[test]
fn dock_target_root_defaults_to_main_window() {
    assert_eq!(DockTarget::root(), DockTarget::Root { window_id: 0 });
    assert_eq!(
        DockTarget::OnNode { window_id: 1, node_id: 7 },
        DockTarget::OnNode { window_id: 1, node_id: 7 }
    );
}

#[test]
fn empty_anchor_visibility_variants_exist() {
    // 编译期枚举健全性检查。
    let values = [EmptyAnchorVisibility::Always, EmptyAnchorVisibility::WhileDragging];
    assert_ne!(values[0], values[1]);
}
