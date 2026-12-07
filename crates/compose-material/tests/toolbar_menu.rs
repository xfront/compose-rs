//! 回归：工具栏动作下拉菜单（普通 / AutoHideToolbar）与多层浮层 API。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use compose::foundation::{Color, Constraints};
use compose::layout::{
    Alignment, Arrangement, Clickable, CrossAxisAlignment, DrawCmd, Modifier, NodeRef, Row, Spacer,
    TextStyle,
    create_root_node, dispatch_click_at, dispatch_hover_at, dispatch_hover_left, dispatch_press_down,
    dispatch_press_up, dispatch_scroll, draw_tree, hit_test, node_abs_rect, perform_layout,
    set_viewport,
};
use compose::material::{ColorScheme, IconName, MaterialTheme};
use compose::runtime::{Composition, MutableState, Recomposer, advance_frame, mutable_state_of, remember, with_runtime};
use compose_material::{
    AppBarAction, AutoHideToolbar, OverlayHost, Text, Toolbar, ToolbarEx, VerticalScroll,
    close_top_overlay, open_overlay,
};

const W: f32 = 400.0;
const H: f32 = 600.0;
const SHELL_BG: Color = Color::rgb(0.2, 0.2, 0.2);

fn pump(root: NodeRef, frames: usize) {
    for _ in 0..frames {
        advance_frame(1.0 / 60.0);
        Recomposer::recompose_pending();
        perform_layout(root.clone(), Constraints::tight(W, H));
    }
}

fn scroll_nodes() -> Vec<NodeRef> {
    with_runtime(|rt| {
        rt.all_nodes()
            .filter(|n| n.borrow().scroll.as_ref().map(|s| s.vertical).unwrap_or(false))
            .cloned()
            .collect()
    })
}

fn clickable_nodes() -> Vec<NodeRef> {
    with_runtime(|rt| {
        rt.all_nodes()
            .filter(|n| n.borrow().on_click.is_some())
            .cloned()
            .collect()
    })
}

fn shell_heights(cmds: &[DrawCmd]) -> Vec<f32> {
    cmds.iter()
        .filter_map(|c| match c {
            DrawCmd::FillRect { h, color, .. } if *color == SHELL_BG => Some(*h),
            _ => None,
        })
        .collect()
}

fn boot(toolbar: impl Fn() + 'static) -> NodeRef {
    set_viewport(W, H);
    let toolbar = Rc::new(toolbar);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    let t_host = toolbar.clone();
    comp.set_content(move || {
        let t_theme = t_host.clone();
        MaterialTheme(ColorScheme::light(), move || {
            let t_overlay = t_theme.clone();
            OverlayHost(Modifier::new().fill_max_size(), move || {
                let t_row = t_overlay.clone();
                Row(
                    Modifier::new().fill_max_size(),
                    Arrangement::Start,
                    CrossAxisAlignment::Start,
                    move || t_row(),
                );
            });
        });
    });
    perform_layout(root.clone(), Constraints::tight(W, H));
    pump(root.clone(), 20);
    root
}

#[test]
fn toolbar_menu_opens_selects_and_closes() {
    let picked = Rc::new(RefCell::new(None::<usize>));
    let slot = picked.clone();
    let root = boot(move || {
        let slot = slot.clone();
        Toolbar(
            vec![
                AppBarAction::new(IconName::Save, || {}),
                AppBarAction::with_menu(
                    IconName::Menu,
                    vec!["新建".into(), "打开".into()],
                    move |i| *slot.borrow_mut() = Some(i),
                ),
            ],
            Modifier::new().fill_max_width(),
        );
    });

    assert!(scroll_nodes().is_empty(), "前置：未打开菜单时不应有面板");
    // 第二动作中心：padding 4 + 40 * 1 + 20 = 64；y = 22。
    let target = hit_test(root.clone(), 64.0, 22.0).unwrap().0;
    assert!(dispatch_click_at(target, 64.0, 22.0), "菜单动作应可点击");
    pump(root.clone(), 20);
    let panels = scroll_nodes();
    assert_eq!(panels.len(), 1, "点击菜单动作后应弹出一个浮层面板");

    // 菜单项节点：on_click 且不在工具栏条带内（面板从 y=44+4 开始）。
    let mut items: Vec<(NodeRef, f32, f32)> = clickable_nodes()
        .into_iter()
        .map(|id| {
            let (x, y, w, h) = node_abs_rect(id.clone());
            (id, x + w * 0.5, y + h * 0.5)
        })
        .filter(|(_, _, y)| *y > 48.0)
        .collect();
    items.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
    assert!(!items.is_empty(), "面板里应有可点菜单项");
    let (_, ix, iy) = items[0];
    let item_target = hit_test(root.clone(), ix, iy).unwrap().0;
    dispatch_click_at(item_target, ix, iy);
    pump(root, 20);
    assert_eq!(*picked.borrow(), Some(0), "菜单项回调应带上正确下标");
    assert!(scroll_nodes().is_empty(), "选中后菜单应关闭");
}

