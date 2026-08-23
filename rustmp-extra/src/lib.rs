//! rustmp-extra：VS 2018 式停靠系统（对齐 compose-material `widgets/docking.rs`
//! 实现集中于 `docking/` 目录：`dock_model.rs` 契约层 / `dock_node.rs` 布局树 /
//! `dock_state.rs` 运行时模型 / `dock_registry.rs` 面板注册表（后续 `dock_layout.rs`
//! 窗口列表持久化、`dock_ui.rs` 渲染与交互接线）。
//!
//! 语义对齐 Jetpack Compose / ModernDocking / VS 2022：
//! * 布局树只有 `Split`（带比例的水平/垂直分割）与 `Tabs`（标签组）两种节点，
//!   外加单面板 `Leaf` 与命名锚点 `Anchor`；
//! * 标签头可拖出，落到目标的 **5 区罗盘**（上/下/左/右/中心）重新停靠，
//!   中心区并入同一标签组；拖出布局外浮起为窗口；
//! * 拖拽期间只有命中 **VS 指南**（组内 5 格罗盘 + 容器四边外靠带）才投放；
//! * 分割条可拖拽（最小尺寸约束）；最大化/还原、自动隐藏到四边（悬停滑出）、
//!   浮动窗口（拖动/回靠）；布局与完整状态可序列化恢复；
//! * 指针交互走 `rustmp_foundation::PointerRouter`（宿主把 WindowEvent 转发进
//!   `DockState` 的 `pointerDown` / `pointerMove` / `pointerUp` 方法），渲染走
//!   `DrawCmd::{Rect, RRect, Text}`。

#![allow(non_snake_case)]

mod docking;
pub mod controls;
pub mod nav3;
pub mod video;

pub use controls::*;
pub use docking::dock_layout::{
    dock_layout, parse_dock_layout_text, serialize_dock_layout, DockFloatingBuilder, DockLayout,
    DockLayoutBuilder, DockLayoutSpec, DockPane, DockPaneList, DockSlot, DockWindow,
    DockWindowSpec, MaximizedState, DOCK_LAYOUT_FORMAT,
};
pub use docking::dock_model::{
    region_is_allowed, AnchorId, DockableId, DockableOptions, DockDirection, DockNodeId,
    DockRect, DockRegion, DockTarget, DockingSettings, DockingStyle, DockingTheme,
    EmptyAnchorVisibility, NodeIdGenerator, PanelId, TabPreference, WindowBounds, WindowId,
    WindowKind, WINDOW_MAIN,
};
pub use docking::dock_node::{
    as_leaf, dock_direction_in_rect, dock_preview_rect, dock_split_bounds, edge_in_tree,
    find_group, find_tree_position, insert_relative, make_split, min_extent_along,
    parse_dock_layout, parse_dock_node, point_in, prune_node, ratio_bounds, ratio_by_path,
    remap_container, remap_ids, remove_panel, reorder_in_group,
    serialize_dock_node, set_active, set_proportion_by_node_id, set_ratio_by_path, split_at_path,
    tabs_group, DockEdge, DockNode, DOCK_DRAG_THRESHOLD, DOCK_FLOATING_MIN_H,
    DOCK_FLOATING_MIN_W, DOCK_GUIDE_GAP, DOCK_GUIDE_PAD, DOCK_GUIDE_SIZE, DOCK_HEADER_H,
    DOCK_MIN_EXTENT, DOCK_OUTER_EDGE_GRAB, DOCK_RATIO_MAX, DOCK_RATIO_MIN, DOCK_SPLITTER_PX,
    DOCK_STRIP_THICKNESS, DOCK_TAB_MAX_W, DOCK_ZONE_THRESHOLD, SavedTreePosition,
    SplitOrientation,
};
pub use docking::dock_intent::{reduce, DockIntent, DockOutcome};
pub use docking::dock_registry::{DockRegistry, DockablePanel, DockPanelInfo};
pub use docking::dock_state::{
    decodeNamedLayouts, dock_guide_hit, dock_inner_guides, dock_outer_guides,
    encodeNamedLayouts, rememberDockState, rememberDockStateWith, DockCapabilities,
    DockContextMenu, DockGuide, DockModel, DockState, DockTabDropdown, DockDragUi,
    FileLayoutStorage, FloatingPanel, HiddenPanel, LayoutStorage, MemoryLayoutStorage, NamedLayouts,
};
pub use docking::dock_ui::{DockArea, DockTheme};
// 指针路由层是 dock 交互的公共契约：宿主转发 WindowEvent 时直接用这里的类型。
pub use rustmp_foundation::{
    PointerButton, PointerEvent, PointerRegion, PointerRect, PointerRouter, POINTER_DRAG_SLOP,
};
// 视频播放：数据层 / 后端层 / 播放层 / 控件层（详见 `video` 模块文档）。
pub use video::{
    clearRegisteredVideoBackends, createBackend, ffmpegCompiled, registerVideoBackend,
    registeredVideoBackends, setVideoBackendPreference, videoBackendCatalog,
    videoBackendPreference, videoCapabilities, MockVideoBackend, PlaybackState, Video,
    VideoBackendCatalog, VideoBackendFactory, VideoBackendKind, VideoBackendPreference,
    VideoBackendRegistration, VideoBackendStatus, VideoCapabilities, VideoControls,
    VideoControlsBuilder, VideoControlsOverlay, VideoDecoderBackend, VideoMediaKind,
    VideoPlayer, VideoPlayerController, VideoPlayerValue, VideoPlayerWidget, VideoPlayback,
    VideoSource, VideoSourceType, VideoUi, STAGE_FADE_SECS, STAGE_HIDE_DELAY_SECS,
};
// 导航（nav3）：纯状态层 + 返回分发 + NavDisplay 渲染层（详见 `nav3` 模块文档）。
// 关联构造走类型限定（`NavBackStack::new` / `Scene::new` 等）；此处 re-export 类型与自由函数。
pub use nav3::{
    calculate_scene_state, default_content_key, dialog_metadata, dispatch_back, entry_provider,
    pop_transition_metadata, remember_nav_back_stack, transition_metadata, DialogSceneStrategy,
    EntryProvider, NavBackStack, NavDisplay, NavDisplayBuilder, NavEntry, NavEntryDecorator,
    NavKey, NavMetadata, NavMetadataKey, NavTransition, NavTransitionKind, NavUi, Scene,
    SceneState, SceneStrategy, SceneStrategyScope, SinglePaneSceneStrategy, DIALOG_KEY,
    POP_TRANSITION_KEY, TRANSITION_KEY,
};
