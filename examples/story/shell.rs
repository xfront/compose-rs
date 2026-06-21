//! 应用外壳：标题栏 / 菜单栏（含浮层下拉）/ 外观 ribbon / 状态栏 + 六个停靠面板内容。
//!
//! 整窗就是一棵停靠树；本模块负责树外的顶栏与状态栏，以及树内各面板 `registerDockPanel`
//! 内容闭包实际调用的渲染函数。所有外壳交互用 `Modifier::new().click(...)` 传给
//! `Clickable` / 控件，由控件内部登记事件，宿主只统一派发。

use std::rc::Rc;

use crate::common::*;
use crate::pages::{indexByName, BuildPageBody, PAGES};
use crate::prelude::*;
use examples::story_i18n::tr;

/// 顶部菜单栏标签。
pub(crate) const MENUS: &[&str] = &["File", "View", "Theme", "Help"];
pub(crate) const MENU_LABEL_W: f32 = 76.0;
pub(crate) const MENU_ITEM_H: f32 = 26.0;
pub(crate) const MENU_DROP_W: f32 = 220.0;
/// `MenuAction(menu, TOGGLE)` 表示点击顶部标签（开 / 关该菜单）。
pub const TOGGLE: usize = usize::MAX;

/// 外壳根组合：清空登记表 → 顶栏 → 停靠区 → 浮层菜单 → 状态栏。
#[allow(non_snake_case)]
#[composable]
pub fn Shell(env: PageEnv, dockState: DockState, openMenuState: MutableState<i8>) {
    beginFrame();
    // 功能区 UI 状态由外壳组合函数自己记忆（KMP remember 范式）。
    let ribbonTab = remember(|| mutableStateOf(0_usize));
    let ribbonCollapsed = remember(|| mutableStateOf(false));
    // 读顶层状态触发整窗重组（切页 / 切主题 / 开合菜单）。
    let dark = composer.read(env.dark);
    let palette = composer.read(env.palette);
    let glass = composer.read(liquidGlassState());
    let page = composer.read(env.page);
    let openMenu = composer.read(openMenuState);
    let collapsed = composer.read(ribbonCollapsed);
    let (width, height) = composer.read(env.windowSize);
    let layout = shellLayout(width, height, collapsed);

    let scheme = currentColorScheme();
    // 背景铺满；玻璃态额外铺高饱和光斑，让 backdrop blur 可见。
    fillRect(0.0, 0.0, layout.width, layout.height, scheme.surfaceContainerLowest);
    if glass {
        glassWallpaper(scheme, layout.width, layout.height);
    }

    titleBar(dark, palette, glass, env.palette, layout.width);
    menuBar(dark, palette, openMenuState, layout.width);
    ribbonBar(
        dark,
        palette,
        glass,
        collapsed,
        env.palette,
        ribbonTab,
        ribbonCollapsed,
        env.actionCount,
        layout.width,
    );

    // 停靠工作区（占据 chrome 与状态栏之间，随窗口尺寸变化）。
    rustmp_call!(
        DockArea,
        dockState,
        layout.dockX,
        layout.dockY,
        layout.dockW,
        layout.dockH
    );

    // 浮层菜单：后绘 → 覆盖停靠区之上。
    if openMenu >= 0 {
        menuDropdown(dark, palette, openMenu as usize, layout.height);
    }

    statusBar(page, env.actionCount.get(), layout);
}

/// 壁纸光斑的「桌面级」配色：固定高饱和色相 + 主题 `primary` 轻混，
/// 这样换 Ocean / Forest / Amber / Rose 时壁纸也会跟着变调（对齐 compose-rs `blob_color`）。
fn blobColor(vivid: Color, primary: Color, dark: bool) -> Color {
    let mut color = [
        vivid[0] * 0.78 + primary[0] * 0.22,
        vivid[1] * 0.78 + primary[1] * 0.22,
        vivid[2] * 0.78 + primary[2] * 0.22,
        1.0,
    ];
    if dark {
        color = [
            color[0] * 0.72 + 0.28,
            color[1] * 0.72 + 0.28,
            color[2] * 0.72 + 0.28,
            1.0,
        ];
    }
    color
}

/// 液态玻璃壁纸：主题驱动的同心光斑，换色板时整体色调跟随变化。
#[allow(non_snake_case)]
#[composable]
fn glassWallpaper(scheme: ColorScheme, width: f32, height: f32) {
    let dark = scheme.isDark();
    let gain: f32 = if dark { 1.35 } else { 1.0 };
    let primary = scheme.primary;
    let blobs = [
        (0.18_f32, 0.22_f32, 1.0_f32, [0x5B as f32 / 255.0, 0x4B as f32 / 255.0, 1.0, 1.0], 0.55_f32),
        (0.82, 0.30, 0.85, [1.0, 0x4F as f32 / 255.0, 0xA3 as f32 / 255.0, 1.0], 0.48),
        (0.55, 0.86, 0.95, [0x18 as f32 / 255.0, 0xC2 as f32 / 255.0, 1.0, 1.0], 0.42),
        (0.30, 0.72, 0.60, [0x2B as f32 / 255.0, 0xE3 as f32 / 255.0, 0xA6 as f32 / 255.0, 1.0], 0.30),
    ];
    let baseRadius = width.max(height) * 0.45;
    for (cx, cy, scale, vivid, peak) in blobs {
        let color = blobColor(vivid, primary, dark);
        let radius = baseRadius * scale;
        let mut accumulated = 0.0f32;
        for ring in 0..12 {
            let fraction = 1.0 - ring as f32 / 12.0;
            let wanted = (peak * gain).min(0.92) * (1.0 - fraction * fraction * (3.0 - 2.0 * fraction));
            let alpha = (wanted - accumulated) / (1.0 - accumulated);
            if alpha > 0.0 {
                let size = radius * 2.0 * fraction;
                fillRRect(
                    width * cx - size * 0.5,
                    height * cy - size * 0.5,
                    size,
                    size,
                    size * 0.5,
                    [color[0], color[1], color[2], alpha],
                );
            }
            accumulated = wanted;
        }
    }
}

// ══════════════════════════ 标题栏 ══════════════════════════

