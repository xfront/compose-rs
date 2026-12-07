//! TabRow 溢出回归测试：
//! 1) 多标签时「⋮」按钮在不同宽度下都应显示；
//! 2) 从下拉菜单选中的标签应滚入视口可见（曾因 sticky 指向组合期瞬时节点而失效）。

use compose::foundation::Constraints;
use compose::layout::{
    Modifier, NodeRef, create_root_node, dispatch_click_at, hit_test, node_abs_rect, perform_layout,
    set_viewport,
};
use compose::material::{ColorScheme, MaterialTheme};
use compose::runtime::{Composition, MutableState, Recomposer, advance_frame, mutable_state_of, with_runtime};
use compose_material::{OverlayHost, TabRow};

const ITEM_H: f32 = 48.0;

fn settle(root: NodeRef, w: f32, h: f32, frames: usize) {
    for _ in 0..frames {
        advance_frame(1.0 / 60.0);
        Recomposer::recompose_pending();
        perform_layout(root.clone(), Constraints::tight(w, h));
    }
}

fn strip_geometry(n: usize) -> (NodeRef, Vec<(f32, f32)>, f32, f32) {
    with_runtime(|rt| {
        let sc_id = rt.all_nodes()
            .find(|node| {
                let node = node.borrow();
                node.scroll.as_ref().map(|s| !s.vertical).unwrap_or(false)
                    && node.children.len() == n
            })
            .cloned()
            .expect("应有横向标签滚动容器");
        let (off, vp) = {
            let sn = sc_id.borrow();
            (sn.scroll.as_ref().unwrap().offset, sn.width)
        };
        let tabs: Vec<(f32, f32)> = sc_id.borrow()
            .children
            .iter()
            .map(|c| {
                let __t_handle = rt.node(c.id());
                let t = __t_handle.borrow();
                (t.x, t.x + t.width)
            })
            .collect();
        (sc_id, tabs, off, vp)
    })
}

fn more_button(scroll: NodeRef) -> Option<NodeRef> {
    with_runtime(|rt| {
        let row = rt.node(scroll.clone()).parent_ref()?;
        rt.node(row.id()).borrow()
            .children
            .iter()
            .map(|c| c.id())
            .find(|c| *c != scroll && ((rt.node(c.clone()).borrow().width - 40.0).abs() < 1.0))
    })
}

fn boot(w: f32) -> (NodeRef, MutableState<usize>) {
    set_viewport(w, 800.0);
    let root = create_root_node(compose::layout::Alignment::TopStart);
    let comp = Composition::new(root.clone());
    let tab: MutableState<usize> = mutable_state_of(0usize);
    comp.set_content(move || {
        MaterialTheme(ColorScheme::light(), move || {
            OverlayHost(Modifier::new().fill_max_size(), move || {
                let many: Vec<String> = (0..12).map(|i| format!("Tab {}", i + 1)).collect();
                TabRow(&many, tab, Modifier::new().fill_max_width());
            });
        });
    });
    perform_layout(root.clone(), Constraints::tight(w, 800.0));
    std::mem::forget(comp); // 保活组合，避免 drop 取消调度
    (root, tab)
}

#[test]
fn probe_more_button_at_real_widths() {
    // 模拟 story 内容区宽度（去掉侧栏后大致宽度）
    for &w in &[400.0f32, 600.0, 700.0, 800.0] {
        let (root, _tab) = boot(w);
        settle(root, w, 800.0, 90);
        let (scroll, tabs, _off, vp) = strip_geometry(12);
        let total: f32 = tabs.iter().map(|(a, b)| b - a).sum();
        let more = more_button(scroll).is_some();
        println!("[probe] w={w} vp={vp:.0} 标签总宽={total:.0} 溢出={} ⋮显示={}", total > vp, more);
        if total > vp {
            assert!(more, "w={w} 有溢出但 ⋮ 未显示");
        }
    }
}

