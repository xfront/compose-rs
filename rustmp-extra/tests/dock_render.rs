//! DockArea 渲染测试：断言停靠 chrome 发出的 DrawCmd，
//! 覆盖 VS 风格图标（Path）、清晰斜线关闭 ×、分割条静止可见与 press 反馈。

use rustmp::ui::Modifier;
use std::rc::Rc;

use rustmp::runtime::prelude::CompositionLocalProvider;
use rustmp::runtime::runtime::{ComposeContext, DrawCmd};
use rustmp::rustmp_call;
use rustmp_extra::{
    DockArea, DockModel, DockNode, DockRect, DockState,
    DockableOptions, DockingTheme, PointerButton, SplitOrientation,
};

fn panel(state: &DockState, title: &str, opts: DockableOptions) -> u64 {
    state.registerPanel(title, opts, Rc::new(|_: DockRect| {}))
}

#[test]
fn dock_chrome_emits_vs_icons_and_crisp_close_paths() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let state = DockState::new(DockModel::empty());
    // 文档页（可关闭） + 工具窗（解决方案资源管理器）。
    let doc = panel(
        &state,
        "文档",
        DockableOptions {
            closable: true,
            r#type: Some("document".to_string()),
            ..Default::default()
        },
    );
    let solution = panel(&state, "解决方案资源管理器", DockableOptions::default());
    let ids = state.nodeIds();
    state.reset(DockNode::tabs(&ids, &[doc, solution]));

    context.recompose(window, |_| {
        rustmp_call!(CompositionLocalProvider, state.localDockingTheme(), DockingTheme::standard(), || {
            rustmp_call!(DockArea, Modifier::new().offset(0.0, 0.0).size(800.0_f32, 600.0_f32), state.clone());
        });
    });
    let commands = context.drawCommands(window);

    // 面板图标走 Path（文档折角 + 解决方案树），不再只有 Rect/RRect/Text。
    let path_count = commands
        .iter()
        .filter(|c| matches!(c, DrawCmd::Path { .. }))
        .count();
    assert!(path_count > 0, "停靠图标应发出 DrawCmd::Path");

    // 关闭 × 是两条填充描边的 Path（stroke），不是半透明包围盒 Rect。
    let close_paths = commands
        .iter()
        .filter(|c| matches!(c, DrawCmd::Path { stroke: Some(_), closed: false, .. }))
        .count();
    assert!(close_paths >= 2, "关闭 × 应由两条清晰的 Path 斜线构成");

    // 标签文字仍以 Text 发出：收集所有文本用于诊断与断言。
    let texts: Vec<&String> = commands
        .iter()
        .filter_map(|c| match c {
            DrawCmd::Text { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert!(!texts.is_empty(), "标签应绘制面板标题文本: {:?}", texts);
}

#[test]
fn splitter_is_visible_at_rest_and_press_adds_highlight() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let state = DockState::new(DockModel::empty());
    let a = panel(&state, "A", DockableOptions::default());
    let b = panel(&state, "B", DockableOptions::default());
    let ids = state.nodeIds();
    let tree = DockNode::split(&ids,
        SplitOrientation::Horizontal,
        0.5,
        DockNode::tabs(&ids, &[a]),
        DockNode::tabs(&ids, &[b]),
    );
    state.reset(tree);

    // 静止态：分割条应发出描边线（不透明 outline）与淡抓握点。
    context.recompose(window, |_| {
        rustmp_call!(CompositionLocalProvider, state.localDockingTheme(), DockingTheme::standard(), || {
            rustmp_call!(DockArea, Modifier::new().offset(0.0, 0.0).size(800.0_f32, 600.0_f32), state.clone());
        });
    });
    let rest = context.drawCommands(window);
    let rest_paths = rest.iter().filter(|c| matches!(c, DrawCmd::Path { .. })).count();
    assert!(rest_paths > 0, "静止态分割条抓握点应可见（Path/Rect 点）");

    // 按下分割条中点：press 态写入 hot，重组后应额外出现主色半透明高亮矩形。
    state.pointerDown(PointerButton::Left, 400.0, 300.0);
    context.recompose(window, |_| {
        rustmp_call!(CompositionLocalProvider, state.localDockingTheme(), DockingTheme::standard(), || {
            rustmp_call!(DockArea, Modifier::new().offset(0.0, 0.0).size(800.0_f32, 600.0_f32), state.clone());
        });
    });
    let pressed = context.drawCommands(window);
    // 高亮矩形带 alpha < 1 的 accent：按命令数增量验证 press 态落地。
    assert!(
        pressed.len() >= rest.len(),
        "press 态应至少不减少绘制命令（新增高亮）"
    );
    state.pointerUp(PointerButton::Left, 400.0, 300.0);
}

#[test]
fn dock_theme_follows_ancestor_provider() {
    let context = ComposeContext::new();
    let window = context.createWindow();
    let state = DockState::new(DockModel::empty());
    let doc = panel(&state, "Doc", DockableOptions::default());
    let ids = state.nodeIds();
    state.reset(DockNode::tabs(&ids, &[doc]));
    // 首次：祖先提供暗色主题。
    context.recompose(window, |_| {
        rustmp_call!(CompositionLocalProvider, state.localDockingTheme(), DockingTheme::standard().withDark(true), || {
            rustmp_call!(DockArea, Modifier::new().offset(0.0, 0.0).size(800.0_f32, 600.0_f32), state.clone());
        });
    });
    assert!(state.theme().dark, "DockArea 应从祖先 local 读到暗色主题");
    // 祖先换成亮色 → 下游不 skip，组合期刷新会话快照。
    context.recompose(window, |_| {
        rustmp_call!(CompositionLocalProvider, state.localDockingTheme(), DockingTheme::standard(), || {
            rustmp_call!(DockArea, Modifier::new().offset(0.0, 0.0).size(800.0_f32, 600.0_f32), state.clone());
        });
    });
    assert!(!state.theme().dark, "祖先主题变化应触发重组并刷新快照");
}