#[allow(non_snake_case)]
#[composable]
fn titleBar(dark: bool, palette: usize, glass: bool, paletteState: MutableState<usize>, width: f32) {
    let scheme = currentColorScheme();
    fillRect(0.0, 0.0, width, TITLE_H, scheme.surfaceContainer);
    // 品牌标：primary→tertiary 双色块。
    fillRRect(14.0, 12.0, 24.0, 24.0, 7.0, scheme.primary);
    drawTextCentered("▦", 26.0, 15.0, 15.0, scheme.onPrimary);
    drawText("rustmp", 48.0, 12.0, 15.0, scheme.onSurface);
    drawText(&tr("Jetpack Compose architecture · GPU accelerated"), 48.0, 29.0, 10.5, scheme.onSurfaceVariant);
    drawText(&tr("Story — Compose Showcase"), width / 2.0 - 90.0, 17.0, 12.5, scheme.onSurfaceVariant);

    // 标题栏中间空白区：拖动移动窗口（品牌区与右侧按钮区不参与拖动）。
    let dragX = 200.0_f32;
    let langX = width - 352.0;
    let dragW = (langX - dragX - 8.0).max(0.0);
    if dragW > 0.0 {
        onDragWindow(dragX, 0.0, dragW, TITLE_H);
    }

    // 右侧外观按钮：语言 / 预设 / 液态玻璃 / 明暗。
    let paletteX = width - 312.0;
    let glassX = width - 272.0;
    let lightX = width - 232.0;
    let darkX = width - 192.0;
    drawTextCentered("文", langX + 14.0, 14.0, 17.0, scheme.primary);
    drawTextCentered("◐", paletteX + 14.0, 14.0, 17.0, scheme.primary);
    drawTextCentered("◇", glassX + 14.0, 14.0, 17.0, if glass { scheme.primary } else { scheme.onSurfaceVariant });
    drawTextCentered("☀", lightX + 14.0, 14.0, 18.0, if dark { scheme.onSurfaceVariant } else { scheme.primary });
    drawTextCentered("☾", darkX + 14.0, 14.0, 18.0, if dark { scheme.primary } else { scheme.onSurfaceVariant });
    rustmp_call!(Clickable, Modifier::new().click(move || StoryActions::setLocale(currentLocale().next())), langX, 8.0, 34.0, 32.0, || {});
    rustmp_call!(Clickable, Modifier::new().click(move || StoryActions::setPalette(paletteState, (palette + 1) % THEME_PRESETS.len())), paletteX, 8.0, 34.0, 32.0, || {});
    rustmp_call!(Clickable, Modifier::new().click(StoryActions::toggleGlass), glassX, 8.0, 34.0, 32.0, || {});
    rustmp_call!(Clickable, Modifier::new().click(move || StoryActions::mode(false)), lightX, 8.0, 34.0, 32.0, || {});
    rustmp_call!(Clickable, Modifier::new().click(move || StoryActions::mode(true)), darkX, 8.0, 34.0, 32.0, || {});

    // 最右侧窗口控制：最小化 / 最大化 / 关闭（自绘，替代系统标题栏按钮）。
    let minX = width - 146.0;
    let maxX = width - 100.0;
    let closeX = width - 54.0;
    let hover = scheme.onSurfaceVariant;
    fillRect(minX, 8.0, 46.0, 32.0, scheme.surfaceContainer);
    fillRect(maxX, 8.0, 46.0, 32.0, scheme.surfaceContainer);
    fillRect(closeX, 8.0, 46.0, 32.0, scheme.surfaceContainer);
    drawTextCentered("−", minX + 23.0, 13.0, 20.0, hover);
    drawTextCentered("□", maxX + 23.0, 13.0, 14.0, hover);
    drawTextCentered("✕", closeX + 23.0, 13.0, 15.0, hover);
    rustmp_call!(Clickable, Modifier::new().click(StoryActions::minimizeWindow), minX, 8.0, 46.0, 32.0, || {});
    rustmp_call!(Clickable, Modifier::new().click(StoryActions::toggleMaximizeWindow), maxX, 8.0, 46.0, 32.0, || {});
    rustmp_call!(Clickable, Modifier::new().click(StoryActions::closeWindow), closeX, 8.0, 46.0, 32.0, || {});
}

// ══════════════════════════ 菜单栏 ══════════════════════════

#[allow(non_snake_case)]
#[composable]
fn menuBar(dark: bool, palette: usize, openMenuState: MutableState<i8>, width: f32) {
    let scheme = schemeForPreset(palette, dark);
    let y = TITLE_H;
    let composer = currentComposer();
    fillRect(0.0, y, width, MENU_H, scheme.surfaceContainerHigh);
    for (i, label) in MENUS.iter().enumerate() {
        let lx = 8.0 + i as f32 * MENU_LABEL_W;
        let selected = composer.read(openMenuState) == i as i8;
        if selected {
            fillRRect(lx, y + 4.0, MENU_LABEL_W - 8.0, MENU_H - 8.0, 6.0, scheme.secondaryContainer);
        }
        drawText(&tr(label), lx + 12.0, y + (MENU_H - 14.0) / 2.0, 13.0, scheme.onSurface);
        rustmp_call!(Clickable, Modifier::new().click(move || StoryActions::menuAction(i as u8, TOGGLE)), lx, y, MENU_LABEL_W, MENU_H, || {});
        // 已有菜单打开时，悬浮其它顶层菜单即可左右切换。
        EventModifier::hoverable(
            true,
            move || {
                let current = openMenuState.peek();
                if current >= 0 && current != i as i8 {
                    openMenuState.set(i as i8);
                }
            },
            || {},
        )
        .applyTo(&composer, lx, y, MENU_LABEL_W, MENU_H);
    }
}

/// 第 `menu` 项的下拉条目文案。
pub(crate) fn menuItems(menu: usize) -> Vec<String> {
    match menu {
        0 => vec![tr("New window"), tr("Modal dialog"), tr("Exit")],
        1 => {
            let mut v: Vec<String> = PAGES.iter().map(|p| tr(p.name)).collect();
            v.push(tr("重置窗口布局"));
            v
        }
        2 => {
            let mut v: Vec<String> = THEME_PRESETS
                .iter()
                .map(|p| format!("{}{}", tr("Palette: "), tr(p.name)))
                .collect();
            v.push(tr("Light theme"));
            v.push(tr("Dark theme"));
            v.push(tr("Liquid glass"));
            v
        }
        _ => vec![tr("About rustmp")],
    }
}

