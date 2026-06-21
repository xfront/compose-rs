//! nav3 纯状态层跨层回归测试（对齐参考 `nav3.rs` 的状态机单测子集）。
//!
//! 覆盖：回退栈增删查序 / entry 默认 content_key 稳定性 / 类型化元数据读写 /
//! 单窗格与对话框策略选择 / `calculate_scene_state` 覆盖链 / 转场端点值 /
//! 返回分发基线。注意：`NavBackStack::new` 内部创建 `MutableState`，必须在
//! `ComposeContext::new()` 之后构造（memory e4127783）。

use std::rc::Rc;

use rustmp::ui::window::DialogProperties;
use rustmp_extra::{
    calculate_scene_state, default_content_key, dialog_metadata, dispatch_back, entry_provider,
    transition_metadata, DialogSceneStrategy, EntryProvider, NavBackStack, NavEntry, NavMetadata,
    NavTransition, NavTransitionKind, Scene, SceneStrategyScope, SinglePaneSceneStrategy,
    DIALOG_KEY, TRANSITION_KEY,
};

/// 测试导航键：首页 / 详情（带 id）。
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum Route {
    Home,
    Detail(u32),
}

fn scope() -> SceneStrategyScope<Route> {
    SceneStrategyScope { on_back: Rc::new(|| {}), previous_entries: Rc::new(Vec::new()) }
}

fn entry(key: Route, metadata: NavMetadata) -> NavEntry<Route> {
    let content_key = default_content_key(&key);
    NavEntry::with(key, content_key, metadata, move |_: &Route| {})
}

/// 回退栈：push / pop / remove / contains / len / 顺序。
#[test]
fn back_stack_operations() {
    let _context = rustmp::runtime::runtime::ComposeContext::new();
    let stack = NavBackStack::new(vec![Route::Home]);
    assert_eq!(stack.len(), 1);
    assert!(stack.contains(&Route::Home));

    stack.push(Route::Detail(1));
    stack.push(Route::Detail(2));
    assert_eq!(
        stack.entries(),
        vec![Route::Home, Route::Detail(1), Route::Detail(2)]
    );
    assert_eq!(stack.last(), Some(Route::Detail(2)));
    assert_eq!(stack.len(), 3);

    assert_eq!(stack.pop(), Some(Route::Detail(2)));
    assert!(!stack.contains(&Route::Detail(2)));
    assert!(stack.remove(&Route::Detail(1)));
    assert!(!stack.remove(&Route::Detail(1)));
    assert_eq!(stack.entries(), vec![Route::Home]);
    assert!(!stack.is_empty());

    stack.clear();
    assert!(stack.is_empty());
    assert_eq!(stack.pop(), None);
}

/// 默认 content_key：由类型名 + Debug 派生，同键稳定、异键相异。
#[test]
fn default_content_key_is_stable() {
    assert_eq!(default_content_key(&Route::Detail(7)), default_content_key(&Route::Detail(7)));
    assert_ne!(default_content_key(&Route::Home), default_content_key(&Route::Detail(7)));
    let e = NavEntry::new(Route::Home, |_: &Route| {});
    assert_eq!(e.content_key, default_content_key(&Route::Home));
    assert_eq!(e.key, Route::Home);
}

/// 类型化元数据：写入 / 覆盖 / 缺失读回；糖函数打包转场与对话框。
#[test]
fn metadata_typed_read() {
    let md = NavMetadata::new()
        .with(&TRANSITION_KEY, NavTransition::fade())
        .with(&TRANSITION_KEY, NavTransition::scale());
    let got = md.get(&TRANSITION_KEY).expect("transition present");
    assert_eq!(got.kind, NavTransitionKind::Scale);

    let empty = NavMetadata::new();
    assert!(empty.is_empty());
    assert!(empty.get(&TRANSITION_KEY).is_none());

    let t = transition_metadata(NavTransition::slide_from_end()).get(&TRANSITION_KEY).unwrap();
    assert_eq!(t.kind, NavTransitionKind::SlideFromEnd);
    let d = dialog_metadata(DialogProperties::default()).get(&DIALOG_KEY);
    assert!(d.is_some());
}

/// 单窗格策略：整组 entry 一个非覆盖、非对话框场景。
#[test]
fn single_pane_strategy() {
    let entries = vec![entry(Route::Home, NavMetadata::new()), entry(Route::Detail(1), NavMetadata::new())];
    let scene = SinglePaneSceneStrategy::<Route>()
        .calculate_scene(&entries, &scope())
        .expect("single pane always yields a scene");
    assert_eq!(scene.entries().len(), 2);
    assert!(!scene.is_overlay());
    assert!(!scene.is_dialog());
}

