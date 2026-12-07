//! 虚拟列表回归：只组合可见区间、滚动切换区间、总尺寸恒定、keyed 状态隔离。

use std::cell::Cell;
use std::rc::Rc;

use compose::foundation::Constraints;
use compose::layout::{
    Alignment, DrawCmd, Modifier, create_root_node, dispatch_click_at, dispatch_scroll, draw_tree,
    perform_layout, scroll_metrics, set_viewport,
};
use compose::material::{ColorScheme, MaterialTheme};
use compose::runtime::{Composition, MutableState, Recomposer, advance_frame, mutable_state_of, remember};
use compose_material::{LazyColumn, LazyGrid, LazyRow, active_lazy};

fn boot(
    count: usize,
    extent: f32,
    vertical: bool,
) -> (compose::layout::NodeRef, Rc<Cell<usize>>, MutableState<usize>) {
    set_viewport(400.0, 200.0);
    let root = create_root_node(Alignment::TopStart);
    let composed = Rc::new(Cell::new(0usize));
    let c = composed.clone();
    let c1 = c.clone();
    let root_c = root.clone();
    let cap: Rc<Cell<Option<MutableState<usize>>>> = Rc::new(Cell::new(None));
    let cap2 = cap.clone();
    let comp = Composition::new(root);
    comp.set_content(move || {
        let c = c1.clone();
        let cap_c = cap2.clone();
        MaterialTheme(ColorScheme::light(), move || {
            let m = Modifier::new().width(300.0).height(200.0);
            let c = c.clone();
            let selected = remember(|| mutable_state_of(0usize));
            cap_c.set(Some(selected));
            let item = move |i: usize| {
                c.set(c.get() + 1);
                compose_material::Text(format!("I{i}"), compose::layout::TextStyle::new(), Modifier::new());
            };
            if vertical {
                LazyColumn(m, count, selected, extent, item);
            } else {
                LazyRow(m, count, selected, extent, item);
            }
        });
    });
    perform_layout(root_c.clone(), Constraints::tight(400.0, 300.0));
    advance_frame(1.0 / 60.0);
    Recomposer::recompose_pending();
    perform_layout(root_c.clone(), Constraints::tight(400.0, 300.0));
    let selected = cap.get().expect("应捕获 selected 状态");
    (root_c, composed, selected)
}

fn visible_items(root: compose::layout::NodeRef) -> Vec<usize> {
    draw_tree(root)
        .iter()
        .filter_map(|c| match c {
            DrawCmd::Text { text, .. } if text.starts_with('I') => {
                text[1..].parse::<usize>().ok()
            }
            _ => None,
        })
        .collect()
}

#[test]
fn lazy_column_only_composes_visible_items() {
    let count = 1000;
    let (root, composed, _selected) = boot(count, 40.0, true);
    let items = visible_items(root);
    assert!(!items.is_empty(), "应组合可见 item");
    assert!(items.len() < 20, "1000 项不应全量组合，实际绘制 {} 项", items.len());
    // 帧驱动只组合可见区间（含 overscan），累计组合数远小于 count。
    assert!(composed.get() < 30, "累计组合 {} 次，未做到按需", composed.get());
}

#[test]
fn lazy_column_scroll_switches_visible_range() {
    let count = 1000;
    let (root, _composed, _selected) = boot(count, 40.0, true);
    let before = visible_items(root.clone());
    let lo = *before.iter().min().unwrap();
    let hi = *before.iter().max().unwrap();

    let list_id = find_scroll_node(root.clone(), true);
    assert!(dispatch_scroll(Some(list_id), 400.0), "滚动应被消费");
    advance_frame(1.0 / 60.0);
    Recomposer::recompose_pending();
    perform_layout(root.clone(), Constraints::tight(400.0, 300.0));

    let after = visible_items(root);
    let lo2 = *after.iter().min().unwrap();
    assert!(lo2 > lo, "下滚后首项索引应增大: {lo} -> {lo2}");
    assert!(after.iter().all(|i| *i >= lo2 && *i <= lo2 + 15), "可见区间应紧凑");
    let _ = hi;
}

#[test]
fn lazy_column_total_extent_stays_constant() {
    let count = 1000;
    let (root, _composed, _selected) = boot(count, 40.0, true);
    let list_id = find_scroll_node(root, true);
    let (off, content, viewport) = scroll_metrics(list_id).expect("应有滚动指标");
    assert_eq!(off, 0.0);
    assert!((content - count as f32 * 40.0).abs() < 1.0, "总高度应为 count*extent: {content}");
    assert!(viewport > 0.0);
}

#[test]
fn lazy_row_only_composes_visible_items() {
    let (root, composed, _selected) = boot(1000, 60.0, false);
    let items = visible_items(root);
    assert!(!items.is_empty());
    assert!(items.len() < 20, "横向也应只组合可见项，实际 {} 项", items.len());
    assert!(composed.get() < 30);
}

#[test]
fn clicking_item_selects_and_highlights() {
    let (root, _composed, selected) = boot(1000, 40.0, true);
    assert_eq!(selected.get(), 0, "初始选中首项");
    let items = visible_items(root.clone());
    let target_i = items[1]; // 点第二个可见项（避免首项带来的视觉歧义）

    // 找到 I{target_i} 文本的绘制坐标，在其上点击（整行 on_click 沿祖先链命中）。
    let (x, y) = draw_tree(root.clone())
        .iter()
        .find_map(|c| match c {
            DrawCmd::Text { text, x, y, .. }
                if text == &format!("I{target_i}") =>
            {
                Some((x + 4.0, y + 4.0))
            }
            _ => None,
        })
        .expect("目标项应被绘制");
    let hit = compose::layout::hit_test(root.clone(), x, y).expect("应命中目标行");
    assert!(dispatch_click_at(hit.0, x, y), "行点击应被消费");
    Recomposer::recompose_pending();
    perform_layout(root.clone(), Constraints::tight(400.0, 300.0));

    assert_eq!(selected.get(), target_i, "点击应选中该项");
    // 选中高亮：绘制命令里应出现 secondary_container 背景矩形（非透明）。
    let colors = compose::material::theme_colors();
    let has_highlight = draw_tree(root).iter().any(|c| match c {
        DrawCmd::FillRect { color, .. } | DrawCmd::FillRRect { color, .. } => {
            *color == colors.secondary_container
        }
        _ => false,
    });
    assert!(has_highlight, "选中行应以 secondary_container 高亮");
}