#[allow(non_snake_case)]
#[composable]
fn menuDropdown(dark: bool, palette: usize, menu: usize, windowHeight: f32) {
    /// 面板底边到状态栏的间隙；面板最高到窗体剩余高度，不超出窗体。
    const MENU_DROP_BOTTOM_GAP: f32 = STATUS_H + 8.0;
    /// 极矮窗口下的最小可视高度（保证至少露出 3 项 + 内边距）。
    const MENU_DROP_MIN_H: f32 = MENU_ITEM_H * 3.0 + 12.0;
    const MENU_DROP_PAD: f32 = 6.0;
    let scheme = schemeForPreset(palette, dark);
    let composer = currentComposer();
    let items = menuItems(menu);
    let x = 8.0 + menu as f32 * MENU_LABEL_W;
    let y = TITLE_H + MENU_H;
    let contentH = items.len() as f32 * MENU_ITEM_H + MENU_DROP_PAD * 2.0;
    // 可用高度 = 菜单栏底部到状态栏上方；内容不超过可用高度时面板全展开、无滚动条。
    let availableH = (windowHeight - y - MENU_DROP_BOTTOM_GAP).max(MENU_DROP_MIN_H);
    let height = contentH.min(availableH);
    let scroll = rememberWithKeys(&[menu as u64], || rememberScrollState(0.0));
    scroll.setViewportSize(height);
    scroll.setContentSize(contentH);
    let offset = scroll.value();
    fillRRect(x, y, MENU_DROP_W, height, 8.0, scheme.surfaceContainer);
    drawText("▼", x + MENU_DROP_W + 6.0, y + 6.0, 12.0, scheme.surface);
    // 只有内容超出可用高度才需要滚动：此时才注册滚轮区并显示滚动条。
    let overflow = scroll.maxValue() > 0.0;
    if overflow {
        // 滚轮 / 触控板在整块面板上生效。
        EventModifier::scrollable(true, move |delta| {
            scroll.dispatchRawDelta(delta);
        })
        .applyTo(&composer, x, y, MENU_DROP_W, height);
    }
    composer.clipRect(x, y, MENU_DROP_W, height);
    for (i, item) in items.iter().enumerate() {
        let iy = y + MENU_DROP_PAD + i as f32 * MENU_ITEM_H - offset;
        if iy + MENU_ITEM_H < y || iy > y + height {
            continue;
        }
        let hitY = iy.max(y);
        let hitBottom = (iy + MENU_ITEM_H).min(y + height);
        if hitBottom <= hitY {
            continue;
        }
        drawText(item, x + 16.0, iy + 5.0, 12.5, scheme.onSurface);
        rustmp_call!(
            Clickable,
            Modifier::new().click(move || StoryActions::menuAction(menu as u8, i)),
            x + 4.0,
            hitY,
            MENU_DROP_W - 12.0,
            hitBottom - hitY,
            || {}
        );
    }
    composer.restoreClip();
    if overflow {
        let trackH = height - MENU_DROP_PAD * 2.0;
        let thumbH = (trackH * height / contentH).max(16.0);
        let thumbY = y
            + MENU_DROP_PAD
            + (trackH - thumbH) * (offset / scroll.maxValue());
        fillRRect(
            x + MENU_DROP_W - 6.0,
            thumbY,
            3.0,
            thumbH,
            1.5,
            scheme.surfaceContainerHighest,
        );
    }
}

// ══════════════════════════ 外观 ribbon ══════════════════════════

const CMD_LIGHT: u64 = 1;
const CMD_DARK: u64 = 2;
const CMD_PALETTE_BASE: u64 = 10;
const CMD_GLASS: u64 = 100;
const CMD_OPEN_EXTRA: u64 = 120;
const CMD_OPEN_MODAL: u64 = 121;
/// `CMD_PAGE_BASE + PAGES 下标` 切页。
const CMD_PAGE_BASE: u64 = 200;
/// 其余演示命令只累加点击计数（状态栏可见）。
const CMD_BUMP_BASE: u64 = 300;
const CMD_LAUNCHER_BASE: u64 = 800;
/// `CMD_LOCALE_BASE + 0/1/2/3` 对应简中 / 繁中 / 韩文 / 英文。
const CMD_LOCALE_BASE: u64 = 900;

