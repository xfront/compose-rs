//! 应用栏动作的共享底座：普通图标动作 + 可选下拉菜单。
//!
//! 架构目标：`Toolbar` / `TopAppBar` / `BottomAppBar` 用同一条通路，
//! 动作项只需声明 `menu`，锚点登记、浮层面板、scrim 与关闭全部由本模块完成；
//! 浮层挂在 [`OverlayHost`](super::overlay::OverlayHost) 上，因此即使动作位于
//! `AutoHideToolbar` 的裁剪条带内，菜单也不会被裁剪或命中拦截。

use std::cell::RefCell;
use std::rc::Rc;

use compose::WindowHandle;
use compose::layout::{
    Alignment, Arrangement, Clickable, ComposeNode, CrossAxisAlignment, Modifier, NodeRef, Policy,
    Spacer, viewport_size,
};
use compose::foundation::Color;
use compose::material::{IconName, icon, theme_colors};
use compose::runtime::{MutableState, mutableStateOf, remember};

use crate::widgets::overlay::{Overlay, PutIndexedAction, RememberOverlayKey, RunIndexedAction};
use crate::widgets::{menu_panel_auto_width, set_menu_callback, set_menu_close, Text};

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

thread_local! {
    /// 当前窗口是否有应用栏菜单打开（`AutoHideToolbar` 据此抑制自动收回）。
    static MENU_OPEN: RefCell<Vec<(Option<WindowHandle>, MutableState<bool>)>> =
        const { RefCell::new(Vec::new()) };
}

/// 是否有任意窗口的应用栏菜单处于打开态。
/// 宿主的输入转发器用它避免菜单打开期间自动收起工具栏（收起会让菜单项点击丢失）。
pub fn any_menu_open() -> bool {
    MENU_OPEN.with(|m| m.borrow().iter().any(|(_, st)| st.get()))
}

/// 当前窗口的「菜单打开」共享状态；读它会注册依赖，写它会定向重组关心的控件。
pub(crate) fn menu_open_state() -> MutableState<bool> {
    let win = compose::current_window();
    MENU_OPEN.with(|m| {
        let mut m = m.borrow_mut();
        if let Some((_, st)) = m.iter().find(|(w, _)| *w == win) {
            return *st;
        }
        let st = mutableStateOf(false);
        m.push((win, st));
        st
    })
}

fn close_menu(open: MutableState<Option<usize>>) {
    open.set(None);
    menu_open_state().set(false);
    // 菜单关闭后 AutoHideToolbar 需要一帧来重启「离开 2 秒收回」倒计时。
    compose::animation::request_anim_frames();
}

/// 在当前作用域发射一组标准工具栏动作（图标 / 标签胶囊 + 下拉菜单）。
///
/// 用途：在自定义 `Row` 里把动作与任意子控件（TextField / Switch / Divider /
/// 自定义 Canvas 等）自由混排。标准 [`Toolbar`](super::navigation::Toolbar) 等价于
/// `Row { ToolbarActions(actions); }`。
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
    let open = remember(|| mutableStateOf(None::<usize>));
    let anchors: Rc<RefCell<Vec<NodeRef>>> = remember(|| Rc::new(RefCell::new(Vec::new())));

    // 动作表每趟组合刷新：节点上的 handler 只持有 key + 下标，避免闭包陈旧。
    let open_click = open;
    let menus_click = menus.clone();
    PutIndexedAction(key, move |i| {
        if menus_click.get(i).and_then(|m| m.as_ref()).is_some() {
            // Toggle: clicking the pill that is already open must close it.
            // Otherwise `set(Some(i))` is a no-op (same value), leaving the menu
            // permanently open when the full-screen scrim click is lost (e.g.
            // raw-input hosts where pointer down/up straddle an overlay rebuild).
            if open_click.get() == Some(i) {
                close_menu(open_click);
            } else {
                open_click.set(Some(i));
                menu_open_state().set(true);
            }
        } else if let Some(f) = clicks.get(i) {
            f();
        }
    });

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
        let id = ComposeNode(
            policy,
            base.clickable(move || RunIndexedAction(key, i)),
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
    Overlay(key, idx.is_some(), move || {
        let Some(i) = idx else { return };
        let Some(menu) = menus_overlay.get(i).and_then(|m| m.as_ref()).cloned() else {
            return;
        };
        set_menu_callback(key, {
            let cb = menu.on_selected.clone();
            move |n| cb(n)
        });
        set_menu_close(key, {
            let close = open_overlay;
            move || close_menu(close)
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
        Clickable(
            scrim_mod.no_indication(),
            move || close_menu(close_scrim),
            move || {
                if let Some(a) = &anchor_cap {
                    menu_panel_auto_width(key, a.clone(), &items);
                }
            },
        );
    });
}
