//! 回归用例：SearchBar 尾部图标（清空按钮）应位于内容区最右，输入框占满剩余宽度。

use compose::foundation::Constraints;
use compose::layout::{Alignment, Modifier, create_root_node, perform_layout};
use compose::material::{ColorScheme, MaterialTheme};
use compose::runtime::{Composer, Composition, mutable_state_of, with_runtime};
use compose_material::SearchBar;

#[test]
fn searchbar_trailing_icon_at_far_right() {
    let root = create_root_node(Alignment::TopStart);
    let q = mutable_state_of(String::new());
    let comp = Composition::new(root.clone());
    comp.set_content(move || {
        MaterialTheme(ColorScheme::light(), move || {
            SearchBar(q, "Search…", Modifier::new().fill_max_width());
        });
    });
    perform_layout(root.clone(), Constraints::tight(400.0, 600.0));
    let (row_w, kids): (f32, Vec<compose::layout::NodeRef>) = with_runtime(|rt| {
        // root → 包装节点 → SearchBar Row
        let row = rt.node(root).borrow().children[0].id();
        let row = rt.node(row).borrow().children[0].id();
        let __node_h_1555_h = row.clone();
        let n = __node_h_1555_h.borrow();
        (n.width, n.children.iter().map(|c| c.id()).collect())
    });
    assert_eq!(kids.len(), 4, "图标 / 间隔 / 输入框 / 清空按钮");
    let (field_w, btn) = with_runtime(|rt| {
        let __node_h_1560_h = kids[2].clone();
        let f = __node_h_1560_h.borrow();
        let __node_h_1561_h = kids[3].clone();
        let b = __node_h_1561_h.borrow();
        (f.width, (b.x, b.width))
    });
    // 输入框占满剩余宽度（不能塌缩为 0，否则按钮贴到左侧）
    assert!(field_w > 100.0, "输入框应展开，实际宽 {field_w}");
    // 清空按钮右缘 = 节点右缘 − 右 padding（内容区最右）
    let (btn_r, row_r) = with_runtime(|rt| {
        let __node_h_1568_h = kids[3].clone();
        let b = __node_h_1568_h.borrow();
        (b.x + b.width, row_w - 12.0)
    });
    let _ = btn;
    assert!(
        (btn_r - row_r).abs() < 0.5,
        "清空按钮应贴最右：btn_r={btn_r} row_r={row_r}"
    );
}