/// Office 风格的多标签 Ribbon：Home / Insert / View / Appearance。
fn storyRibbonModel(dark: bool, palette: usize, glass: bool) -> RibbonModel {
    let bump = |label: &str, glyph: &str, id: u64| {
        RibbonItem::new(label, glyph, RibbonCommandId(id))
    };
    let page = |label: &str, glyph: &str, name: &str| {
        RibbonItem::new(label, glyph, RibbonCommandId(CMD_PAGE_BASE + indexByName(name) as u64))
    };

    let home = RibbonTab::new(
        tr("Home"),
        vec![
            RibbonGroup::new(
                tr("Clipboard"),
                vec![
                    bump(&tr("Paste"), "▤", CMD_BUMP_BASE).large(),
                    bump(&tr("Cut"), "✂", CMD_BUMP_BASE + 1),
                    bump(&tr("Copy"), "⧉", CMD_BUMP_BASE + 2),
                    bump(&tr("Format"), "✎", CMD_BUMP_BASE + 3),
                ],
            )
            .launcher(RibbonCommandId(CMD_LAUNCHER_BASE)),
            RibbonGroup::new(
                tr("Font"),
                vec![
                    bump(&tr("Font"), "A", CMD_BUMP_BASE + 10).large(),
                    bump(&tr("Bold"), "B", CMD_BUMP_BASE + 11),
                    bump(&tr("Italic"), "I", CMD_BUMP_BASE + 12),
                    bump(&tr("Underline"), "U", CMD_BUMP_BASE + 13),
                ],
            ),
            RibbonGroup::new(
                tr("Paragraph"),
                vec![
                    bump(&tr("Align"), "☰", CMD_BUMP_BASE + 20).large(),
                    bump(&tr("Bullets"), "•", CMD_BUMP_BASE + 21),
                    bump(&tr("Numbers"), "1.", CMD_BUMP_BASE + 22),
                    bump(&tr("Indent"), "⇥", CMD_BUMP_BASE + 23),
                ],
            ),
        ],
    );

    let insert = RibbonTab::new(
        tr("Insert"),
        vec![
            RibbonGroup::new(
                tr("Tables"),
                vec![
                    page(&tr("Table"), "▦", "Tables").large(),
                    page(&tr("Chart"), "▮", "Charts & Stepper"),
                    bump(&tr("Picture"), "▧", CMD_BUMP_BASE + 30),
                ],
            ),
            RibbonGroup::new(
                tr("Illustrations"),
                vec![
                    bump(&tr("Shapes"), "◇", CMD_BUMP_BASE + 31).large(),
                    bump(&tr("Icons"), "✦", CMD_BUMP_BASE + 32),
                ],
            ),
            RibbonGroup::new(
                tr("Links"),
                vec![
                    bump(&tr("Link"), "↗", CMD_BUMP_BASE + 33),
                    bump(&tr("Bookmark"), "★", CMD_BUMP_BASE + 34),
                ],
            ),
        ],
    );

    let view = RibbonTab::new(
        tr("View"),
        vec![
            RibbonGroup::new(
                tr("Pages"),
                vec![
                    page(&tr("Buttons"), "▣", "Buttons").large(),
                    page(&tr("Charts"), "▮", "Charts & Stepper").large(),
                    page(&tr("Lists"), "≡", "Lists"),
                    page(&tr("Video"), "▶", "Video"),
                ],
            ),
            RibbonGroup::new(
                tr("Window"),
                vec![
                    RibbonItem::new(tr("New window"), "⧉", RibbonCommandId(CMD_OPEN_EXTRA)).large(),
                    RibbonItem::new(tr("Modal"), "▢", RibbonCommandId(CMD_OPEN_MODAL)),
                ],
            ),
        ],
    );

    let paletteItems: Vec<RibbonItem> = THEME_PRESETS
        .iter()
        .enumerate()
        .map(|(index, preset)| {
            RibbonItem::new(
                tr(preset.name),
                "●",
                RibbonCommandId(CMD_PALETTE_BASE + index as u64),
            )
            .selected(index == palette)
        })
        .collect();
    let localeItems = vec![
        RibbonItem::new(tr("简体中文"), "文", RibbonCommandId(CMD_LOCALE_BASE)),
        RibbonItem::new(tr("繁體中文"), "文", RibbonCommandId(CMD_LOCALE_BASE + 1)),
        RibbonItem::new(tr("한국어"), "文", RibbonCommandId(CMD_LOCALE_BASE + 2)),
        RibbonItem::new(tr("English"), "文", RibbonCommandId(CMD_LOCALE_BASE + 3)),
    ];
    let appearance = RibbonTab::new(
        tr("Appearance"),
        vec![
            RibbonGroup::new(
                tr("Theme"),
                vec![
                    RibbonItem::new(tr("Light"), "☀", RibbonCommandId(CMD_LIGHT))
                        .large()
                        .selected(!dark),
                    RibbonItem::new(tr("Dark"), "☾", RibbonCommandId(CMD_DARK))
                        .large()
                        .selected(dark),
                ],
            ),
            RibbonGroup::new(tr("Palette"), paletteItems)
                .launcher(RibbonCommandId(CMD_LAUNCHER_BASE + 1)),
            RibbonGroup::new(
                tr("Effects"),
                vec![
                    RibbonItem::new(tr("Liquid glass"), "◇", RibbonCommandId(CMD_GLASS))
                        .large()
                        .selected(glass),
                    bump(&tr("Reset"), "↺", CMD_BUMP_BASE + 90),
                ],
            ),
            RibbonGroup::new(tr("Language"), localeItems),
        ],
    );

    RibbonModel::new(vec![home, insert, view, appearance])
}

/// 直接执行 Ribbon 命令语义；返回是否已识别。
fn runRibbonCommand(
    command: RibbonCommandId,
    paletteState: MutableState<usize>,
    actionCount: MutableState<u32>,
) -> bool {
    let id = command.0;
    if id >= CMD_BUMP_BASE && id < CMD_LAUNCHER_BASE {
        StoryActions::bump(actionCount);
        return true;
    }
    match id {
        CMD_LIGHT => StoryActions::mode(false),
        CMD_DARK => StoryActions::mode(true),
        CMD_GLASS => StoryActions::toggleGlass(),
        CMD_OPEN_EXTRA => StoryActions::openExtra(),
        CMD_OPEN_MODAL => StoryActions::openModal(),
        n if n >= CMD_PALETTE_BASE && n < CMD_PALETTE_BASE + THEME_PRESETS.len() as u64 => {
            StoryActions::setPalette(paletteState, (n - CMD_PALETTE_BASE) as usize)
        }
        n if n >= CMD_PAGE_BASE && n < CMD_PAGE_BASE + PAGES.len() as u64 => {
            StoryActions::selectPage((n - CMD_PAGE_BASE) as usize)
        }
        n if n >= CMD_LAUNCHER_BASE && n < CMD_LAUNCHER_BASE + 100 => {
            StoryActions::bump(actionCount)
        }
        n if n >= CMD_LOCALE_BASE && n < CMD_LOCALE_BASE + 4 => {
            let locale = match n - CMD_LOCALE_BASE {
                0 => Locale::ZhCn,
                1 => Locale::ZhTw,
                2 => Locale::Ko,
                _ => Locale::En,
            };
            StoryActions::setLocale(locale)
        }
        _ => return false,
    }
    true
}

#[allow(non_snake_case)]
#[composable]
fn ribbonBar(
    dark: bool,
    palette: usize,
    glass: bool,
    _collapsed: bool,
    paletteState: MutableState<usize>,
    tabState: MutableState<usize>,
    collapseState: MutableState<bool>,
    actionCount: MutableState<u32>,
    width: f32,
) {
    let y = TITLE_H + MENU_H;
    let model = storyRibbonModel(dark, palette, glass);
    let state = RibbonState::from_states(tabState, collapseState);
    // 命令回调只做语义分发；Tab / 命令 / launcher / 折叠命中由 RibbonWithState 内部登记。
    let on_command = Rc::new(move |command: RibbonCommandId| {
        runRibbonCommand(command, paletteState, actionCount);
    });
    // 显式提供当前亮暗色板：不依赖上层 CompositionLocal 是否把新值传到本组。
    CompositionLocalProvider(localColorScheme(), schemeForPreset(palette, dark), move || {
        rustmp_call!(
            RibbonWithState,
            state,
            model,
            on_command,
            0.0,
            y,
            width,
            RIBBON_H
        );
    });
}

// ══════════════════════════ 状态栏 ══════════════════════════

