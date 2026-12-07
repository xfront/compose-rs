//! `TabStrip` 富标签条 API 回归：节点句柄登记 + 选中/关闭/新建回调。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use compose::foundation::Constraints;
use compose::layout::{
    Alignment, Modifier, NodeRef, create_root_node, dispatch_click_at, perform_layout,
};
use compose::material::{ColorScheme, IconName, MaterialTheme};
use compose::runtime::{Composition, advance_frame, with_runtime};
use compose_material::widgets::overlay::OverlayHost;
use compose_material::widgets::{TabCallbacks, TabItem, TabMoreMode, TabStrip, TabStripOptions};

fn click(id: NodeRef) {
    let (w, h) = with_runtime(|rt| {
        let n = id.borrow();
        (n.width, n.height)
    });
    dispatch_click_at(id, w / 2.0, h / 2.0);
}

fn left(id: &NodeRef) -> f32 {
    with_runtime(|_| id.borrow().x)
}

fn pump(root: NodeRef, n: usize) {
    for _ in 0..n {
        advance_frame(16.0);
        perform_layout(root.clone(), Constraints::tight(800.0, 600.0));
    }
}

#[test]
fn tabstrip_reports_nodes_and_fires_callbacks() {
    let root = create_root_node(Alignment::TopStart);
    let ids: Rc<RefCell<Vec<NodeRef>>> = Rc::new(RefCell::new(Vec::new()));
    let hot: Rc<RefCell<Vec<NodeRef>>> = Rc::new(RefCell::new(Vec::new()));
    let selected = Rc::new(Cell::new(usize::MAX));
    let closed = Rc::new(Cell::new(usize::MAX));
    let created = Rc::new(Cell::new(false));

    let items = vec![
        TabItem::new("主页").icon(IconName::Home),
        TabItem::new("视频").icon(IconName::Folder),
    ];
    let comp = Composition::new(root.clone());
    let (items_c, ids_c, hot_c) = (items.clone(), ids.clone(), hot.clone());
    let (sel_c, cl_c, cr_c) = (selected.clone(), closed.clone(), created.clone());
    comp.set_content(move || {
        let items = items_c.clone();
        let ids = ids_c.clone();
        let hot = hot_c.clone();
        let sel = sel_c.clone();
        let cl = cl_c.clone();
        let cr = cr_c.clone();
        MaterialTheme(ColorScheme::light(), move || {
            let items = items.clone();
            let ids = ids.clone();
            let hot = hot.clone();
            let sel = sel.clone();
            let cl = cl.clone();
            let cr = cr.clone();
            OverlayHost(Modifier::new().fill_max_size(), move || {
                let items = items.clone();
                let ids = ids.clone();
                let hot = hot.clone();
                let sel_tab = sel.clone();
                let cl_tab = cl.clone();
                let cr_tab = cr.clone();
                TabStrip(
                    &items,
                    0,
                    Modifier::new().fill_max_width(),
                    TabStripOptions {
                        callbacks: TabCallbacks {
                            on_select: Some(Rc::new(move |i| sel_tab.set(i))),
                            on_close: Some(Rc::new(move |i| cl_tab.set(i))),
                            on_new: Some(Rc::new(move || cr_tab.set(true))),
                            ..Default::default()
                        },
                        tab_ids: Some(ids),
                        hot_nodes: Some(hot),
                        more: TabMoreMode::Always,
                        show_new: true,
                        tab_width: Some(180.0),
                        ..Default::default()
                    },
                );
            });
        });
    });
    perform_layout(root.clone(), Constraints::tight(800.0, 600.0));
    pump(root.clone(), 8);

    assert_eq!(ids.borrow().len(), 2, "两个标签节点都要登记到共享表");

    // 回归：标签、新建、更多必须横向排开，不能像 Box 容器那样重叠在一起。
    let buttons = hot.borrow().clone();
    assert_eq!(buttons.len(), 2, "新建与更多按钮都要登记到热区表");
    assert!(left(&ids.borrow()[0]) < left(&buttons[0]), "标签应在新建按钮左侧");
    assert!(left(&buttons[0]) < left(&buttons[1]), "新建应在更多按钮左侧");

    let second = ids.borrow()[1].clone();
    click(second);
    assert_eq!(selected.get(), 1, "点击标签应触发 on_select");

    let first = ids.borrow()[0].clone();
    let close = first
        .borrow()
        .children
        .iter()
        .find(|id| {
            let n = id.borrow();
            n.on_click.is_some() && (n.width - 20.0).abs() < 1.0
        })
        .cloned()
        .expect("活动标签应显示关闭按钮");
    click(close);
    assert_eq!(closed.get(), 0, "关闭按钮应触发 on_close");

    let new = hot
        .borrow()
        .iter()
        .find(|id| {
            let n = id.borrow();
            n.on_click.is_some() && (n.width - 28.0).abs() < 1.0
        })
        .cloned()
        .expect("新建按钮应登记到热区表");
    click(new);
    assert!(created.get(), "新建按钮应触发 on_new");
}
