//! Navigation 组：Tabs / NavigationRail & Drawer / Accordion & Breadcrumb & Pagination。

use crate::common::*;
use crate::prelude::*;
use examples::story_i18n::tr;

#[composable]
pub(crate) fn page_tabs(env: &PageEnv, rect: DockRect) {
    let tabChoice = remember(|| mutableStateOf(0_usize));
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();
    let titles: Vec<String> = ["Overview", "Design", "Spec", "Notes"].iter().map(|s| s.to_string()).collect();
    // 选中态由控件内部自登记点击写回 state，外壳不再逐个登记热区。
    groupBox(x, y, w, 200.0, "TabRow · Tabs");
    TabRowWithState(tabChoice, titles.as_slice(), x + 16.0, y + 44.0, w - 32.0, 44.0, Modifier::default());
    drawText(&tr("▸ TabRow shows an active indicator under the selected title."), x + 16.0, y + 100.0, 12.5, scheme.onSurfaceVariant);
    TabsWithState(tabChoice, titles.as_slice(), x + 16.0, y + 128.0, w - 32.0, 44.0, Modifier::default());
    drawText(&tr("▸ Tabs renders the pill/segment variant."), x + 16.0, y + 178.0, 12.5, scheme.onSurfaceVariant);
}

#[composable]
pub(crate) fn page_rail_drawer(env: &PageEnv, rect: DockRect) {
    let tabChoice = remember(|| mutableStateOf(0_usize));
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();
    let items: Vec<NavItem> = [
        ("⌂", "Home"),
        ("⧉", "Browse"),
        ("✎", "Editor"),
        ("⚙", "Settings"),
    ]
    .iter()
    .map(|&(icon, label)| NavItem::new(icon, label))
    .collect();

    groupBox(x, y, w, 300.0, "NavigationRail · NavigationDrawer");
    NavigationRailWithState(tabChoice, items.as_slice(), x + 16.0, y + 44.0, 84.0, 240.0, Modifier::default());
    drawText("NavigationRail", x + 16.0, y + 288.0, 11.0, scheme.onSurfaceVariant);

    let dx = x + 132.0;
    let drawer_w = (w - 148.0).max(160.0);
    NavigationDrawerWithState(tabChoice, items.as_slice(), dx, y + 44.0, drawer_w, 48.0, Modifier::default());
    drawText("NavigationDrawer", dx, y + 288.0, 11.0, scheme.onSurfaceVariant);
}

#[composable]
pub(crate) fn page_accordion_nav(env: &PageEnv, rect: DockRect) {
    let tabChoice = remember(|| mutableStateOf(0_usize));
    let accordionOpen = remember(|| mutableStateOf(true));
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();

    groupBox(x, y, w, 236.0, "Accordion");
    AccordionWithState("Getting started".into(), accordionOpen, x + 16.0, y + 44.0, w - 32.0, Modifier::default(), |cy| {
        drawText(&tr("Expanded panel body drawn at the supplied content cursor."), x + 32.0, cy, 12.5, scheme.onSurfaceVariant);
    });
    // 第二个面板用固定折叠态（纯外观展示）。
    Accordion("Advanced layout".into(), false, x + 16.0, y + 140.0, w - 32.0, |_cy| {});

    let by = y + 252.0;
    groupBox(x, by, w, 132.0, "Breadcrumb · Pagination");
    Breadcrumb(&["Home".into(), "Library".into(), "Detail".into()], x + 16.0, by + 46.0);
    PaginationWithState(tabChoice, 5, x + 16.0, by + 82.0, w - 32.0, 36.0, Modifier::default());
}

// ══════════════════════════ App Bars ══════════════════════════

#[composable]
pub(crate) fn page_app_bars(env: &PageEnv, rect: DockRect) {
    let tabChoice = remember(|| mutableStateOf(0_usize));
    let (x, y, w, _h) = rect;
    let composer = currentComposer();
    let scheme = currentColorScheme();

    groupBox(x, y, w, 152.0, "TopAppBar");
    let actionCount = env.actionCount;
    TopAppBar(x + 16.0, y + 46.0, w - 32.0, 56.0, "Inbox".into(), Some("☰".into()), &["⌕".into(), "⋮".into()]);
    rustmp_call!(Clickable, Modifier::new().click(move || StoryActions::bump(actionCount)), x + 16.0, y + 46.0, 44.0, 56.0, || {});
    rustmp_call!(Clickable, Modifier::new().click(move || StoryActions::bump(actionCount)), x + w - 104.0, y + 46.0, 40.0, 56.0, || {});
    rustmp_call!(Clickable, Modifier::new().click(move || StoryActions::bump(actionCount)), x + w - 64.0, y + 46.0, 40.0, 56.0, || {});

    let by = y + 168.0;
    groupBox(x, by, w, 240.0, "BottomAppBar · NavigationBar");
    BottomAppBar(x + 16.0, by + 46.0, w - 32.0, 60.0, || {
        drawText("←", x + 34.0, by + 66.0, 18.0, scheme.onSurface);
        drawText("⌕", x + 70.0, by + 66.0, 18.0, scheme.onSurface);
        drawText("⬆", x + 106.0, by + 66.0, 18.0, scheme.onSurface);
        drawText("⋮", x + w - 52.0, by + 66.0, 18.0, scheme.onSurface);
    });
    let items: Vec<String> = ["Home", "Search", "Library", "Alerts"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let sel = tabChoice.get() % items.len();
    NavigationBar(x + 16.0, by + 128.0, w - 32.0, 64.0, items.as_slice(), sel);
    let nav_item_w = (w - 32.0) / items.len() as f32;
    for (i, _) in items.iter().enumerate() {
        rustmp_call!(
            Clickable,
            Modifier::new().click(move || StoryActions::setUsize(tabChoice, i)),
            x + 16.0 + i as f32 * nav_item_w,
            by + 128.0,
            nav_item_w,
            64.0,
            || {}
        );
    }

    let sy = by + 256.0;
    groupBox(x, sy, w, 110.0, "StatusBar");
    StatusBar("  main · rustmp".into(), "0 errors · 3 warnings ".into(), x + 16.0, sy + 48.0, w - 32.0, 28.0);
}