#[allow(non_snake_case)]
#[composable]
fn statusBar(page: usize, clicks: u32, layout: ShellLayout) {
    let scheme = currentColorScheme();
    let y = layout.height - STATUS_H;
    fillRect(0.0, y, layout.width, STATUS_H, scheme.surfaceContainer);
    let group = PAGES[page.min(PAGES.len() - 1)].group;
    let name = PAGES[page.min(PAGES.len() - 1)].name;
    drawText(
        &format!("{}  ·  {}", tr(group), tr(name)),
        12.0,
        y + 6.0,
        12.0,
        scheme.onSurfaceVariant,
    );
    drawText(
        &format!(
            "{} {}  ·  {}  ·  {} {}  ·  rustmp",
            PAGES.len(),
            tr("pages"),
            tr("docking workspace"),
            tr("clicks"),
            clicks
        ),
        layout.width - 280.0,
        y + 6.0,
        12.0,
        scheme.onSurfaceVariant,
    );
}

// ══════════════════════════ 停靠面板内容 ══════════════════════════

/// 侧栏「解决方案资源管理器」：分组页面列表（内容溢出时右侧滚动条）；点行切页。
#[composable]
pub fn SidebarContent(env: &PageEnv, rect: DockRect) {
    let sidebarScroll = rememberScrollState(0.0);
    let scheme = currentColorScheme();
    let composer = currentComposer();
    let (x, y, w, h) = rect;
    let current = env.page.get();
    // 对齐 KMP `LaunchedEffect(current)`：选中页变化时把目标行带入视口，
    // 不再从组合外事件回调里命令式抓取滚动状态。
    launchedEffect(&[current as u64], move |_| {
        if let (Some(g), Some(top)) = (sidebarScroll.geometry(), sidebarPageTop(current)) {
            let max = sidebarScroll.maxValue();
            let cur = sidebarScroll.value().clamp(0.0, max);
            let mut want = cur;
            if top < cur {
                want = top;
            } else if top + SIDE_ROW_H > cur + g.viewH {
                want = top + SIDE_ROW_H - g.viewH;
            }
            sidebarScroll.scrollTo(want.clamp(0.0, max));
        }
    });
    drawText(&tr("解决方案资源管理器"), x + 10.0, y + 6.0, 12.0, scheme.primary);

    // 可滚动视口（标题下方）：尺寸回填 ScrollState，由 Scrollbar 控件算溢出与几何。
    let viewY = y + SIDE_HEADER_H;
    let viewH = (h - SIDE_HEADER_H).max(0.0);
    let contentH = sidebarContentHeight();
    sidebarScroll.setContentSize(contentH);
    sidebarScroll.setViewportSize(viewH);
    let maxScroll = sidebarScroll.maxValue();
    let barW = if maxScroll > 0.5 { SIDE_BAR_W } else { 0.0 };
    let rowW = (w - 16.0 - barW).max(0.0);
    let scroll = sidebarScroll.value().clamp(0.0, maxScroll);

    for row in sidebarRows() {
        let ry = viewY + row.top - scroll;
        // 仅绘制完全落入视口的行（整块裁剪，避免溢出顶部标题带 / 底部边缘）。
        if ry < viewY - 0.5 || ry + row.height > viewY + viewH + 0.5 {
            continue;
        }
        match row.kind {
            SideRowKind::Group(group) => {
                drawText(&tr(group), x + 12.0, ry + 4.0, 11.0, scheme.onSurfaceVariant);
            }
            SideRowKind::Page(idx) => {
                let info = &PAGES[idx];
                let selected = idx == current;
                if selected {
                    fillRRect(x + 8.0, ry, rowW, 24.0, 6.0, scheme.secondaryContainer);
                }
                drawText(info.icon, x + 16.0, ry + 5.0, 13.0, if selected { scheme.onSecondaryContainer } else { scheme.onSurfaceVariant });
                drawText(&tr(info.name), x + 38.0, ry + 5.0, 12.5, if selected { scheme.onSecondaryContainer } else { scheme.onSurface });
                rustmp_call!(Clickable, Modifier::new().click(move || StoryActions::selectPage(idx)), x + 8.0, ry, rowW, 24.0, || {});
            }
        }
    }

    // Material3 Scrollbar：溢出时绘制轨道 / 滑块，并自登记拖拽 / 滚轮交互。
    rustmp_call!(
        Scrollbar,
        sidebarScroll,
        (x, viewY, w, viewH),
        SIDE_BAR_W,
        ScrollbarOrientation::Vertical
    );
}

/// 文档面板：渲染当前选中页。
pub fn documentsContent(env: &PageEnv, rect: DockRect) {
    let (x, y, w, h) = rect;
    let scheme = schemeForPreset(env.palette.get(), env.dark.get());
    CompositionLocalProvider(localColorScheme(), scheme, move || {
        rustmp_call!(BuildPageBody, env, (x + 10.0, y + 10.0, (w - 20.0).max(0.0), (h - 20.0).max(0.0)));
    });
}

/// 工具箱面板：控件名清单。
pub fn toolboxContent(rect: DockRect) {
    let scheme = currentColorScheme();
    let (x, y, _w, h) = rect;
    let names = [
        "Button", "Text", "Checkbox", "Switch", "Slider", "Card", "Chip", "Tabs",
        "TextField", "Progress", "Badge", "Divider", "DataTable", "Stepper", "Avatar",
    ];
    for (i, name) in names.iter().enumerate() {
        let iy = y + 8.0 + i as f32 * 22.0;
        if iy + 16.0 > y + h {
            break;
        }
        drawText("▪", x + 12.0, iy, 12.0, scheme.primary);
        drawText(name, x + 30.0, iy, 12.5, scheme.onSurfaceVariant);
    }
}

/// 输出面板：模拟构建日志。
pub fn outputContent(rect: DockRect) {
    let scheme = currentColorScheme();
    let (x, y, _w, _h) = rect;
    let lines = [
        "> cargo build --workspace",
        "   Compiling rustmp-material3 v0.1.0",
        "   Compiling rustmp-extra v0.1.0",
        "    Finished dev [unoptimized + debuginfo] target(s)",
    ];
    for (i, line) in lines.iter().enumerate() {
        drawText(line, x + 12.0, y + 10.0 + i as f32 * 20.0, 12.0, scheme.onSurfaceVariant);
    }
}

