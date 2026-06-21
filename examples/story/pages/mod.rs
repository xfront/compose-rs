//! 页面注册表与分发器：`PAGES` 是「标题/图标/分组/说明/渲染函数」的唯一真源。
//!
//! 每页渲染函数签名统一为 `fn(&PageEnv, DockRect)`：在「文档」面板内容矩形内用现有
//! material3 控件排版；需要交互处经 `common::onClick` 登记矩形。各页是 `#[composable]`
//! 组合函数，展示 / 交互态用 `remember` 在页内记忆；`BuildPageBody` 按页 idx 派生
//! `childScope`（等价 KMP `key(page)`），保证不同页的槽位互不挤占。

mod animation;
mod basics;
mod containers;
mod data;
mod feedback;
mod navigation;
mod platform;
mod showcase;

use crate::common::{contentBottom, drawText, drawTextCentered, fillRect, PageEnv, DOC_BAR_W};
use crate::prelude::*;
use examples::story_i18n::tr;
use rustmp::material3::estimateTextWidth;

use self::animation::*;
use self::basics::*;
use self::containers::*;
use self::data::*;
use self::feedback::*;
use self::navigation::*;
use self::platform::*;
use self::showcase::*;

/// 单页元数据。
pub(crate) struct PageInfo {
    pub(crate) name: &'static str,
    pub(crate) icon: &'static str,
    pub(crate) group: &'static str,
    pub(crate) blurb: &'static str,
    pub(crate) render: fn(&PageEnv, DockRect),
}

const fn page(
    name: &'static str,
    icon: &'static str,
    group: &'static str,
    blurb: &'static str,
    render: fn(&PageEnv, DockRect),
) -> PageInfo {
    PageInfo { name, icon, group, blurb, render }
}

/// 分组顺序（侧栏按此顺序聚合页面）。
pub(crate) const GROUPS: &[&str] = &[
    "概览",
    "Basics",
    "Containers",
    "Navigation",
    "Feedback",
    "Data",
    "Platform",
    "动画",
    "Showcase",
];

/// 页面总数（供 `main` 限定数字键 / View 菜单范围）。
pub const PAGE_COUNT: usize = PAGES.len();

/// 按页名查下标（供 `main` 判定视频 / 导航页可见时的指针转发目标）。未命中返回 `usize::MAX`。
pub fn indexByName(name: &str) -> usize {
    PAGES.iter().position(|p| p.name == name).unwrap_or(usize::MAX)
}

