//! 回归：AutoHideToolbar 收起后，点击原按钮位置应能一次性命中按钮并展开。

use std::cell::RefCell;
use std::rc::Rc;

use compose::foundation::Constraints;
use compose::layout::{
    Alignment, Modifier, NodeRef, create_root_node, dispatch_press_down, dispatch_press_up,
    hit_test, perform_layout, set_viewport,
};
use compose::runtime::{Composition, MutableState, Recomposer, advance_frame, mutable_state_of, remember};
use compose::material::{ColorScheme, MaterialTheme};
use compose_material::{AppBarAction, AutoHideToolbar, OverlayHost, Toolbar};

const W: f32 = 400.0;
const H: f32 = 600.0;

fn pump(root: NodeRef, frames: usize) {
    for _ in 0..frames {
        advance_frame(1.0 / 60.0);
        Recomposer::recompose_pending();
        perform_layout(root.clone(), Constraints::tight(W, H));
    }
}

fn press(root: NodeRef, x: f32, y: f32) -> bool {
    let Some((target, _, _)) = hit_test(root.clone(), x, y) else { return false; };
    if !dispatch_press_down(target, x, y) { return false; }
    pump(root.clone(), 10);
    let Some((up, _, _)) = hit_test(root, x, y) else { return false; };
    dispatch_press_up(Some((up, 0.0, 0.0)), x, y)
}

#[test]
fn collapsed_toolbar_button_still_hittable() {
    set_viewport(W, H);
    let root = create_root_node(Alignment::TopStart);
    let comp = Composition::new(root.clone());
    let hidden_slot: Rc<RefCell<Option<MutableState<bool>>>> = Rc::new(RefCell::new(None));
    let slot = hidden_slot.clone();
    comp.set_content(move || {
        let slot = slot.clone();
        MaterialTheme(ColorScheme::light(), move || {
            let hidden = remember(|| mutable_state_of(false));
            *slot.borrow_mut() = Some(hidden);
            let slot = slot.clone();
            OverlayHost(Modifier::new().fill_max_size(), move || {
                let slot = slot.clone();
                AutoHideToolbar(hidden, 48.0, Modifier::new(), move || {
                    let _ = slot.borrow();
                    Toolbar(
                        vec![
                            AppBarAction::with_menu(
                                compose::material::IconName::Menu,
                                vec!["A".into(), "B".into()],
                                |_| {},
                            ),
                            AppBarAction::new(compose::material::IconName::Save, || {}),
                        ],
                        Modifier::new().fill_max_width(),
                    );
                });
            });
        });
    });
    perform_layout(root.clone(), Constraints::tight(W, H));
    pump(root.clone(), 30);

    let hidden = hidden_slot.borrow().unwrap();

    // 收起 toolbar
    hidden.set(true);
    pump(root.clone(), 60);

    // 关键：收起后点击原下拉按钮位置 (x=24,y=22)，应能命中并打开菜单。
    let opened = press(root.clone(), 24.0, 22.0);
    pump(root, 20);

    assert!(opened, "收起状态下点击原按钮位置应能结算为点击（当前被 clip 吞掉）");
}