/// 对话框策略：栈顶带 DIALOG_KEY 且 len ≥ 2 才产生对话框覆盖层；len < 2 交回下一策略。
#[test]
fn dialog_strategy_selection() {
    let home = entry(Route::Home, NavMetadata::new());
    let dialog = entry(Route::Detail(9), dialog_metadata(DialogProperties::default()));

    // 只有对话框自己：不产生对话框场景。
    assert!(DialogSceneStrategy::<Route>()
        .calculate_scene(&[dialog.clone()], &scope())
        .is_none());

    let scene = DialogSceneStrategy::<Route>()
        .calculate_scene(&[home, dialog], &scope())
        .expect("dialog overlay");
    assert!(scene.is_dialog());
    assert!(scene.is_overlay());
    assert_eq!(scene.entries().len(), 1);
    assert_eq!(scene.overlaid_entries().map(|e| e.len()), Some(1));
}

/// `calculate_scene_state`：对话框覆盖主场景，形成 overlay 链。
#[test]
fn calculate_scene_state_overlay_chain() {
    let entries = vec![
        entry(Route::Home, NavMetadata::new()),
        entry(Route::Detail(3), dialog_metadata(DialogProperties::default())),
    ];
    let strategies = [DialogSceneStrategy::<Route>(), SinglePaneSceneStrategy::<Route>()];
    let state = calculate_scene_state(entries, &strategies, None, &scope());

    // `current_scene` 是覆盖链最底层的基础场景（Home），对话框作为 overlay 覆盖其上。
    assert!(!state.current_scene.is_dialog());
    assert_eq!(state.current_scene.entries().len(), 1);
    assert_eq!(state.overlay_scenes.len(), 1);
    assert!(state.overlay_scenes[0].is_dialog());
    assert_eq!(state.overlay_scenes[0].entries().len(), 1);
    assert!(state.previous_scenes.is_empty());

    // 场景身份由 entry 内容指纹派生，稳定非零。
    assert_ne!(state.current_scene.key, 0);
    let again = calculate_scene_state(
        vec![
            entry(Route::Home, NavMetadata::new()),
            entry(Route::Detail(3), dialog_metadata(DialogProperties::default())),
        ],
        &strategies,
        None,
        &scope(),
    );
    assert_eq!(again.current_scene.key, state.current_scene.key);
}

/// 转场端点值：fade 淡入淡出，slide 位移在 p=0 达最大、p=1 归零。
#[test]
fn transition_endpoints() {
    let (vw, vh) = (800.0f32, 600.0f32);
    let fade = NavTransition::fade();
    assert_eq!(fade.enter(0.0, vw, vh).0, 0.0);
    assert_eq!(fade.enter(1.0, vw, vh).0, 1.0);
    assert_eq!(fade.exit(0.0, vw, vh).0, 1.0);
    assert_eq!(fade.exit(1.0, vw, vh).0, 0.0);

    let slide = NavTransition::slide_from_end().distance(0.5);
    let dx = vw * 0.5;
    let (_, _, tx0, _) = slide.enter(0.0, vw, vh);
    let (_, _, tx1, _) = slide.enter(1.0, vw, vh);
    assert!((tx0 - dx).abs() < 1e-3, "enter 起点位移应为 dx, got {tx0}");
    assert!(tx1.abs() < 1e-3, "enter 终点位移应归零, got {tx1}");

    // clamp：越界进度被夹到 [0,1]。
    assert_eq!(fade.enter(2.0, vw, vh).0, 1.0);
    assert_eq!(fade.exit(-1.0, vw, vh).0, 1.0);
}

/// 提供器：按 key 生成 entry。
#[test]
fn entry_provider_builds_entries() {
    let provider = entry_provider(|k: &Route| entry(k.clone(), NavMetadata::new()));
    let e = provider.provide(&Route::Detail(42));
    assert_eq!(e.key, Route::Detail(42));
    let _ = EntryProvider::new(|k: &Route| entry(k.clone(), NavMetadata::new()));
}

/// 返回分发基线：本测试二进制内无 NavDisplay 登记返回项 → 未消费。
#[test]
fn dispatch_back_no_registrations() {
    assert!(!dispatch_back());
}

/// `Scene::new` 元数据默认取最后一个 entry，可覆盖。
#[test]
fn scene_metadata_defaults_to_last_entry() {
    let entries = vec![
        entry(Route::Home, NavMetadata::new()),
        entry(Route::Detail(5), transition_metadata(NavTransition::scale())),
    ];
    let keys = entries.iter().map(|e| e.key.clone()).collect::<Vec<_>>();
    let scene = Scene::new(entries, move || {
        let _ = keys;
    });
    assert_eq!(scene.metadata.get(&TRANSITION_KEY).unwrap().kind, NavTransitionKind::Scale);
}
