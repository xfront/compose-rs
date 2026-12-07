//! 应用栏动作的共享底座：普通图标动作 + 可选下拉菜单。
//!
//! 架构目标：`Toolbar` / `TopAppBar` / `BottomAppBar` 用同一条通路，
//! 动作项只需声明 `menu`，锚点登记、浮层面板、scrim 与关闭全部由本模块完成；
//! 浮层挂在 [`OverlayHost`](super::overlay::OverlayHost) 上，因此即使动作位于
//! `AutoHideToolbar` 的裁剪条带内，菜单也不会被裁剪或命中拦截。

use std::cell::RefCell;
use std::rc::Rc;

use compose::layout::{
    Alignment, Arrangement, Clickable, ComposeNode, CrossAxisAlignment, Modifier, NodeRef, Policy,
    Spacer, viewport_size,
};
use compose::foundation::Color;
use compose::material::{IconName, icon, theme_colors};
use compose::runtime::{
    MutableState, current_node, mutable_state_of, remember, with_runtime,
};

use crate::widgets::overlay::{Overlay, PutIndexedAction, RememberOverlayKey, RunIndexedAction};
use crate::widgets::{menu_panel_auto_width_on, set_menu_callback, set_menu_close, Text};

/// 单个动作的下拉菜单：项文字 + 选择回调（下标从 0 起）。
#[derive(Clone)]
pub struct AppBarMenu {
    pub items: Vec<String>,
    pub on_selected: Rc<dyn Fn(usize)>,
}

impl AppBarMenu {
    pub fn new(
        items: Vec<String>,
        on_selected: impl Fn(usize) + 'static,
    ) -> Self {
        Self {
            items,
            on_selected: Rc::new(on_selected),
        }
    }
}

/// 应用栏/工具条动作：图标 + 点击回调 + 可选下拉菜单（可廉价 clone 供 `Fn` 闭包复用）。
#[derive(Clone)]
pub struct AppBarAction {
    pub icon: IconName,
    pub on_click: Rc<dyn Fn()>,
    pub menu: Option<AppBarMenu>,
    /// 可选文字标签：设置后动作以「文本 + 下拉箭头」胶囊渲染（用于显示当前值）。
    pub label: Option<String>,
}

impl AppBarAction {
    /// 普通动作：点击即执行 `on_click`。
    pub fn new(icon: IconName, on_click: impl Fn() + 'static) -> Self {
        Self {
            icon,
            on_click: Rc::new(on_click),
            menu: None,
            label: None,
        }
    }

