//! 回归用例：非移动平台滚动条（内容溢出时显示 + 拖拽改变滚动位置）。

use compose::foundation::Constraints;
use compose::foundation::Color;
use compose::layout::{
    create_root_node, draw_tree, hit_test, perform_layout, dispatch_scrollbar_down,
    scrollbar_end_global, scrollbar_move_global, Alignment, Arrangement, CrossAxisAlignment,
    DrawCmd, Modifier, NodeRef, TextStyle,
};
use compose::material::{ColorScheme, MaterialTheme};

/// 当前主题下滚动条轨道/滑块的预期配色（与渲染层一致：on_surface 的 alpha）。
fn expected() -> (Color, Color) {
    let c = ColorScheme::light().on_surface;
    (c.with_alpha(0.16), c.with_alpha(0.42))
}
use compose::runtime::{Composition, Composer};
use compose_material::{Text, VerticalScroll};

/// 组装一个纵向滚动容器（指定行数与视口高度），返回 root。
fn setup(rows: usize, viewport_h: f32) -> NodeRef {
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        MaterialTheme(ColorScheme::light(), move || {
            VerticalScroll(Modifier::new().fill_max_width().height(viewport_h),
                Arrangement::Start,
                CrossAxisAlignment::Stretch,
                move || {
                    for i in 0..rows {
                        Text(format!("Row {i}"),
                            TextStyle::new(),
                            Modifier::new().height(20.0),
                        );
                    }
                },
            );
        });
    });
    root
}

/// 取滚动条滑块（特定配色 FillRRect）的 y。
fn scrollbar_thumb_y(cmds: &[DrawCmd]) -> Option<f32> {
    let thumb = expected().1;
    cmds.iter().find_map(|c| match c {
        DrawCmd::FillRRect { color, y, .. } if *color == thumb => Some(*y),
        _ => None,
    })
}

#[test]
fn scrollbar_shown_when_content_overflows() {
    let root = setup(20, 100.0); // 20×20=400 > 100 视口 → 溢出
    perform_layout(root.clone(), Constraints::tight(300.0, 400.0));
    let cmds = draw_tree(root.clone());
    let (track, thumb) = expected();
    assert!(
        cmds.iter().any(|c| matches!(c, DrawCmd::FillRRect { color, .. } if *color == track)),
        "溢出时应绘制滚动条轨道"
    );
    assert!(
        cmds.iter().any(|c| matches!(c, DrawCmd::FillRRect { color, .. } if *color == thumb)),
        "溢出时应绘制滚动条滑块"
    );
}

#[test]
fn no_scrollbar_when_content_fits() {
    let root = setup(2, 400.0); // 2×20=40 < 400 视口 → 不溢出
    perform_layout(root.clone(), Constraints::tight(300.0, 400.0));
    let cmds = draw_tree(root.clone());
    let (track, thumb) = expected();
    assert!(
        !cmds.iter().any(|c| matches!(c, DrawCmd::FillRRect { color, .. } if *color == track)),
        "内容未溢出不应绘制滚动条轨道"
    );
    assert!(
        !cmds.iter().any(|c| matches!(c, DrawCmd::FillRRect { color, .. } if *color == thumb)),
        "内容未溢出不应绘制滚动条滑块"
    );
}

#[test]
fn scrollbar_drag_scrolls_content() {
    let root = setup(20, 100.0);
    perform_layout(root.clone(), Constraints::tight(300.0, 400.0));
    let ty0 = scrollbar_thumb_y(&draw_tree(root.clone())).expect("溢出时应有滑块");

    // 命中右下缘滚动条滑块（视口宽 300，右缘 strip 在 [288,300]）。
    // 点在轨道上现在会翻页，拖拽测试必须从滑块本身开始。
    let (target, _, _) = hit_test(root.clone(), 10.0, 10.0).expect("应命中列表内节点");
    let thumb_y = ty0 + 5.0;
    assert!(
        dispatch_scrollbar_down(target, 295.0, thumb_y),
        "滑块应命中并开启滚动条拖拽"
    );
    // 向下拖拽 100px：ratio = content/viewport = 400/100 = 4 → offset 400，钳到 300（最大）
    assert!(scrollbar_move_global(295.0, thumb_y + 100.0), "拖拽应被消费");
    assert!(scrollbar_end_global(), "抬起应结束拖拽");

    let ty1 = scrollbar_thumb_y(&draw_tree(root.clone())).expect("溢出时应有滑块");
    assert!(ty1 > ty0, "向下拖拽滑块应下移（ty0={ty0}, ty1={ty1}）");
}

