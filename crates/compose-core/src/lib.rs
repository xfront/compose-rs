//! # compose
//!
//! 跨平台 Rust GUI 库，架构严格对齐 Jetpack Compose：
//!
//! - **组合函数模型**：`fn(c: &mut Composer, ..)` 即 `@Composable`，内容闭包即 trailing lambda
//! - **状态驱动重组**：`mutable_state_of` 读取注册依赖、写入只失效读到它的作用域（定向重组）
//! - **remember 槽位**：作用域内位置即身份（对齐 SlotTable 语义），跨重组存活
//! - **Modifier 值链**：`Modifier::new().padding(16.0).background(..).clip(..)`
//! - **三阶段渲染**：measure → place → draw，产出平台无关 `DrawCmd`
//! - **Material 3**：`MaterialTheme` + text/Button/Surface/Card/Checkbox/Switch/Slider/TextField
//! - **零 `Rc`/`Arc`/`unsafe`**：节点/状态/作用域全 arena 化，`u32` 句柄引用
//!
//! 本 crate 已合并渲染层（`render`：valo + wgpu + winit 宿主 / 帧内核）与跨平台宿主
//! 粘合层（`platform`：desktop/web/android/ios/ohos/services），单 crate 即可出品
//! 桌面 / Web / Android / iOS / OHOS；控件库见 `compose-material`。

// 使 `crate::render` / `crate::platform` 内从旧独立 crate 迁来的代码沿用
// `use compose::…` 自引用路径（合并前它们跨 crate 引用 compose 根）。
extern crate self as compose;

/// L2 宏层：为 composable 函数注入隐藏参数并在调用点穿线。
#[cfg(feature = "macros")]
pub use compose_macros::{composable, compose_call, Compose};

pub mod animation;
pub mod application;
pub mod async_rt;
pub mod cursor;
pub mod foundation;
pub mod input_router;
pub mod layout;
pub mod palette;
#[cfg(feature = "material")]
pub mod material;
pub mod applier;
pub mod gesture;
pub mod modifier_node;
pub mod platform;
pub mod render;
pub mod runtime;
pub mod semantics;
pub mod slot_table;
pub mod snapshot;
pub mod subcompose;
pub mod ui;

pub use ui::*;

// ── 根级便利重导出（原 compose-platform 的对外门面；业务侧 `use compose::{App, run_app, …}`）──
pub use render::{
    App, GpuRenderer, Kernel, TextContext, ValoTextMeasurer, build_display_list,
    default_font_collection, init_text_context,
};
// winit 宿主入口（仅桌面 / Web；Android 走 android-activity，iOS / OHOS 走宿主驱动 C ABI）。
#[cfg(all(
    not(target_os = "android"),
    not(target_env = "ohos"),
    not(target_os = "ios")
))]
pub use render::{
    close_window, current_window, open_window, run_app, run_app_with, window_count, WindowConfig,
    WindowHandle,
};
#[cfg(all(
    not(target_os = "android"),
    not(target_env = "ohos"),
    not(target_os = "ios")
))]
pub use render::{
    on_maximized_changed, set_fullscreen, set_maximized, set_minimized, start_window_drag,
    start_window_resize, ResizeEdge,
};

/// 原始窗口输入分流钩子（远程桌面转发用；仅桌面 / Web）。
#[cfg(all(
    not(target_os = "android"),
    not(target_env = "ohos"),
    not(target_os = "ios")
))]
pub mod raw_input;
#[cfg(target_os = "android")]
pub use platform::android::{AndroidApp, android_entry, run_app_with_android};