fn boot_grid(count: usize, columns: usize, cell: (f32, f32)) -> compose::layout::NodeRef {
    set_viewport(400.0, 200.0);
    let root = create_root_node(Alignment::TopStart);
    let root_c = root.clone();
    let comp = Composition::new(root);
    comp.set_content(move || {
        MaterialTheme(ColorScheme::light(), move || {
            let selected = remember(|| mutable_state_of(0usize));
            let item = move |i: usize| {
                compose_material::Text(format!("I{i}"), compose::layout::TextStyle::new(), Modifier::new());
            };
            LazyGrid(
                Modifier::new().width(300.0).height(200.0),
                count,
                columns,
                selected,
                cell,
                item,
            );
        });
    });
    perform_layout(root_c.clone(), Constraints::tight(400.0, 300.0));
    advance_frame(1.0 / 60.0);
    Recomposer::recompose_pending();
    perform_layout(root_c.clone(), Constraints::tight(400.0, 300.0));
    root_c
}

#[test]
fn lazy_grid_only_composes_visible_cells() {
    let root = boot_grid(1000, 4, (70.0, 50.0));
    let items = visible_items(root);
    assert!(!items.is_empty(), "应组合可见单元格");
    // 视口 4 行 + 前后各 2 行 overscan = 8 行 × 4 列 = 32 格。
    assert!(items.len() <= 32, "1000 格不应全量组合，实际 {} 项", items.len());
}

#[test]
fn lazy_grid_handle_hits_rect_and_scrolls_focus() {
    let _root = boot_grid(1000, 4, (70.0, 50.0));
    let lazy = active_lazy().expect("布局后应注册活跃列表句柄");
    let (x, y, w, h) = lazy.rect();
    assert!(w > 0.0 && h > 0.0, "句柄应给出有效矩形");
    let hit = lazy.items_in_rect((x, y, x + w, y + h), 1000);
    assert!(!hit.is_empty(), "整个可视矩形应命中若干单元格");
    let (_, content, view) = lazy.metrics().expect("应有滚动指标");
    assert!(content > view, "1000 格应溢出");
    assert!(lazy.scroll_index_into_view(900), "焦点滚入视口应成功");
}

#[test]
fn lazy_grid_cells_fill_row_width() {
    // 容器宽 300，4 列 → 每格应占 75。cell_w=70 是 min，剩余 20 被平摊进列间距。
    let _root = boot_grid(8, 4, (70.0, 50.0));
    let lazy = active_lazy().expect("应有活跃句柄");
    let (x, y, w, h) = lazy.rect();
    let cw = w / 4.0;
    assert!((cw - 75.0).abs() < 1.0, "每格宽度应≈75，实际 {cw}");

    // 右缘空白区（最后一列的右半）现在应命中最后一列，而不是落空。
    let right_of_last_col = (x + 3.0 * cw + cw - 4.0, y + 10.0);
    let only_edge = (
        right_of_last_col.0,
        right_of_last_col.1,
        right_of_last_col.0 + 2.0,
        right_of_last_col.1 + 10.0,
    );
    assert!(
        lazy.items_in_rect(only_edge, 8).contains(&3),
        "最后一列右缘应命中第 3 格（格子已撑满整行）"
    );
    let _ = h;
}

#[test]
fn lazy_grid_last_row_keeps_cell_width() {
    // 6 格 / 4 列：末行只有 2 格，宽度应与满行列宽一致，而不是被拉宽或缩成 cell_w。
    let root = boot_grid(6, 4, (40.0, 50.0));
    let cmds = draw_tree(root);
    let x_of = |label: &str| {
        cmds.iter().find_map(|c| match c {
            DrawCmd::Text { x, text, .. } if text == label => Some(*x),
            _ => None,
        })
    };
    let second_col = x_of("I1").expect("满行第二格应可见");
    let last_row_second = x_of("I5").expect("末行第二格应可见");
    assert!(
        (last_row_second - second_col).abs() < 1.0,
        "末行格子应保持满行列宽，实际 x={last_row_second}，满行第二列 x={second_col}"
    );
}

fn find_scroll_node(root: compose::layout::NodeRef, vertical: bool) -> compose::layout::NodeRef {
    // 从根 DFS 找第一个匹配方向的滚动节点。
    fn dfs(id: compose::layout::NodeRef, vertical: bool) -> Option<compose::layout::NodeRef> {
        let (kind, kids): (Option<bool>, Vec<compose::layout::NodeRef>) = compose::runtime::with_runtime(|_rt| {
            let __node_h_972_h = id.clone();
            let n = __node_h_972_h.borrow();
            (n.scroll.as_ref().map(|s| s.vertical), n.children.iter().map(|c| c.id()).collect())
        });
        if kind == Some(vertical) {
            return Some(id);
        }
        kids.into_iter().find_map(|c| dfs(c, vertical))
    }
    dfs(root, vertical).expect("应找到滚动节点")
}