/// 错误列表面板。
pub fn errorsContent(rect: DockRect) {
    let scheme = currentColorScheme();
    let (x, y, _w, _h) = rect;
    drawText(&tr("✓ 0 个错误 · 0 个警告 · 0 条消息"), x + 12.0, y + 12.0, 12.5, scheme.onSurfaceVariant);
}

/// 属性面板：当前页元数据。
pub fn propertiesContent(env: &PageEnv, rect: DockRect) {
    let scheme = currentColorScheme();
    let (x, y, _w, _h) = rect;
    let idx = env.page.get().min(PAGES.len() - 1);
    let info = &PAGES[idx];
    drawText(
        &format!("{}{}", tr("页面: "), tr(info.name)),
        x + 12.0,
        y + 12.0,
        12.5,
        scheme.onSurface,
    );
    drawText(
        &format!("{}{}", tr("分组: "), tr(info.group)),
        x + 12.0,
        y + 36.0,
        12.0,
        scheme.onSurfaceVariant,
    );
    drawText(
        &format!("{} {} / {} {}", idx + 1, tr("page"), PAGES.len(), tr("pages")),
        x + 12.0,
        y + 58.0,
        12.0,
        scheme.onSurfaceVariant,
    );
    drawText(&tr(info.blurb), x + 12.0, y + 84.0, 11.5, scheme.onSurfaceVariant);
}

// ══════════════════════════ 停靠装配（desktop / 平台入口共用）══════════════════════════