pub(crate) const PAGES: &[PageInfo] = &[
    // 概览
    page("Overview", "★", "概览", "rustmp story：整窗 VS2022 停靠工作区，左侧导航、中间文档、外围工具面板。", page_overview),
    // Basics
    page("Buttons", "▣", "Basics", "Filled / Outlined / Text / Icon / FAB / Toggle 与各交互态。", page_buttons),
    page("Toggles", "☑", "Basics", "Checkbox / TriState / Radio / Switch 的选择语义。", page_toggles),
    page("Slider & Progress", "◑", "Basics", "滑杆数值输入与线性 / 圆形进度指示。", page_slider_progress),
    page("Text Field", "✎", "Basics", "输入框外观：SearchBar / 占位符 / 带值文本域。", page_text_field),
    page("Chips", "◈", "Basics", "Assist / Filter / Input 芯片与头像。", page_chips),
    page("Buttons Plus", "◣", "Basics", "Elevated / Tonal / Extended FAB / 自定义颜色与内容。", page_buttons_plus),
    page("Typography", "Aa", "Basics", "Material 3 字号缩放（display → label）。", page_typography),
    page("Indicators", "●", "Basics", "StatusDot / Kbd / Link / VerticalDivider。", page_indicators),
    page("ButtonGroup", "▥", "Basics", "分段单选按钮组（Day / Week / Month）。", page_button_group),
    page("ComboBox", "▾", "Basics", "可展开下拉选择器。", page_combo_box),
    page("OtpInput", "#", "Basics", "四格验证码输入外观。", page_otp_input),
    // Containers
    page("Cards & Panels", "▢", "Containers", "Card 三变体 / Panel / Divider / Badge。", page_cards),
    page("Surfaces & Groups", "▤", "Containers", "Surface / GroupBox / 占位图 / 头像组。", page_surfaces),
    // Navigation
    page("Tabs", "☰", "Navigation", "TabRow / Tabs 标签切换。", page_tabs),
    page("Rail & Drawer", "⌗", "Navigation", "NavigationRail / NavigationDrawer 侧边导航。", page_rail_drawer),
    page("Accordion & More", "⌄", "Navigation", "Accordion / Breadcrumb / Pagination 组合。", page_accordion_nav),
    page("App Bars", "⬓", "Navigation", "TopAppBar / BottomAppBar / NavigationBar / StatusBar。", page_app_bars),
    // Feedback
    page("Tooltip & Skeleton", "◌", "Feedback", "Tooltip / Skeleton / SkeletonText / EmptyState。", page_tooltip_skeleton),
    page("Dialogs & Alerts", "⚠", "Feedback", "AlertDialog / Popover / InlineAlert / Banner。", page_dialogs),
    page("Overlays", "◒", "Feedback", "Notification / NotificationStack / Snackbar / BottomSheet。", page_overlays),
    page("Rating", "★", "Feedback", "五星评分，点击写入选择态。", page_rating),
    page("ColorPicker", "◐", "Feedback", "HSV 色带取色与实时预览。", page_color_picker),
    page("TimePicker", "◷", "Feedback", "12 小时表盘与当前时间。", page_time_picker),
    page("DatePicker", "▦", "Feedback", "月网格日期选择与高亮。", page_date_picker),
    page("CommandPalette", "⌘", "Feedback", "命令搜索面板与候选列表。", page_command_palette),
    // Data
    page("Lists", "≡", "Data", "List / ListCustom / ListItem / GridView / TreeView。", page_lists),
    page("Tables", "▦", "Data", "DataTable 与 DescriptionList。", page_tables),
    page("Charts & Stepper", "▮", "Data", "21 种图型共用 ChartData / ChartOptions / Scale，含 Stepper。", page_charts),
    page("DiffView", "⇄", "Data", "并排差异行与增删着色。", page_diff_view),
    page("Markdown", "¶", "Data", "轻量 Markdown 排版：标题 / 列表 / 代码块。", page_markdown),
    page("Calendar", "▦", "Data", "月历网格与日期选择。", page_calendar),
    page("Chat", "✉", "Data", "左右消息气泡与点击反馈。", page_chat),
    // Platform
    page("Video", "▶", "Platform", "Mock 后端渐变演示源 + 自动隐藏播放控件。", page_video),
    page("Navigation 3", "⇄", "Platform", "NavDisplay 回退栈 + 转场 + 内联对话框叠层。", page_nav3),
    page("Windows & Modal", "⧉", "Platform", "多系统窗口与模态对话框（点按钮触发）。", page_windows),
    page("Async", "☁", "Platform", "异步任务的进度、加载态与完成提示。", page_async),
    // 动画：参考 compose-rs story `page_animation` 的实时动画演示。
    page("Animation", "◔", "动画", "缓动、弹簧、曲线与隐式动画的实时演示。", page_animation),
    // Showcase：参考 compose-rs 补齐的控件与 M2 形态控件。
    page("Widgets Plus", "✦", "Showcase", "InkWell / SpinBox / RichText / CodeBlock / Settings / Spinner / Shimmer。", page_widgets_plus),
    page("Interactive Extras", "⇆", "Showcase", "HoverCard / Carousel / PageIndicator / ExpansionTile / SearchableList。", page_interactive_extras),
    page("Material 2", "◫", "Showcase", "BottomNavigation / BadgedBox / DropdownMenu / SwipeToDismiss 等 M2 形态控件。", page_material2),
];

/// 按 `GROUPS` 聚合的侧栏分节：`(分组名, [(页下标, 页信息)])`。
pub(crate) fn navSections() -> Vec<(&'static str, Vec<(usize, &'static PageInfo)>)> {
    GROUPS
        .iter()
        .map(|g| (*g, PAGES.iter().enumerate().filter(|(_, p)| p.group == *g).collect()))
        .collect()
}

/// 「文档」面板正文：页头 hero + 选中页渲染 + Material3 Scrollbar 控件。
///
/// 滚动状态经 `rememberScrollState` 在本组合函数内记忆（KMP 标准用法）；
/// 绘制后把测量到的 contentSize/viewportSize 回填状态，Scrollbar 据此绘制并
/// 自登记拖拽 / 滚轮交互。无 story 侧 thread_local 几何快照。
#[composable]
pub(crate) fn BuildPageBody(env: &PageEnv, rect: DockRect) {
    let documentScroll = rememberScrollState(0.0);
    let idx = env.page.get().min(PAGES.len() - 1);
    let (x, y, w, h) = rect;
    let headerH = 96.0;
    buildPageTitle(idx, x, y, w, headerH);

    let view = (x, y + headerH + 12.0, w, (h - headerH - 12.0).max(0.0));
    let scroll = documentScroll.value().max(0.0);
    let composer = currentComposer();
    composer.clipRect(view.0, view.1, view.2, view.3);
    // 页函数指针都从同一调用点进入：按页 idx 派生独立子作用域，等价于
    // KMP 的 `key(page) { ... }`，各页的 remember 槽位互不挤占（切页不串位、回退仍在）。
    let child = composer.childScope(idx as u64, composer.sourceInfo(), composer.changed());
    let guard = enterComposer(child);
    (PAGES[idx].render)(env, (view.0, view.1 - scroll, view.2, view.3));
    drop(guard);
    composer.restoreClip();

    // 组合期测量回填：内容底边（绝对坐标）− 视口顶 + 当前偏移 = 内容总尺寸。
    let contentH = (contentBottom() - view.1 + scroll).max(view.3);
    documentScroll.setContentSize(contentH);
    documentScroll.setViewportSize(view.3);

    // Scrollbar 控件：仅溢出时绘制轨道 / 滑块，并自登记拖拽 / 滚轮交互。
    rustmp_call!(
        Scrollbar,
        documentScroll,
        view,
        DOC_BAR_W,
        ScrollbarOrientation::Vertical
    );
}