#[test]
fn auto_hide_toolbar_keeps_expanded_while_menu_open() {
    let hidden: Rc<RefCell<Option<MutableState<bool>>>> = Rc::new(RefCell::new(None));
    let slot = hidden.clone();
    let root = boot(move || {
        let slot = slot.clone();
        MaterialTheme(ColorScheme::light(), move || {
            let h = remember(|| mutable_state_of(false));
            *slot.borrow_mut() = Some(h);
            AutoHideToolbar(h, 48.0, Modifier::new().background(SHELL_BG, 0.0), move || {
                Toolbar(
                    vec![
                        AppBarAction::new(IconName::Home, || {}),
                        AppBarAction::with_menu(
                            IconName::Menu,
                            vec!["文件".into(), "编辑".into()],
                            |_| {},
                        ),
                    ],
                    Modifier::new().fill_max_width(),
                );
            });
        });
    });
    let h = hidden.borrow().unwrap();
    pump(root.clone(), 20);

    // 悬停进入再离开：启动 2s 收回倒计时。
    let target = hit_test(root.clone(), 20.0, 5.0).unwrap().0;
    dispatch_hover_at(target);
    dispatch_hover_left();
    // 菜单展开期间即使超过 2s，工具条也必须保持展开。
    let target = hit_test(root.clone(), 64.0, 22.0).unwrap().0;
    dispatch_click_at(target, 64.0, 22.0);
    pump(root.clone(), 180);
    assert_eq!(scroll_nodes().len(), 1, "菜单应仍打开");
    assert!(
        shell_heights(&draw_tree(root.clone())).iter().any(|v| (*v - 48.0).abs() < 1.0),
        "菜单打开期间工具条不得自动收回"
    );

    // 点 scrim 关闭菜单：下一轮倒计时恢复，工具条最终收回 peek。
    let scrim = hit_test(root.clone(), 200.0, 300.0).unwrap().0;
    dispatch_click_at(scrim, 200.0, 300.0);
    pump(root.clone(), 20);
    assert!(scroll_nodes().is_empty(), "点 scrim 应关闭菜单");
    pump(root.clone(), 180);
    assert!(
        shell_heights(&draw_tree(root.clone())).iter().any(|v| *v < 4.0),
        "菜单关闭后应恢复 2s 自动收回"
    );
    let _ = h;
}

#[test]
fn nested_overlays_close_top_first() {
    set_viewport(W, H);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        MaterialTheme(ColorScheme::light(), move || {
            OverlayHost(Modifier::new().fill_max_size(), move || {
                Text("ROOT", TextStyle::new().size(12.0), Modifier::new());
            });
        });
    });
    perform_layout(root.clone(), Constraints::tight(W, H));

    // 第一层：点击区域，点击后再开第二层。
    open_overlay(|| {
        compose::layout::Clickable(
            Modifier::new().offset(20.0, 100.0).size(140.0, 40.0).no_indication(),
            || {
                open_overlay(|| {
                    Text("LEVEL2", TextStyle::new().size(16.0), Modifier::new().offset(20.0, 200.0));
                });
            },
            || {
                Text("LEVEL1", TextStyle::new().size(16.0), Modifier::new().offset(20.0, 100.0));
            },
        );
    });
    pump(root.clone(), 20);
    let target = hit_test(root.clone(), 90.0, 120.0).unwrap().0;
    assert!(dispatch_click_at(target, 90.0, 120.0), "第一层浮层应可点击");
    pump(root.clone(), 20);
    assert!(close_top_overlay(), "应能关闭最上层（第二层）");
    pump(root.clone(), 10);
    assert!(
        hit_test(root.clone(), 90.0, 120.0).is_some(),
        "第一层仍在（关闭顶层不得连带关掉父层）"
    );
    assert!(close_top_overlay(), "再关一次应关掉第一层");
    pump(root.clone(), 10);
    assert!(!close_top_overlay(), "所有浮层已关完");
}