#[test]
fn probe_dropdown_select_scrolls_into_view() {
    let w = 400.0f32;
    let (root, tab) = boot(w);
    settle(root.clone(), w, 800.0, 90);
    let (scroll, _tabs, _off, _vp) = strip_geometry(12);
    let more = more_button(scroll).expect("应有 ⋮ 按钮");
    let (mx, my, mw, mh) = node_abs_rect(more);
    let (t, _, _) = hit_test(root.clone(), mx + mw / 2.0, my + mh / 2.0).expect("命中 ⋮");
    assert!(dispatch_click_at(t, mx + mw / 2.0, my + mh / 2.0));
    for _ in 0..30 {
        advance_frame(1.0 / 60.0);
        Recomposer::recompose_pending();
        perform_layout(root.clone(), Constraints::tight(w, 800.0));
    }

    // 取溢出菜单首个隐藏标签项并点击。
    let (_sc, tabs, off, vp) = strip_geometry(12);
    let vis_r = off + vp;
    let hidden: Vec<usize> = (0..tabs.len()).filter(|&i| tabs[i].0 >= vis_r - 0.5).collect();
    assert!(!hidden.is_empty(), "应有右溢出隐藏标签");
    let want = hidden[0];

    let first_item = with_runtime(|rt| {
        let panel = rt.all_nodes()
            .find(|node| {
                let node = node.borrow();
                node.scroll.as_ref().map(|s| s.vertical).unwrap_or(false)
                    && node
                        .children
                        .iter()
                        .any(|c| (rt.node(c.id()).borrow().height - ITEM_H).abs() < 1.0)
            })
            .cloned()
            .expect("应有竖向菜单面板");
        rt.node(panel).borrow()
            .children
            .iter()
            .map(|c| c.id())
            .find(|c| (rt.node((*c).clone()).borrow().height - ITEM_H).abs() < 1.0)
            .unwrap()
    });
    let (ix, iy, iw, ih) = node_abs_rect(first_item);
    let (it, _, _) = hit_test(root.clone(), ix + iw / 2.0, iy + ih / 2.0).expect("命中菜单项");
    dispatch_click_at(it, ix + iw / 2.0, iy + ih / 2.0);

    // 单步：重组（应设 sticky）→ 读 sticky → 布局 → 读 offset
    Recomposer::recompose_pending();
    let (sticky_after_comp, off_after_comp) = with_runtime(|rt| {
        let __s_handle = rt.all_nodes()
            .find(|n| {
                let n = n.borrow();
                n.scroll.as_ref().map(|s| !s.vertical).unwrap_or(false) && n.children.len() == 12
            })
            .cloned()
            .unwrap();
        let sc_node = __s_handle.borrow();
        let s = sc_node.scroll.as_ref().unwrap();
        (s.sticky.clone(), s.offset)
    });
    println!("[probe] 重组后 sticky={sticky_after_comp:?} off={off_after_comp}");
    perform_layout(root.clone(), Constraints::tight(w, 800.0));
    let (_sc, _t, off_laid, _vp) = strip_geometry(12);
    println!("[probe] 布局后 off={off_laid}");
    settle(root.clone(), w, 800.0, 30);

    println!("[probe] 选中标签 tab.get()={}", tab.get());
    assert_eq!(tab.get(), want, "点溢出菜单首项应选中对应隐藏标签");

    // 关键：选中后该标签是否已滚入视口可见。
    let (_sc2, tabs2, off2, vp2) = strip_geometry(12);
    let (x0, x1) = tabs2[want];
    let vis_l = off2;
    let vis_r = off2 + vp2;
    let visible = x0 < vis_r && x1 > vis_l;
    println!(
        "[probe] want={want} x=[{x0:.0},{x1:.0}] 视口=[{vis_l:.0},{vis_r:.0}] 滚入可见={visible}"
    );
    assert!(visible, "从下拉选中的隐藏标签应滚入视口显示");
}