/// 页头 hero：分组徽标 + 图标水印 + 标题 + 一句话说明。
fn buildPageTitle(idx: usize, x: f32, y: f32, w: f32, h: f32) {
    let scheme = currentColorScheme();
    let info = &PAGES[idx];
    let group = tr(info.group).to_uppercase();
    fillRect(x, y, w, h, scheme.surfaceContainerLow);
    // 右侧大号水印图标。
    drawTextCentered(info.icon, x + w - 56.0, y + h / 2.0 - 22.0, 44.0, scheme.primaryContainer);
    // 分组徽标 + 页码。
    drawText(&group, x + 24.0, y + 16.0, 10.5, scheme.primary);
    drawText(
        &format!("{:02} / {}", idx + 1, PAGES.len()),
        x + 24.0 + textW(&group, 10.5) + 12.0,
        y + 16.0,
        10.5,
        scheme.onSurfaceVariant,
    );
    // 标题 + 说明。
    let titleStyle = currentTypography().headlineSmall;
    drawText(&tr(info.name), x + 24.0, y + 36.0, titleStyle.fontSize, scheme.onSurface);
    drawText(
        &tr(info.blurb),
        x + 24.0,
        y + 36.0 + titleStyle.fontSize + 6.0,
        12.5,
        scheme.onSurfaceVariant,
    );
}

fn textW(text: &str, size: f32) -> f32 {
    estimateTextWidth(text, size)
}

/// 概览页：说明外壳结构 + 快速切页按钮表。
fn page_overview(env: &PageEnv, rect: DockRect) {
    let _ = env;
    let scheme = currentColorScheme();
    let (x, y, _w, _h) = rect;
    drawText(
        &tr("外壳结构：顶栏（标题 / 菜单 / ribbon）→ 停靠工作区 → 状态栏。左侧「解决方案资源管理器」列出全部页面，点击即切换中间「文档」面板。"),
        x + 8.0,
        y + 8.0,
        13.5,
        scheme.onSurfaceVariant,
    );
    drawText(
        &tr("试试：点侧栏条目切页 · 拖标签头停靠 · 双击标签最大化 · 右键标签打开菜单。"),
        x + 8.0,
        y + 40.0,
        13.0,
        scheme.onSurface,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compose_rs_story_examples_are_registered() {
        assert_eq!(PAGE_COUNT, 41);
        for name in [
            "Rating", "ColorPicker", "TimePicker", "DatePicker", "CommandPalette",
            "ButtonGroup", "ComboBox", "OtpInput", "DiffView", "Markdown", "Calendar", "Chat",
            "Widgets Plus", "Interactive Extras", "Material 2", "Animation", "Async",
        ] {
            let index = indexByName(name);
            assert!(index < PAGE_COUNT, "{name} 应在页面注册表中");
            assert_eq!(PAGES[index].name, name);
        }
        assert_eq!(PAGES[indexByName("Rating")].group, "Feedback");
        assert_eq!(PAGES[indexByName("ButtonGroup")].group, "Basics");
        assert_eq!(PAGES[indexByName("Chat")].group, "Data");
        assert_eq!(PAGES[indexByName("Material 2")].group, "Showcase");
        assert_eq!(PAGES[indexByName("Animation")].group, "动画");
        // 锁定 Animation 的页序（story_app 默认打开它）。
        assert_eq!(indexByName("Animation"), 37);
    }

    #[test]
    fn nav_sections_cover_all_pages() {
        let sections = navSections();
        let total: usize = sections.iter().map(|(_, items)| items.len()).sum();
        assert_eq!(total, PAGE_COUNT);
        assert!(sections.iter().any(|(group, _)| *group == "Feedback"));
        assert!(sections.iter().any(|(group, _)| *group == "Data"));
        assert!(sections.iter().any(|(group, items)| *group == "动画" && items.len() == 1));
        assert!(sections.iter().any(|(group, items)| *group == "Showcase" && items.len() == 3));
    }
}