/// 两层滚动后，浮层面板必须锚定到锚点的**可见**位置（扣掉两层 scroll offset），
/// 而不是裸布局坐标；否则会出现「下拉菜单停在未滚动位置」的错位。
#[test]
fn menu_anchor_follows_nested_scroll_offsets() {
    set_viewport(W, H);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    let outer_slot: Rc<RefCell<Option<NodeRef>>> = Rc::new(RefCell::new(None));
    let inner_slot: Rc<RefCell<Option<NodeRef>>> = Rc::new(RefCell::new(None));
    let (o, i) = (outer_slot.clone(), inner_slot.clone());
    comp.set_content(move || {
        let (o, i) = (o.clone(), i.clone());
        MaterialTheme(ColorScheme::light(), move || {
            let (o, i) = (o.clone(), i.clone());
            OverlayHost(Modifier::new().fill_max_size(), move || {
                let i_inner = i.clone();
                let outer = VerticalScroll(
                    Modifier::new().fill_max_size(),
                    Arrangement::Start,
                    CrossAxisAlignment::Stretch,
                    move || {
                        Spacer(Modifier::new().height(80.0));
                        let inner = VerticalScroll(
                            Modifier::new().fill_max_width().height(300.0),
                            Arrangement::Start,
                            CrossAxisAlignment::Stretch,
                            move || {
                                Spacer(Modifier::new().height(100.0));
                                Toolbar(
                                    vec![
                                        AppBarAction::new(IconName::Save, || {}),
                                        AppBarAction::with_menu(
                                            IconName::Menu,
                                            vec!["文件".into()],
                                            |_| {},
                                        ),
                                    ],
                                    Modifier::new().fill_max_width(),
                                );
                                Spacer(Modifier::new().height(600.0));
                            },
                        );
                        *i_inner.borrow_mut() = Some(inner);
                        Spacer(Modifier::new().height(600.0));
                    },
                );
                *o.borrow_mut() = Some(outer);
            });
        });
    });
    perform_layout(root.clone(), Constraints::tight(W, H));
    pump(root.clone(), 10);
    dispatch_scroll(outer_slot.borrow().clone(), 40.0);
    dispatch_scroll(inner_slot.borrow().clone(), 60.0);
    pump(root.clone(), 10);

    // 两层滚动合计 100：工具条可见 y = 80+100−100 = 80，动作中心 y≈102。
    let target = hit_test(root.clone(), 64.0, 102.0).unwrap().0;
    dispatch_click_at(target, 64.0, 102.0);
    pump(root, 20);
    let after = scroll_nodes();
    // 对象图下重组会生成新的 NodeRef，不能靠「旧集合里没有」识别新增浮层；
    // 菜单面板是三层竖向滚动容器里 y 最大的那个（外层 0、内层 40、面板 ≈126）。
    let panel = after
        .into_iter()
        .max_by(|a, b| {
            node_abs_rect(a.clone())
                .1
                .total_cmp(&node_abs_rect(b.clone()).1)
        })
        .expect("应新增一个菜单面板滚动节点");
    let (_, py, _, _) = node_abs_rect(panel);
    // 锚点是 40px 图标节点（工具条 44px 高、上下各留 2px），可见下沿 = 80+2+40=122，+4 gap=126。
    assert!(
        (py - 126.0).abs() < 1.5,
        "菜单面板应落在可见锚点下沿 +4（期望 y≈126，实际 {py}）"
    );
}