/// 一步到位的常用导入。
pub mod prelude {
    pub use crate::animation::{
        AnimSpec, AnimVector, Animatable, AnimatableValue, Easing, Infinite, Keyframes, LoopMode,
        Snap, Spring, Tween, animate_color_as_state, animate_dp_as_state, animate_float_as_state,
        animate_progress_on, animate_value_as_state, clock_nanos, ease_in_cubic, ease_in_out_cubic,
        ease_out_cubic, fast_out_slow_in, infinite, infinite_with, keyframes, linear, loop_phase,
        progress_since_nanos, remember_animatable, remember_infinite_progress,
        remember_infinite_transition, running_animations, snap, spring, spring_with, tween,
    };
    pub use crate::application::{Application, LocalApplication};
    pub use crate::foundation::{
        BlendMode, Color, ColorFilter, Constraints, CornerSize, Density, Dp, DpOffset, DpSize,
        Insets, IntOffset, IntRect, IntSize, LayoutDirection, LocalDensity, LocalLayoutDirection,
        LocalWindowInsets, Offset, Rect, RoundedCornerShape, Shape, Size, TextUnit, WindowInsets,
        current_density, current_layout_direction, current_window_insets, dp, sp,
    };
    pub use crate::gesture::{
        Velocity, VelocityTracker, detect_drag_gestures_with_velocity, velocity_drag_config,
    };
    pub use crate::semantics::{
        ERROR_MESSAGE, IS_HEADING, INVALID, ON_CLICK, ON_FOCUS, ON_LONG_CLICK, ON_SCROLL_BY,
        ON_SET_TEXT, PANE_TITLE, PROGRESS_BAR_RANGE_INFO, STATE_DESCRIPTION, TOGGLEABLE_STATE,
        TRAVERSAL_INDEX, ProgressBarRangeInfo, ToggleState,
    };
    pub use crate::layout::{
        Alignment, Arrangement, Box, Canvas, Clickable, Column, CrossAxisAlignment, DrawBuilder,
        DrawCmd, GlassSpec, LONG_PRESS_MS, LongClickable, MeasureCtx, MeasurePolicy, MeasureResult,
        MeasureScope, Modifier, NodeRef, PlacementScope, PullPhase, Row, Spacer, TextStyle,
        dispatch_char, dispatch_click_at,
        dispatch_hover_at, dispatch_hover_left, dispatch_key, dispatch_long_click, dispatch_press_down,
        dispatch_press_move, dispatch_press_up, dispatch_pull_down,
        dispatch_scrollbar_down, focusable, focusable_full, hit_test, hoverable, is_mobile, layout,
        layout_coordinates_of, next_pull_key, pull_end_global, pull_move_global,
        register_pull_target, scrollbar_end_global, scrollbar_move_global, LayoutCoordinates,
    };
    pub use crate::palette::ColorScheme;
    #[cfg(feature = "material")]
    pub use crate::material::{
        IconName, LocalContentColor, MaterialTheme, SetLiquidGlass, ToggleLiquidGlass, draw_icon,
        glass_spec, icon, liquid_glass_enabled, liquid_glass_state, theme_colors,
    };
    #[cfg(feature = "macros")]
    pub use compose_macros::{composable, compose_call, Compose};
    pub use crate::runtime::NavKey;
    pub use crate::runtime::{
        Changed, Composer, Composition, CompositionLocal, CompositionLocalEntries, DisposableEffect,
        DisposableEffectGuard, LaunchedEffect, MutableState, Recomposer, SemanticsActionHandle,
        SideEffect, Snapshot, SnapshotStateList, SnapshotStateMap, State, StateRead, TaskId,
        advance_frame, clear_focus, composable_group, composition_local_of, current_composer,
        derived_state_from, derived_state_of, disposable_effect, focused_scope, key, keyed_remember,
        launched_effect, mutable_state_list_of, mutable_state_map_of, mutable_state_of, produced_state,
        register_scroll_semantic_action, register_semantic_action, register_text_semantic_action,
        remember, remember_coroutine_scope, remember_updated_state, remember_with_keys,
        set_focus, side_effect, snapshot_flow, spawn_task,
        static_composition_local_of, with_composer,
    };
    pub use crate::runtime::CompositionLocalProvider;
    pub use crate::ui::*;
}