    /// 设置文字标签：动作改为「文本 + 下拉箭头」胶囊渲染（通常配合 `with_menu` 显示当前值）。
    pub fn labeled(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// 菜单动作：点击弹出下拉面板，选中项回调 `on_selected`。
    ///
    /// 用法：`AppBarAction::with_menu(IconName::Menu, vec!["打开".into(), "保存".into()], |i| { ... })`
    pub fn with_menu(
        icon: IconName,
        items: Vec<String>,
        on_selected: impl Fn(usize) + 'static,
    ) -> Self {
        Self {
            icon,
            on_click: Rc::new(|| {}),
            menu: Some(AppBarMenu::new(items, on_selected)),
            label: None,
        }
    }
}

compose::node_data! {
    /// 应用栏菜单打开状态挂在宿主节点上（`AutoHideToolbar` 据此抑制自动收回）。
    MENU_OPEN_STATE: MutableState<bool>;
}

/// 是否有任意应用栏菜单处于打开态。
/// 宿主的输入转发器用它避免菜单打开期间自动收起工具栏（收起会让菜单项点击丢失）。
pub fn any_menu_open() -> bool {
    with_runtime(|rt| {
        rt.all_nodes().any(|n| {
            n.data(&MENU_OPEN_STATE)
                .map(|st| st.get())
                .unwrap_or(false)
        })
    })
}

fn root_node(node: &NodeRef) -> NodeRef {
    let mut cur = node.clone();
    while let Some(parent) = cur.parent_ref() {
        cur = parent;
    }
    cur
}

/// 当前组合根的「菜单打开」共享状态；读它会注册依赖，写它会定向重组关心的控件。
pub(crate) fn menu_open_state() -> MutableState<bool> {
    let here = current_node().expect("menu_open_state 必须在组合上下文中调用");
    let node = root_node(&here);
    if let Some(st) = node.data(&MENU_OPEN_STATE) {
        return *st;
    }
    let st = mutable_state_of(false);
    node.put_data(&MENU_OPEN_STATE, st);
    st
}

fn close_menu(open: MutableState<Option<usize>>, menu_st: MutableState<bool>) {
    open.set(None);
    menu_st.set(false);
    // 菜单关闭后 AutoHideToolbar 需要一帧来重启「离开 2 秒收回」倒计时。
    compose::animation::request_anim_frames();
}

/// 在当前作用域发射一组标准工具栏动作（图标 / 标签胶囊 + 下拉菜单）。
///
/// 用途：在自定义 `Row` 里把动作与任意子控件（TextField / Switch / Divider /
/// 自定义 Canvas 等）自由混排。标准 [`Toolbar`](super::navigation::Toolbar) 等价于
/// `Row { ToolbarActions(actions); }`。
#[compose::composable]
pub fn ToolbarActions(actions: Vec<AppBarAction>) {
    let colors = theme_colors();
    app_bar_actions(actions, crate::tokens::CONTROL_HEIGHT, colors.on_surface_variant);
}

/// 发射一组应用栏动作（图标节点 + 菜单浮层），供各应用栏共用。
///
/// `size` 为图标触控目标边长，`color` 为图标颜色；调用方负责外层容器。
pub fn app_bar_actions(actions: Vec<AppBarAction>, size: f32, color: Color) {
    let mut icons = Vec::with_capacity(actions.len());
    let mut labels = Vec::with_capacity(actions.len());
    let mut clicks = Vec::with_capacity(actions.len());
    let mut menus = Vec::with_capacity(actions.len());
    for a in actions {
        icons.push(a.icon);
        labels.push(a.label);
        clicks.push(a.on_click);
        menus.push(a.menu);
    }

    let key = RememberOverlayKey();
    let action_node = current_node().expect("Toolbar 必须在组合上下文中调用");
    let open = remember(|| mutable_state_of(None::<usize>));
    let menu_st = menu_open_state();
    let anchors: Rc<RefCell<Vec<NodeRef>>> = remember(|| Rc::new(RefCell::new(Vec::new())));

    // 动作表挂在组合节点上：handler 只持有节点句柄 + 下标，避免闭包陈旧。
    let open_click = open;
    let menu_st_click = menu_st;
    let menus_click = menus.clone();
    PutIndexedAction(&action_node, move |i| {
        if menus_click.get(i).and_then(|m| m.as_ref()).is_some() {
            // Toggle: clicking the pill that is already open must close it.
            // Otherwise `set(Some(i))` is a no-op (same value), leaving the menu
            // permanently open when the full-screen scrim click is lost (e.g.
            // raw-input hosts where pointer down/up straddle an overlay rebuild).
            if open_click.get() == Some(i) {
                close_menu(open_click, menu_st_click);
            } else {
                open_click.set(Some(i));
                menu_st_click.set(true);
            }
        } else if let Some(f) = clicks.get(i) {
            f();
        }
    });
    let action_click_node = action_node.clone();

    anchors.borrow_mut().clear();
    for (i, ic) in icons.into_iter().enumerate() {
        let label = labels.get(i).and_then(|l| l.clone());
        let (policy, base) = if label.is_some() {
            (
                Policy::Row {
                    arrangement: Arrangement::Start,
                    cross: CrossAxisAlignment::Center,
                },
                Modifier::new()
                    .height(size)
                    .padding_ltrb(crate::tokens::SPACE_SM, 0.0, crate::tokens::SPACE_SM, 0.0),
            )
        } else {
            (
                Policy::Box(Alignment::Center),
                Modifier::new().size(size, size),
            )
        };
        let node_for_click = action_click_node.clone();
        let id = ComposeNode(
            policy,
            base.clickable(move || RunIndexedAction(&node_for_click, i)),
            move || match label.clone() {
                Some(t) => {
                    Text(t, crate::tokens::body_small(color), Modifier::new());
                    Spacer(Modifier::new().width(3.0));
                    icon(
                        IconName::ExpandMore,
                        crate::tokens::ICON_SMALL,
                        color,
                        Modifier::new(),
                    );
                }
                None => {
                    icon(ic, crate::tokens::ICON_DEFAULT, color, Modifier::new());
                }
            },
        );
        anchors.borrow_mut().push(id);
    }

    let idx = open.get();
    let open_overlay = open;
    let menus_overlay = menus;
    let anchors_overlay = anchors;
    let menu_st_overlay = menu_st;
    Overlay(key, idx.is_some(), move || {
        let Some(i) = idx else { return };
        let Some(menu) = menus_overlay.get(i).and_then(|m| m.as_ref()).cloned() else {
            return;
        };
        let cb_node = current_node().expect("Toolbar 菜单必须在组合上下文中调用");
        set_menu_callback(&cb_node, {
            let cb = menu.on_selected.clone();
            move |n| cb(n)
        });
        set_menu_close(&cb_node, {
            let close = open_overlay;
            let menu_st_close = menu_st_overlay;
            move || close_menu(close, menu_st_close)
        });
        let items = menu.items.clone();
        let anchor = anchors_overlay.borrow_mut().get(i).cloned().map(|r| r.id());
        let (_, vh) = viewport_size();
        // 遮罩从动作下沿开始 ⇒ 同一工具栏的其它动作仍可直接点击切换菜单；
        // 面板用 pin_below 在布局期锚定，脱离裁剪条带也不跑位。
        let anchor_cap = anchor.clone();
        let scrim_mod = match anchor {
            Some(a) => Modifier::new()
                .pin_below(a.clone(), 0.0)
                .fill_max_width()
                .height(vh.max(1.0)),
            None => Modifier::new().fill_max_size(),
        };
        let close_scrim = open_overlay;
        let menu_st_scrim = menu_st_overlay;
        let cb_node_panel = cb_node.clone();
        Clickable(
            scrim_mod.no_indication(),
            move || close_menu(close_scrim, menu_st_scrim),
            move || {
                if let Some(a) = &anchor_cap {
                    menu_panel_auto_width_on(cb_node_panel.clone(), key, a.clone(), &items);
                }
            },
        );
    });
}