#[test]
fn toolbar_ex_hosts_arbitrary_children() {
    let tapped = Rc::new(Cell::new(0));
    let slot = tapped.clone();
    let root = boot(move || {
        let slot = slot.clone();
        ToolbarEx(
            vec![AppBarAction::new(IconName::Save, || {})],
            Modifier::new().fill_max_width(),
            move || {
                Text(
                    "EXTRA",
                    TextStyle::new().size(12.0),
                    Modifier::new(),
                );
                let slot = slot.clone();
                Clickable(
                    Modifier::new().size(40.0, 40.0),
                    move || slot.set(slot.get() + 1),
                    || {},
                );
            },
        );
    });
    // 第一个动作占 x=4..44；其后带 on_click 的节点就是自定义子控件。
    let child = clickable_nodes()
        .into_iter()
        .filter_map(|id| {
            let (x, y, w, h) = node_abs_rect(id.clone());
            (x >= 44.0 && y < 44.0).then_some((id, x + w * 0.5, y + h * 0.5))
        })
        .next()
        .expect("ToolbarEx 应组合出自定义可点击子控件");
    let target = hit_test(root, child.1, child.2).unwrap().0;
    assert!(
        dispatch_click_at(target, child.1, child.2),
        "自定义子控件应可点击"
    );
    assert_eq!(tapped.get(), 1, "ToolbarEx 的子控件回调应正常触发");
}

fn press(root: NodeRef, x: f32, y: f32) -> bool {
    let Some((target, _, _)) = hit_test(root.clone(), x, y) else {
        return false;
    };
    if !dispatch_press_down(target, x, y) {
        return false;
    }
    // 模拟 GUI 中 down/up 之间跨越若干帧（悬停/动画重组）。
    pump(root.clone(), 10);
    let Some((up_target, _, _)) = hit_test(root, x, y) else {
        return false;
    };
    dispatch_press_up(Some((up_target, 0.0, 0.0)), x, y)
}

#[test]
fn toolbar_menu_reopens_and_other_actions_work_while_menu_open() {
    let taps = Rc::new(Cell::new(0));
    let slot = taps.clone();
    let root = boot(move || {
        let slot = slot.clone();
        Toolbar(
            vec![
                AppBarAction::new(IconName::Save, move || slot.set(slot.get() + 1)),
                AppBarAction::with_menu(
                    IconName::Menu,
                    vec!["新建".into(), "打开".into()],
                    |_| {},
                ),
            ],
            Modifier::new().fill_max_width(),
        );
    });

    // 打开菜单（第二动作中心 x=64,y=22）。
    assert!(press(root.clone(), 64.0, 22.0), "第一次点击应结算到菜单动作");
    pump(root.clone(), 20);
    assert_eq!(scroll_nodes().len(), 1, "菜单应打开");

    // 菜单打开时点击第一个普通动作：仍应可点击。
    assert!(press(root.clone(), 24.0, 22.0), "菜单打开时其它动作仍应可点击");
    pump(root.clone(), 20);
    assert_eq!(taps.get(), 1, "普通动作回调应在菜单打开时生效");

    // 再次点击菜单动作：toggle 关闭。
    assert!(press(root.clone(), 64.0, 22.0), "第二次点击菜单动作应可结算");
    pump(root, 20);
    assert!(scroll_nodes().is_empty(), "重复点击应关闭菜单");
}

