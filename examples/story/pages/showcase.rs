//! Showcase 组：参考 compose-rs 补齐的通用控件，以及 M2 形态控件展示页。
//!
//! 与既有页面同构：页内 `remember` 记忆展示 / 交互态，控件内部经 `EventModifier`
//! 自登记点击 / hover / 拖拽；`groupBox` 累加内容底边供 `BuildPageBody` 回填滚动状态。

use crate::common::*;
use crate::prelude::*;
use examples::story_i18n::tr;

// ══════════════════════════ Widgets Plus ══════════════════════════

/// compose-rs `basic/advanced/feedback` 对齐控件：InkWell / SpinBox / Label /
/// RichText / CodeBlock / Settings / Spinner / Shimmer。
#[composable]
pub(crate) fn page_widgets_plus(env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let actionCount = env.actionCount;
    let spin = remember(|| mutableStateOf(3_i32));
    let src = || pointerInteraction(false, false);

    groupBox(x, y, w, 112.0, "InkWell · SpinBox · Label");
    InkWell(
        x + 16.0, y + 46.0, 140.0, 40.0, true, src(),
        Modifier::new().click(move || StoryActions::bump(actionCount)),
        || drawText("tap for ripple", x + 30.0, y + 60.0, 12.0, currentColorScheme().onSurface),
    );
    SpinBox(spin, 0, 9, x + 176.0, y + 46.0, 140.0, 40.0, true, Modifier::default());
    Label("spin / label / rich text".into(), x + 336.0, y + 60.0, 0.0);

    groupBox(x, y + 124.0, w, 150.0, "RichText · CodeBlock · Settings");
    let spans = vec![
        TextSpan::new("rustmp ", 15.0).bold(),
        TextSpan::new("rich", 15.0).withColor(currentColorScheme().primary),
        TextSpan::new(" text", 15.0),
    ];
    RichText(&spans, x + 16.0, y + 170.0, 300.0);
    CodeBlock("fn page() {\n    rustmp_call!(Text, ...);\n}", x + 16.0, y + 194.0, 260.0, 72.0);
    SettingsSection("Appearance".into(), x + 300.0, y + 170.0, w - 320.0, || {
        SettingsItem(
            "Theme".into(), "Material 3 tokens".into(),
            x + 300.0, y + 196.0, w - 320.0, 56.0, true, src(), Modifier::default(),
        );
    });

    groupBox(x, y + 286.0, w, 92.0, "Spinner · ShimmerPlaceholder");
    Spinner(x + 24.0, y + 316.0, 40.0, 0.25);
    ShimmerPlaceholder(x + 96.0, y + 328.0, (w - 140.0).max(40.0), 16.0, 0.35);
}

// ══════════════════════════ Interactive Extras ══════════════════════════

/// HoverCard / Carousel / PageIndicator / ExpansionTile / SearchableList。
#[composable]
pub(crate) fn page_interactive_extras(_env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let carousel = remember(|| mutableStateOf(0_usize));
    let expanded = remember(|| mutableStateOf(true));
    let fieldFocus = remember(|| mutableStateOf(0_usize));
    let query = remember(|| mutableStateOf(String::new()));
    let searchField = remember(|| InputFieldState::new(query, fieldFocus, 5));
    let selected = remember(|| mutableStateOf(0_usize));
    let slides = ["Compose", "Material", "Docking"].iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let names = ["Alpha", "Beta", "Alpine", "Gamma", "Delta"]
        .iter().map(|s| s.to_string()).collect::<Vec<_>>();

    groupBox(x, y, w, 176.0, "Carousel · PageIndicator");
    Carousel(&slides, carousel, x + 16.0, y + 46.0, (w - 32.0).min(420.0), 118.0, Modifier::default());
    drawText(&tr("点箭头或圆点翻页"), x + 460.0_f32.min(w - 120.0), y + 80.0, 11.5, currentColorScheme().onSurfaceVariant);

    groupBox(x, y + 188.0, w, 112.0, "HoverCard · ExpansionTile");
    HoverCard(
        x + 16.0, y + 234.0, 140.0, 40.0, 72.0,
        Box::new(move || drawText("hover me", x + 46.0, y + 248.0, 12.0, currentColorScheme().primary)),
        || drawText("card body", x + 28.0, y + 286.0, 12.0, currentColorScheme().onSurface),
    );
    ExpansionTile("More options".into(), expanded, x + 180.0, y + 234.0, (w - 200.0).min(320.0), 44.0, || {
        drawText("expanded content", x + 196.0, y + 284.0, 12.0, currentColorScheme().onSurfaceVariant);
    });

    groupBox(x, y + 312.0, w, 208.0, "SearchableList（输入框即时过滤）");
    rustmp_call!(SearchInput, searchField, "Filter components…".into(), x + 16.0, y + 358.0, w - 32.0, 40.0);
    rustmp_call!(SearchableList, &names, query, selected, x + 16.0, y + 408.0, w - 32.0, 104.0);
}