#[test]
fn scrollbar_track_press_then_drag_scrolls() {
    let root = setup(20, 100.0);
    perform_layout(root.clone(), Constraints::tight(300.0, 400.0));
    let ty0 = scrollbar_thumb_y(&draw_tree(root.clone())).expect("溢出时应有滑块");

    let (target, _, _) = hit_test(root.clone(), 10.0, 10.0).expect("应命中列表内节点");
    // 点在 thumb 下方的轨道：先翻一屏，同时必须开启拖拽会话。
    let press_y = 80.0;
    assert!(
        dispatch_scrollbar_down(target, 295.0, press_y),
        "轨道按下应命中滚动条"
    );
    // 再拖 30px：ratio = 400/100 = 4 → offset 90+120=210（未到上限 300）。
    assert!(
        scrollbar_move_global(295.0, press_y + 30.0),
        "轨道按下后拖动应被消费"
    );
    assert!(scrollbar_end_global(), "抬起应结束拖拽");

    let ty1 = scrollbar_thumb_y(&draw_tree(root.clone())).expect("溢出时应有滑块");
    // 只翻页 offset=90 → thumb_y≈23.6；拖动生效 offset=210 → thumb_y≈52.4。
    assert!(
        ty1 > ty0 + 30.0,
        "轨道按下后继续拖动应额外滚动（ty0={ty0}, ty1={ty1}）"
    );
}

#[test]
fn scrollbar_track_click_with_outer_target_scrolls() {
    use compose::layout::{current_root, set_current_root};
    let root = setup(20, 100.0);
    perform_layout(root.clone(), Constraints::tight(300.0, 400.0));

    let prev = current_root();
    set_current_root(Some(root.clone()));
    let before = compose::layout::scroll_metrics(find_scroll(&root)).unwrap().0;
    // 把根当 target：hit_test 落在轨道空白区时常返回外层节点，
    // 上溯不到滚动容器，必须靠从根 DFS 的兜底命中。
    assert!(dispatch_scrollbar_down(root.clone(), 295.0, 80.0), "轨道空白区应命中滚动条");
    let after = compose::layout::scroll_metrics(find_scroll(&root)).unwrap().0;
    let _ = scrollbar_end_global();
    set_current_root(prev);
    assert!(after > before, "轨道点击应翻页（{before} -> {after}）");
}

fn find_scroll(root: &NodeRef) -> NodeRef {
    fn dfs(id: NodeRef) -> Option<NodeRef> {
        let (has, kids): (bool, Vec<NodeRef>) = compose::runtime::with_runtime(|_rt| {
            let h = id.clone();
            let n = h.borrow();
            (n.scroll.is_some(), n.children.iter().map(|c| c.id()).collect())
        });
        if has { Some(id) } else { kids.into_iter().find_map(dfs) }
    }
    dfs(root.clone()).expect("应找到滚动节点")
}