#[test]
fn scaffold_autohide_menu_select_then_reopen() {
    use compose_material::{AutoHideToolbar, Scaffold};

    let picked = Rc::new(RefCell::new(Vec::<usize>::new()));
    let slot = picked.clone();
    let root = boot(move || {
        let slot = slot.clone();
        MaterialTheme(ColorScheme::light(), move || {
            let hidden = remember(|| mutable_state_of(false));
            let slot = slot.clone();
            OverlayHost(Modifier::new().fill_max_size(), move || {
                let slot = slot.clone();
                Scaffold(
                    Modifier::new().fill_max_size().background(SHELL_BG, 0.0),
                    None,
                    None,
                    Some(Box::new(move || {
                        let slot = slot.clone();
                        AutoHideToolbar(
                            hidden,
                            48.0,
                            Modifier::new(),
                            move || {
                                let slot = slot.clone();
                                Toolbar(
                                    vec![
                                        AppBarAction::with_menu(
                                            IconName::Menu,
                                            vec!["自适应".into(), "拉伸".into()],
                                            move |i| slot.borrow_mut().push(i),
                                        ),
                                        AppBarAction::new(IconName::Save, || {}),
                                    ],
                                    Modifier::new().fill_max_width(),
                                );
                            },
                        );
                    })),
                    || {},
                );
            });
        });
    });

    for round in 0..3 {
        assert!(press(root.clone(), 24.0, 22.0), "第 {round} 轮：菜单动作应可点击");
        pump(root.clone(), 20);
        assert_eq!(scroll_nodes().len(), 1, "第 {round} 轮：菜单应弹出");

        let mut items: Vec<(f32, f32)> = clickable_nodes()
            .into_iter()
            .map(|id| {
                let (x, y, w, h) = node_abs_rect(id);
                (x + w * 0.5, y + h * 0.5)
            })
            .filter(|(_, y)| *y > 52.0)
            .collect();
        items.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let (ix, iy) = items[0];
        let target = hit_test(root.clone(), ix, iy).unwrap().0;
        assert!(
            dispatch_click_at(target, ix, iy),
            "第 {round} 轮：菜单项应可点击"
        );
        pump(root.clone(), 20);
        assert_eq!(picked.borrow().len(), round + 1, "第 {round} 轮：菜单项回调应生效");
        assert!(scroll_nodes().is_empty(), "第 {round} 轮：选中后菜单应关闭");
    }
}

#[test]
fn menu_stays_clickable_under_high_frequency_recompose() {
    use compose_material::{AutoHideToolbar, Scaffold};

    let frame = Rc::new(RefCell::new(0u32));
    let frame_slot = frame.clone();
    let picked = Rc::new(RefCell::new(Vec::<usize>::new()));
    let slot = picked.clone();
    let root = boot(move || {
        let slot = slot.clone();
        let frame = frame_slot.clone();
        MaterialTheme(ColorScheme::light(), move || {
            let hidden = remember(|| mutable_state_of(false));
            let slot = slot.clone();
            let frame = frame.clone();
            OverlayHost(Modifier::new().fill_max_size(), move || {
                let slot = slot.clone();
                let frame = frame.clone();
                Scaffold(
                    Modifier::new().fill_max_size().background(SHELL_BG, 0.0),
                    None,
                    None,
                    Some(Box::new(move || {
                        let slot = slot.clone();
                        let frame = frame.clone();
                        AutoHideToolbar(hidden, 48.0, Modifier::new(), move || {
                            let slot = slot.clone();
                            let frame = frame.clone();
                            // 模拟 body 每帧写的视频帧 state：toolbar scope 也读它，
                            // 于是菜单打开期间 toolbar/scroll 每帧重组。
                            let _f = frame.borrow().clone();
                            Toolbar(
                                vec![
                                    AppBarAction::with_menu(
                                        IconName::Menu,
                                        vec!["自适应".into(), "拉伸".into()],
                                        move |i| slot.borrow_mut().push(i),
                                    ),
                                    AppBarAction::new(IconName::Save, || {}),
                                ],
                                Modifier::new().fill_max_width(),
                            );
                        });
                    })),
                    || {},
                );
            });
        });
    });

    // 打开菜单
    assert!(press(root.clone(), 24.0, 22.0), "菜单动作应可点击");
    pump(root.clone(), 20);
    assert_eq!(scroll_nodes().len(), 1, "菜单应弹出");

    // 模拟 30fps 视频帧：菜单打开期间持续重组
    for _ in 0..10 {
        *frame.borrow_mut() += 1;
        pump(root.clone(), 2);
    }

    // 菜单项仍应可点
    let mut items: Vec<(f32, f32)> = clickable_nodes()
        .into_iter()
        .map(|id| { let (x, y, w, h) = node_abs_rect(id); (x + w * 0.5, y + h * 0.5) })
        .filter(|(_, y)| *y > 52.0)
        .collect();
    items.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
    assert!(!items.is_empty(), "高频重组后菜单项仍存在");
    let (ix, iy) = items[0];
    // 用完整 down/up（中间跨帧 + 继续高频重组），最接近真实 GUI 时序。
    let down = hit_test(root.clone(), ix, iy).unwrap().0;
    assert!(dispatch_press_down(down, ix, iy), "菜单项 press-down 应命中");
    for _ in 0..5 {
        *frame.borrow_mut() += 1;
        pump(root.clone(), 2);
    }
    let up = hit_test(root.clone(), ix, iy).unwrap().0;
    assert!(
        dispatch_press_up(Some((up, 0.0, 0.0)), ix, iy),
        "高频重组后菜单项 press-up 应结算为点击"
    );
    pump(root, 20);
    assert_eq!(picked.borrow().len(), 1, "高频重组后菜单回调应生效");
}