// ══════════════════════════ Material 2 ══════════════════════════

/// M2 形态控件（material2 模块）：底栏 / 徽标 / 下拉菜单 / 分割线 /
/// 弹窗按钮槽 / FAB 凹槽 / 下拉刷新 / 滑动删除。
#[composable]
pub(crate) fn page_material2(_env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let navState = remember(|| mutableStateOf(0_usize));
    let menuOpen = remember(|| mutableStateOf(true));
    let menuChoice = remember(|| mutableStateOf(0_usize));
    let pull = rememberPullRefreshState(false);
    let dismiss = remember(|| DismissState::new(DismissValue::Default, 200.0));
    let navItems = vec![
        BottomNavigationItemData::new("⌂", "Home"),
        BottomNavigationItemData::new("⌕", "Search"),
        BottomNavigationItemData::new("⚙", "Settings"),
    ];
    let menuItems = ["Copy".to_string(), "Paste".to_string(), "Share".to_string()];
    let directions = [DismissDirection::StartToEnd, DismissDirection::EndToStart];

    groupBox(x, y, w, 108.0, "BottomNavigation · BadgedBox · MaterialDivider");
    BottomNavigationWithState(navState, x + 16.0, y + 46.0, (w - 32.0).min(360.0), 56.0, &navItems, true);
    BadgedBox(x + 400.0_f32.min(w - 80.0), y + 60.0, 40.0, 40.0, Some("3".to_string()), || {
        drawText("✉", x + 400.0_f32.min(w - 80.0) + 12.0, y + 72.0, 18.0, currentColorScheme().onSurface);
    });
    MaterialDivider(x + 16.0, y + 100.0, w - 32.0, 1.0, 16.0);

    groupBox(x, y + 120.0, w, 176.0, "DropdownMenu · AlertDialogWithButtons · BottomAppBarWithCutout");
    DropdownMenu(menuOpen, &menuItems, menuChoice, x + 16.0, y + 166.0, 160.0, 44.0, Modifier::default());
    AlertDialogWithButtons(
        x + 200.0, y + 166.0, 220.0, 120.0,
        "Delete?".into(), "This cannot be undone.".into(),
        || drawText("OK    Cancel", x + 216.0, y + 262.0, 12.0, currentColorScheme().primary),
    );
    BottomAppBarWithCutout(x + 440.0, y + 166.0, (w - 456.0).max(120.0), 48.0, Some(MaterialShape::Medium), || {
        drawText("FAB cutout", x + 456.0, y + 184.0, 11.0, currentColorScheme().onSurfaceVariant);
    });

    groupBox(x, y + 308.0, w, 132.0, "PullRefreshIndicator · SwipeToDismiss");
    PullRefreshIndicator(pull, x + 24.0, y + 344.0, 40.0, true);
    SwipeToDismiss(
        dismiss, x + 96.0, y + 344.0, 200.0, 48.0, &directions, 56.0,
        Box::new(move || drawText("background", x + 110.0, y + 360.0, 11.0, currentColorScheme().onPrimaryContainer)),
        || drawText("swipe me", x + 160.0, y + 360.0, 12.0, currentColorScheme().onSurface),
    );
}