/// 一次完成「注册六个面板 → 默认布局树 → 停靠会话」，供所有入口复用。
///
/// 组合期记住 story 的整套停靠会话：六个面板只注册一次，默认树只在首次组合构造，
/// 之后分割比例 / 标签活动项 / 自动隐藏 / 浮动窗等位置状态由 `DockState` 自有，
/// 重组不会重置用户调整过的工作区。
///
/// 记忆出的会话经 `slot`（`App.dockSession`）注入应用状态容器，事件期从同一状态
/// 读取；返回的 `DockState` 供祖先 `DockTheme` 与 `DockArea` 使用。
pub fn rememberStoryDockState(
    env: &PageEnv,
    slot: MutableState<Option<DockSession>>,
) -> DockState {
    let env = env.clone();
    let (state, ids) = rememberDockStateWith(move |dock| {
        let ids = ShellDockIds {
            sidebar: dock.registerPanel(
                "解决方案资源管理器",
                DockableOptions { closable: false, ..Default::default() },
                Rc::new({
                    let env = env.clone();
                    move |rect| rustmp_call!(SidebarContent, &env, rect)
                }),
            ),
            toolbox: dock.registerPanel(
                "工具箱",
                DockableOptions::default(),
                Rc::new(|rect| toolboxContent(rect)),
            ),
            documents: dock.registerPanel(
                "文档",
                DockableOptions {
                    r#type: Some("document".to_string()),
                    tab_preference: TabPreference::TopAlways,
                    closable: false,
                    ..Default::default()
                },
                Rc::new({
                    let env = env.clone();
                    move |rect| documentsContent(&env, rect)
                }),
            ),
            output: dock.registerPanel(
                "输出",
                DockableOptions::default(),
                Rc::new(|rect| outputContent(rect)),
            ),
            errors: dock.registerPanel(
                "错误列表",
                DockableOptions::default(),
                Rc::new(|rect| errorsContent(rect)),
            ),
            properties: dock.registerPanel(
                "属性",
                DockableOptions::default(),
                Rc::new({
                    let env = env.clone();
                    move |rect| propertiesContent(&env, rect)
                }),
            ),
        };
        (ideDefaultTree(&dock.nodeIds(), ids), ids)
    });
    let session = DockSession { state: state.clone(), ids };
    // 只在会话首次建立时注入并同步语言：applyLocale 写注册表状态会标脏组合读者，
    // 每趟都写会形成重组循环。
    sideEffect(move || {
        if slot.get().is_none() {
            session.applyLocale();
            slot.set(Some(session.clone()));
        }
    });
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use examples::story_i18n::translate;

    #[test]
    fn title_bar_registers_drag_area_and_window_buttons() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let paletteState = mutableStateOf(0_usize);
        setLocale(Locale::En);
        setLiquidGlass(false);
        beginFrame();
        context.recompose(window, |_| {
            rustmp_call!(titleBar, false, 0, false, paletteState, 1080.0_f32);
        });

        // 交互下沉后，标题栏按钮经 runtime registerHit 登记；
        // containsHit 只读验证矩形布局（三个窗口按钮 / 外观按钮）。
        // 标题栏中间拖动区由 onDragWindow 走 PointerRegion（按下阶段启动原生拖拽），
        // 不属于点击命中表，故不在此断言。
        let width = 1080.0_f32;
        assert!(!containsHit(window, 100.0, 20.0), "品牌区不应命中任何按钮");
        assert!(containsHit(window, width - 146.0 + 23.0, 20.0), "最小化按钮应可命中");
        assert!(containsHit(window, width - 100.0 + 23.0, 20.0), "最大化按钮应可命中");
        assert!(containsHit(window, width - 54.0 + 23.0, 20.0), "关闭按钮应可命中");
        assert!(containsHit(window, width - 352.0 + 14.0, 20.0), "外观按钮应可命中");
    }

    #[test]
    fn story_ribbon_model_maps_commands_to_story_clicks() {
        let _context = ComposeContext::new();
        setLocale(Locale::ZhCn);
        let paletteState = mutableStateOf(0_usize);
        let actionCount = mutableStateOf(0_u32);
        let model = storyRibbonModel(false, 2, true);
        assert_eq!(model.tabs.len(), 4);
        assert_eq!(model.tabs[0].title, translate("Home", Locale::ZhCn));
        assert_eq!(model.tabs[3].title, translate("Appearance", Locale::ZhCn));
        let appearance = &model.tabs[3].groups;
        assert!(appearance[0].items[0].selected);
        assert!(appearance[1].items[2].selected);
        assert!(appearance[2].items[0].selected);
        assert!(runRibbonCommand(RibbonCommandId(CMD_LIGHT), paletteState, actionCount));
        assert!(runRibbonCommand(RibbonCommandId(CMD_DARK), paletteState, actionCount));
        assert!(runRibbonCommand(
            RibbonCommandId(CMD_PALETTE_BASE + 2),
            paletteState,
            actionCount
        ));
        assert!(runRibbonCommand(RibbonCommandId(CMD_GLASS), paletteState, actionCount));
        assert!(runRibbonCommand(
            RibbonCommandId(CMD_PAGE_BASE + indexByName("Charts & Stepper") as u64),
            paletteState,
            actionCount,
        ));
        assert!(runRibbonCommand(
            RibbonCommandId(CMD_BUMP_BASE + 1),
            paletteState,
            actionCount
        ));
        assert_eq!(actionCount.get(), 1, "bump 段累加一次");
        assert!(!runRibbonCommand(RibbonCommandId(9999), paletteState, actionCount));
    }

    #[test]
    fn story_ribbon_layout_has_office_groups_and_large_items() {
        let model = storyRibbonModel(false, 0, false);
        let layout = ribbonLayout(0.0, TITLE_H + MENU_H, 1080.0, RIBBON_H, &model, 0, false);
        assert_eq!(layout.tabs.len(), 4);
        assert!(layout.items.iter().any(|item| item.size == RibbonItemSize::Large));
        assert!(layout.items.iter().any(|item| item.size == RibbonItemSize::Small));
        assert!(layout.groups.iter().any(|group| group.divider));
        assert!(layout.groups[0].launcher.is_some());
        assert!(layout.collapseHit.is_some());
        assert!(ribbonHitTest(&layout, layout.collapseHit.unwrap().x + 2.0, layout.collapseHit.unwrap().y + 2.0).is_some());
    }

    #[test]
    fn wallpaper_follows_theme_preset() {
        fn wallpaperColors(scheme: ColorScheme) -> Vec<Color> {
            let context = ComposeContext::new();
            let window = context.createWindow();
            context.recompose(window, |_| {
                rustmp_call!(
                    MaterialTheme,
                    scheme.clone(),
                    Typography::default(),
                    Shapes::default(),
                    || {
                        rustmp_call!(glassWallpaper, scheme, 900.0_f32, 600.0_f32);
                    }
                );
            });
            context
                .drawCommands(window)
                .iter()
                .filter_map(|cmd| match cmd {
                    DrawCmd::RRect { color, .. } => Some(*color),
                    _ => None,
                })
                .collect()
        }

        let violet = wallpaperColors(schemeForPreset(0, false));
        let ocean = wallpaperColors(schemeForPreset(2, false));
        let forest = wallpaperColors(schemeForPreset(1, false));
        assert!(!violet.is_empty() && violet.len() == ocean.len());
        assert_ne!(violet, ocean, "Ocean 与 Violet 的壁纸色调应不同");
        assert_ne!(forest, ocean, "Forest 与 Ocean 的壁纸色调应不同");
    }

    #[test]
    fn locale_switch_localizes_menus_and_ribbon() {
        let _context = ComposeContext::new();
        setLocale(Locale::ZhCn);
        let zhMenu = menuItems(0);
        setLocale(Locale::Ko);
        let koMenu = menuItems(0);
        assert_ne!(zhMenu, koMenu);
        assert_eq!(koMenu[0], "새 창");
        assert_eq!(koMenu[2], "종료");

        let model = storyRibbonModel(false, 0, false);
        assert_eq!(model.tabs[0].title, translate("Home", Locale::Ko));
        assert_eq!(model.tabs[3].title, translate("Appearance", Locale::Ko));
        assert_eq!(menuItems(1)[0], translate(PAGES[0].name, Locale::Ko));

        let paletteState = mutableStateOf(0_usize);
        let actionCount = mutableStateOf(0_u32);
        assert!(runRibbonCommand(
            RibbonCommandId(CMD_LOCALE_BASE + 2),
            paletteState,
            actionCount
        ));
        assert!(runRibbonCommand(
            RibbonCommandId(CMD_LOCALE_BASE + 3),
            paletteState,
            actionCount
        ));
        setLocale(Locale::ZhCn);
    }

    #[test]
    fn menu_ribbon_and_group_box_follow_dark_theme() {
        fn chromeColors(dark: bool) -> (Color, Color, Color) {
            let context = ComposeContext::new();
            let window = context.createWindow();
            setLiquidGlass(false);
            setLocale(Locale::ZhCn);
            let openMenuState = mutableStateOf(-1_i8);
            context.recompose(window, |_| {
                rustmp_call!(
                    MaterialTheme,
                    schemeForPreset(0, dark),
                    Typography::default(),
                    Shapes::default(),
                    || {
                        rustmp_call!(menuBar, dark, 0_usize, openMenuState, 600.0_f32);
                        rustmp_call!(
                            Ribbon,
                            0.0_f32,
                            TITLE_H + MENU_H,
                            600.0_f32,
                            RIBBON_H,
                            storyRibbonModel(false, 0, false),
                            0_usize,
                            false
                        );
                        groupBox(20.0, TITLE_H + MENU_H + RIBBON_H + 10.0, 300.0, 100.0, "g");
                    }
                );
            });
            let commands = context.drawCommands(window);
            let menu = commands
                .iter()
                .find_map(|cmd| match cmd {
                    DrawCmd::Rect { x, y, width, height, color }
                        if *x == 0.0 && *y == TITLE_H && *width == 600.0 && *height == MENU_H =>
                    {
                        Some(*color)
                    }
                    _ => None,
                })
                .expect("菜单条底色");
            let ribbon = commands
                .iter()
                .find_map(|cmd| match cmd {
                    DrawCmd::Rect { x, y, width, color, .. }
                        if *x == 0.0
                            && *y == TITLE_H + MENU_H + RIBBON_TAB_H
                            && *width == 600.0 =>
                    {
                        Some(*color)
                    }
                    _ => None,
                })
                .expect("Ribbon 主体底色");
            let group = commands
                .iter()
                .find_map(|cmd| match cmd {
                    DrawCmd::RRect { radius: 12.0, color, .. } => Some(*color),
                    _ => None,
                })
                .expect("GroupBox 底色");
            (menu, ribbon, group)
        }

        let (lightMenu, lightRibbon, lightGroup) = chromeColors(false);
        let (darkMenu, darkRibbon, darkGroup) = chromeColors(true);
        assert!(lightMenu[0] > 0.8 && darkMenu[0] < 0.4, "菜单栏应随主题变暗");
        assert!(lightRibbon[0] > 0.8 && darkRibbon[0] < 0.4, "Ribbon 主体应随主题变暗");
        assert!(lightGroup[0] > 0.8 && darkGroup[0] < 0.4, "GroupBox 应随主题变暗");
    }

    /// 精确复刻 page_buttons_plus：两个 groupBox + 嵌套 ButtonWithLabel/Button。
    #[composable]
    fn buttonsPlusProbe(dark: MutableState<bool>) {
        let isDark = dark.get();
        let scheme = schemeForPreset(0, isDark);
        CompositionLocalProvider(localColorScheme(), scheme.clone(), move || {
            groupBox(20.0, 100.0, 560.0, 130.0, "first");
            FilledTonalButton(40.0, 130.0, 100.0, 40.0, "Tonal".into(), true, pointerInteraction(false, false), Modifier::default());
            groupBox(20.0, 246.0, 560.0, 130.0, "second");
            ButtonWithLabel(
                40.0, 276.0, 100.0, 40.0, "Filled".into(),
                ButtonDefaults::filledColors(&scheme), MaterialShape::Large, true,
                pointerInteraction(false, false), Modifier::default(),
            );
            Button(
                200.0, 276.0, 100.0, 40.0,
                ButtonDefaults::tonalColors(&scheme), MaterialShape::Medium, true,
                pointerInteraction(false, false), Modifier::default(), || {},
            );
        });
    }

    #[test]
    fn two_groupboxes_refresh_to_dark() {
        setLiquidGlass(false);
        let context = ComposeContext::new();
        let mut recomposer = Recomposer::new(context);
        let window = context.createWindow();
        let dark = mutableStateOf(false);
        recomposer.setContent(window, {
            let dark = dark;
            move || {
                rustmp_call!(MaterialTheme, lightColorScheme(), Typography::default(), Shapes::default(), || {
                    rustmp_call!(buttonsPlusProbe, dark);
                });
            }
        });
        recomposer.invalidate(window);
        recomposer.recomposePending();

        dark.set(true);
        recomposer.invalidateAll(window);
        recomposer.recomposePending();
        let after = context.drawCommands(window);
        let lum = |c: Color| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let groups: Vec<(f32, Color)> = after.iter().filter_map(|cmd| match cmd {
            DrawCmd::RRect { radius: 12.0, y, color, .. } => Some((*y, *color)),
            _ => None,
        }).collect();
        assert!(groups.iter().all(|(_, c)| lum(*c) < 0.35), "切暗后所有 groupBox 都必须暗色，实际 {:?}", groups);
    }

    #[test]
    fn dark_toggle_repaints_chrome_in_same_window() {
        fn firstColors(context: &ComposeContext, window: WindowId) -> (Color, Color, Color) {
            let commands = context.drawCommands(window);
            let menu = commands
                .iter()
                .find_map(|cmd| match cmd {
                    DrawCmd::Rect { x, y, width, height, color }
                        if *x == 0.0 && *y == TITLE_H && *width == 600.0 && *height == MENU_H =>
                    {
                        Some(*color)
                    }
                    _ => None,
                })
                .unwrap();
            let ribbon = commands
                .iter()
                .find_map(|cmd| match cmd {
                    DrawCmd::Rect { x, y, width, color, .. }
                        if *x == 0.0 && *y == TITLE_H + MENU_H + RIBBON_TAB_H && *width == 600.0 =>
                    {
                        Some(*color)
                    }
                    _ => None,
                })
                .unwrap();
            let group = commands
                .iter()
                .find_map(|cmd| match cmd {
                    DrawCmd::RRect { radius: 12.0, color, .. } => Some(*color),
                    _ => None,
                })
                .unwrap();
            (menu, ribbon, group)
        }

        setLiquidGlass(false);
        setLocale(Locale::ZhCn);
        let context = ComposeContext::new();
        let mut recomposer = Recomposer::new(context);
        let window = context.createWindow();
        let dark = mutableStateOf(false);
        let openMenuState = mutableStateOf(-1_i8);
        recomposer.setContent(window, {
            let dark = dark;
            move || {
                let isDark = dark.get();
                rustmp_call!(
                    MaterialTheme,
                    schemeForPreset(0, isDark),
                    Typography::default(),
                    Shapes::default(),
                    || {
                        rustmp_call!(menuBar, isDark, 0_usize, openMenuState, 600.0_f32);
                        rustmp_call!(
                            Ribbon,
                            0.0_f32,
                            TITLE_H + MENU_H,
                            600.0_f32,
                            RIBBON_H,
                            storyRibbonModel(isDark, 0, false),
                            0_usize,
                            false
                        );
                        groupBox(20.0, TITLE_H + MENU_H + RIBBON_H + 10.0, 300.0, 100.0, "g");
                    }
                );
            }
        });
        recomposer.invalidate(window);
        recomposer.recomposePending();
        let (lightMenu, lightRibbon, lightGroup) = firstColors(&context, window);

        dark.set(true);
        recomposer.invalidateAll(window);
        recomposer.recomposePending();
        let (darkMenu, darkRibbon, darkGroup) = firstColors(&context, window);

        assert!(lightMenu[0] > 0.8 && darkMenu[0] < 0.4);
        assert!(lightRibbon[0] > 0.8 && darkRibbon[0] < 0.4);
        assert!(lightGroup[0] > 0.8 && darkGroup[0] < 0.4);
    }

    #[test]
    fn remember_story_dock_state_injects_session_and_keeps_layout() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let app = crate::story_app::createAppRoot().app;
        assert!(app.dockSession().is_none(), "停靠会话由组合期记忆后注入");

        for _ in 0..2 {
            let env = app.env.clone();
            let slot = app.dockSession;
            context.recompose(window, move |_| {
                let dock = rememberStoryDockState(&env, slot);
                assert_eq!(dock.registry().ids().len(), 6);
            });
        }

        let session = app.dockSession().expect("首帧组合后注入停靠会话");
        let dock = session.state.clone();
        let ids = session.ids;
        assert_eq!(dock.registry().ids().len(), 6, "六个面板只注册一次");

        // 事件期改动布局（关闭工具箱），重组不得用初始树覆盖或重复注册。
        dock.close(ids.toolbox);
        assert!(!dock.isDocked(ids.toolbox));
        let env = app.env.clone();
        let slot = app.dockSession;
        context.recompose(window, move |_| {
            let dock = rememberStoryDockState(&env, slot);
            assert!(!dock.isDocked(ids.toolbox), "布局状态跨重组保持");
            assert_eq!(dock.registry().ids().len(), 6);
        });
    }
}