#[test]
fn scaffold_autohide_menu_state_change_then_reopen() {
    use compose_material::{AutoHideToolbar, Scaffold};

    let picked = Rc::new(RefCell::new(Vec::<usize>::new()));
    let slot = picked.clone();
    let root = boot(move || {
        let slot = slot.clone();
        MaterialTheme(ColorScheme::light(), move || {
            let hidden = remember(|| mutable_state_of(false));
            let slot = slot.clone();
            OverlayHost(Modifier::new().fill_max_size(), move || {
                let slot = slot.clone();
                Scaffold(
                    Modifier::new().fill_max_size().background(SHELL_BG, 0.0),
                    None,
                    None,
                    Some(Box::new(move || {
                        let slot = slot.clone();
                        AutoHideToolbar(hidden, 48.0, Modifier::new(), move || {
                            let slot = slot.clone();
                            // 关键：菜单回调写 compose state，且 toolbar 读取它 ⇒ 重组
                            let quality = remember(|| mutable_state_of(0usize));
                            let _current = quality.get();
                            let q = quality;
                            let slots = slot.clone();
                            Toolbar(
                                vec![
                                    AppBarAction::with_menu(
                                        IconName::Menu,
                                        vec!["自适应".into(), "拉伸".into()],
                                        move |i| {
                                            slots.borrow_mut().push(i);
                                            q.set(i);
                                        },
                                    ),
                                    AppBarAction::new(IconName::Save, || {}),
                                ],
                                Modifier::new().fill_max_width(),
                            );
                        });
                    })),
                    || {},
                );
            });
        });
    });

    for round in 0..3 {
        assert!(press(root.clone(), 24.0, 22.0), "第 {round} 轮：菜单动作应可点击");
        pump(root.clone(), 20);
        assert_eq!(scroll_nodes().len(), 1, "第 {round} 轮：菜单应弹出");

        let mut items: Vec<(f32, f32)> = clickable_nodes()
            .into_iter()
            .map(|id| {
                let (x, y, w, h) = node_abs_rect(id);
                (x + w * 0.5, y + h * 0.5)
            })
            .filter(|(_, y)| *y > 52.0)
            .collect();
        items.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let (ix, iy) = items[0];
        let target = hit_test(root.clone(), ix, iy).unwrap().0;
        assert!(dispatch_click_at(target, ix, iy), "第 {round} 轮：菜单项应可点击");
        pump(root.clone(), 20);
        assert_eq!(picked.borrow().len(), round + 1, "第 {round} 轮：菜单项回调应生效");
        assert!(scroll_nodes().is_empty(), "第 {round} 轮：选中后菜单应关闭");
    }
}