#[test]
fn scrollbar_thumb_ends_are_draggable() {
    let root = setup(20, 100.0);
    perform_layout(root.clone(), Constraints::tight(300.0, 400.0));
    let cmds = draw_tree(root.clone());
    let thumb_color = expected().1;
    let (tx, ty, tw, th) = cmds.iter().find_map(|c| match c {
        DrawCmd::FillRRect { color, x, y, w, h, .. } if *color == thumb_color => {
            Some((*x, *y, *w, *h))
        }
        _ => None,
    }).expect("溢出时应有滑块");

    // 拇指是圆角胶囊：顶/底端头的圆角处也必须能拖，不能被判成轨道翻页。
    for (label, px, py) in [
        ("顶缘", tx + tw / 2.0, ty + 1.0),
        ("底缘", tx + tw / 2.0, ty + th - 1.0),
        ("左缘", tx + 0.5, ty + th / 2.0),
        ("右缘", tx + tw - 0.5, ty + th / 2.0),
    ] {
        let (target, _, _) = hit_test(root.clone(), px, py).expect("应命中滚动条");
        assert!(dispatch_scrollbar_down(target, px, py), "{label} 应开启拖拽");
        assert!(scrollbar_move_global(px, py + 8.0), "{label} 拖动应被消费");
        assert!(scrollbar_end_global());
    }
}

#[test]
fn scrollbar_strip_right_edge_is_hittable() {
    use compose::layout::{current_root, set_current_root};
    let root = setup(20, 100.0);
    perform_layout(root.clone(), Constraints::tight(300.0, 400.0));
    let ty = scrollbar_thumb_y(&draw_tree(root.clone())).expect("溢出时应有滑块");
    let prev = current_root();
    set_current_root(Some(root.clone()));
    // 视口宽 300：轨道视觉右缘在 298，节点右缘在 300。
    // 用根当 target 模拟 hit_test 落空，最右两像素也必须能开启拖拽。
    assert!(
        dispatch_scrollbar_down(root.clone(), 299.0, ty + 2.0),
        "滚动条最右缘应命中"
    );
    assert!(scrollbar_end_global());

    // 容器右边还有一段空白外边距，视觉上仍属于滚动条区，也应能开启拖拽。
    assert!(
        dispatch_scrollbar_down(root.clone(), 320.0, ty + 2.0),
        "滚动容器右侧空白区应命中"
    );
    assert!(scrollbar_end_global());
    set_current_root(prev);
}

/// 复现 story「无显式高度、由父级约束」的嵌套滚动场景。
#[test]
fn scrollbar_in_nested_bounded_column() {
    use compose::layout::{Box, Column, Row};
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        MaterialTheme(ColorScheme::light(), move || {
            Column(Modifier::new().fill_max_size(),
                Arrangement::Start,
                CrossAxisAlignment::Stretch,
                move || {
                    // 模拟 story 的外层 Box(weight(1,true)) + 内 Column(fill_max_size) + Row(fill_max_size)
                    Box(Modifier::new().weight(1.0, true),
                        Alignment::TopStart,
                        move || {
                            Column(Modifier::new().fill_max_size(),
                                Arrangement::Start,
                                CrossAxisAlignment::Stretch,
                                move || {
                                    Row(Modifier::new().fill_max_size(),
                                        Arrangement::Start,
                                        CrossAxisAlignment::Stretch,
                                        move || {
                                            Column(Modifier::new().width(220.0).fill_max_height(),
                                                Arrangement::Start,
                                                CrossAxisAlignment::Stretch,
                                                move || {
                                                    Text("sidebar", TextStyle::new(), Modifier::new());
                                                },
                                            );
                                            VerticalScroll(Modifier::new().weight(1.0, true).fill_max_height().padding_hv(16.0, 12.0),
                                                Arrangement::Start,
                                                CrossAxisAlignment::Stretch,
                                                move || {
                                                    for i in 0..40 {
                                                        Text(format!("Row {i}"), TextStyle::new(), Modifier::new().height(30.0));
                                                    }
                                                },
                                            );
                                        },
                                    );
                                },
                            );
                        },
                    );
                },
            );
        });
    });
    perform_layout(root.clone(), Constraints::tight(600.0, 500.0));
    let cmds = draw_tree(root.clone());
    let thumb = expected().1;
    let has = cmds.iter().any(|c| matches!(c, DrawCmd::FillRRect { color, .. } if *color == thumb));
    println!("NESTED thumb present = {}", has);
    assert!(has, "嵌套受约束高度下溢出应显示滚动条");
}