#[test]
fn labeled_quality_menu_open_then_all_controls_responsive() {
    use compose_material::{AutoHideToolbar, Scaffold};

    let taps = Rc::new(Cell::new(0));
    let slot = taps.clone();
    let root = boot(move || {
        let slot = slot.clone();
        MaterialTheme(ColorScheme::light(), move || {
            let hidden = remember(|| mutable_state_of(false));
            let slot = slot.clone();
            OverlayHost(Modifier::new().fill_max_size(), move || {
                let slot = slot.clone();
                Scaffold(
                    Modifier::new().fill_max_size().background(SHELL_BG, 0.0),
                    None,
                    None,
                    Some(Box::new(move || {
                        let slot = slot.clone();
                        AutoHideToolbar(hidden, 48.0, Modifier::new(), move || {
                            let slot = slot.clone();
                            Toolbar(
                                vec![
                                    AppBarAction::new(IconName::Pin, || {}),
                                    // 画质：labeled 菜单（与 viewer_app.rs 完全一致）
                                    AppBarAction::with_menu(
                                        IconName::Menu,
                                        vec!["自动".into(), "高清".into()],
                                        |_| {},
                                    ).labeled(String::from("自动")),
                                    // 缩放：labeled 菜单
                                    AppBarAction::with_menu(
                                        IconName::Menu,
                                        vec!["自适应".into(), "拉伸".into()],
                                        |_| {},
                                    ).labeled(String::from("自适应")),
                                    AppBarAction::new(IconName::Camera, move || {
                                        slot.set(slot.get() + 1);
                                    }),
                                ],
                                Modifier::new().fill_max_width(),
                            );
                        });
                    })),
                    || {},
                );
            });
        });
    });

    // labeled pill 更宽：画质动作中心约 x=70，缩放约 x=150，截图约 x=230。
    assert!(press(root.clone(), 70.0, 22.0), "画质下拉应可点击");
    pump(root.clone(), 20);
    assert_eq!(scroll_nodes().len(), 1, "画质菜单应弹出");

    // 选中画质菜单项：rect=(44,58,44.6,48) 中心 ≈ (66, 82)
    assert!(press(root.clone(), 66.0, 82.0), "画质菜单项应可点击");
    pump(root.clone(), 20);
    assert!(scroll_nodes().is_empty(), "选中画质后菜单应关闭");

    // 关键：选中画质后，点击截图按钮（rect x=153..193），应响应。
    assert!(
        press(root.clone(), 173.0, 22.0),
        "选中画质后截图按钮应可结算（当前全失灵）"
    );
    pump(root, 20);
    assert_eq!(taps.get(), 1, "选中画质后其它控件应响应");
}

#[test]
fn toolbar_menu_select_then_reopen_full_cycle() {
    let picked = Rc::new(RefCell::new(Vec::<usize>::new()));
    let slot = picked.clone();
    let root = boot(move || {
        let slot = slot.clone();
        Toolbar(
            vec![
                AppBarAction::with_menu(
                    IconName::Menu,
                    vec!["自适应".into(), "拉伸".into()],
                    move |i| slot.borrow_mut().push(i),
                ),
                AppBarAction::new(IconName::Save, || {}),
            ],
            Modifier::new().fill_max_width(),
        );
    });

    for round in 0..3 {
        // 菜单动作中心 x=24,y=22（第一个动作）。
        assert!(
            press(root.clone(), 24.0, 22.0),
            "第 {round} 轮：菜单动作应可点击"
        );
        pump(root.clone(), 20);
        assert_eq!(scroll_nodes().len(), 1, "第 {round} 轮：菜单应弹出");

        // 点第一个菜单项（面板 y>48）。
        let mut items: Vec<(f32, f32)> = clickable_nodes()
            .into_iter()
            .map(|id| {
                let (x, y, w, h) = node_abs_rect(id);
                (x + w * 0.5, y + h * 0.5)
            })
            .filter(|(_, y)| *y > 48.0)
            .collect();
        items.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let (ix, iy) = items[0];
        let target = hit_test(root.clone(), ix, iy).unwrap().0;
        assert!(
            dispatch_click_at(target, ix, iy),
            "第 {round} 轮：菜单项应可点击"
        );
        pump(root.clone(), 20);
        assert_eq!(
            picked.borrow().len(),
            round + 1,
            "第 {round} 轮：菜单项回调应生效"
        );
        assert!(scroll_nodes().is_empty(), "第 {round} 轮：选中后菜单应关闭");
    }
}
