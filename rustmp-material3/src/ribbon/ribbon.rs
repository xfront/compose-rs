//! Office 风格 Ribbon：Tab 条 + 分组 + 大/小按钮 + 组标题 + dialog launcher + chevron 折叠。
//!
//! 参考 `/work/study/rui` 的 `widgets/navigation/ribbon.rs`：
//! 保留 rustmp 的「纯布局 + 命中共源」优势，Tab/Group/Item 几何由 [`ribbonLayout`] 一次算出，
//! [`Ribbon`] 只负责把布局翻译成绘制命令；宿主把 [`RibbonHit`] 映射到自己的事件系统。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, withAlpha};

/// Tab 条高度（折叠态下 Ribbon 只保留这一条）。
pub const RIBBON_TAB_H: f32 = 28.0;
/// 展开态功能区主体高度。
pub const RIBBON_BODY_H: f32 = 88.0;
/// 大按钮基准宽 / 高。
pub const RIBBON_LARGE_W: f32 = 70.0;
pub const RIBBON_LARGE_H: f32 = 58.0;
/// 小按钮宽 / 高（两列排布）。
pub const RIBBON_SMALL_W: f32 = 82.0;
pub const RIBBON_SMALL_H: f32 = 22.0;
/// 组标题占底部高度。
pub const RIBBON_GROUP_LABEL_H: f32 = 14.0;
/// Tab 条左右内边距。
pub const RIBBON_TAB_PAD_X: f32 = 8.0;
/// 组间距。
pub const RIBBON_GROUP_GAP: f32 = 12.0;
/// 项间距。
pub const RIBBON_ITEM_GAP: f32 = 4.0;
/// chevron 宽度。
pub const RIBBON_CHEVRON_W: f32 = 24.0;

/// 命令标识；宿主自行解释具体语义。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RibbonCommandId(pub u64);

/// 按钮尺寸档位（Office 的 Large / Small）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RibbonItemSize {
    Small,
    Large,
}

/// Ribbon 命令项。
#[derive(Clone, Debug, PartialEq)]
pub struct RibbonItem {
    pub label: String,
    /// 单字形图标；大按钮画在文字上方，小按钮画在文字左侧。
    pub glyph: String,
    pub command: RibbonCommandId,
    pub enabled: bool,
    pub selected: bool,
    pub size: RibbonItemSize,
}

impl RibbonItem {
    /// 默认小按钮；链式调用 [`RibbonItem::large`] 升级为大按钮。
    pub fn new(
        label: impl Into<String>,
        glyph: impl Into<String>,
        command: RibbonCommandId,
    ) -> Self {
        Self {
            label: label.into(),
            glyph: glyph.into(),
            command,
            enabled: true,
            selected: false,
            size: RibbonItemSize::Small,
        }
    }

    pub fn large(mut self) -> Self {
        self.size = RibbonItemSize::Large;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Ribbon 分组；`launcher` 对应 Office 组右下角的 dialog launcher 箭头。
#[derive(Clone, Debug, PartialEq)]
pub struct RibbonGroup {
    pub title: String,
    pub items: Vec<RibbonItem>,
    pub launcher: Option<RibbonCommandId>,
}

impl RibbonGroup {
    pub fn new(title: impl Into<String>, items: Vec<RibbonItem>) -> Self {
        Self { title: title.into(), items, launcher: None }
    }

    pub fn launcher(mut self, command: RibbonCommandId) -> Self {
        self.launcher = Some(command);
        self
    }
}

/// Ribbon 标签页。
#[derive(Clone, Debug, PartialEq)]
pub struct RibbonTab {
    pub title: String,
    pub groups: Vec<RibbonGroup>,
}

impl RibbonTab {
    pub fn new(title: impl Into<String>, groups: Vec<RibbonGroup>) -> Self {
        Self { title: title.into(), groups }
    }
}

/// Ribbon 数据模型。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RibbonModel {
    pub tabs: Vec<RibbonTab>,
}

impl RibbonModel {
    pub fn new(tabs: Vec<RibbonTab>) -> Self {
        Self { tabs }
    }
}

/// 命中区域类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RibbonHitKind {
    Tab(usize),
    Item(RibbonCommandId),
    /// 组右下角的 dialog launcher。
    Launcher(RibbonCommandId),
    /// Tab 条右端的折叠 / 展开箭头。
    Collapse,
}

/// 可点击区域（窗口绝对坐标）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RibbonHit {
    pub kind: RibbonHitKind,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub enabled: bool,
}

/// Tab 的绘制信息（与命中矩形同源）。
#[derive(Clone, Debug)]
pub struct RibbonTabVisual {
    pub hit: RibbonHit,
    pub title: String,
    pub selected: bool,
}

/// 按钮的绘制信息（与命中矩形同源）。
#[derive(Clone, Debug)]
pub struct RibbonItemVisual {
    pub hit: RibbonHit,
    pub glyph: String,
    pub label: String,
    pub size: RibbonItemSize,
    pub selected: bool,
}

/// 分组的绘制信息；`divider` 表示组左侧是否画 Office 式竖分隔线。
#[derive(Clone, Debug)]
pub struct RibbonGroupVisual {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub title: String,
    pub divider: bool,
    pub launcher: Option<RibbonHit>,
}

/// 纯布局结果：绘制与命中共用。
#[derive(Clone, Debug, Default)]
pub struct RibbonLayout {
    pub tabHits: Vec<RibbonHit>,
    pub itemHits: Vec<RibbonHit>,
    pub indicator: (f32, f32, f32, f32),
    /// 兼容旧调用方的组标题快照；新代码优先用 `groups`。
    pub groupLabels: Vec<(f32, f32, String)>,
    /// 兼容旧调用方的字形快照；新代码优先用 `items`。
    pub itemLabels: Vec<(f32, f32, String, bool)>,
    pub tabs: Vec<RibbonTabVisual>,
    pub items: Vec<RibbonItemVisual>,
    pub groups: Vec<RibbonGroupVisual>,
    pub collapseHit: Option<RibbonHit>,
    pub body: (f32, f32, f32, f32),
    pub collapsed: bool,
}

fn fitText(text: &str, size: f32, maxWidth: f32) -> String {
    if estimateTextWidth(text, size) <= maxWidth {
        return text.to_string();
    }
    let limit = maxWidth.max(0.0);
    let mut out = String::new();
    for ch in text.chars() {
        if estimateTextWidth(&out, size) + estimateTextWidth(&ch.to_string(), size) > limit {
            break;
        }
        out.push(ch);
    }
    out
}

/// 计算 Ribbon 布局；不依赖运行时，可独立测试。
pub fn ribbonLayout(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    model: &RibbonModel,
    selectedTab: usize,
    collapsed: bool,
) -> RibbonLayout {
    let mut layout = RibbonLayout::default();
    if width <= 0.0 || model.tabs.is_empty() {
        return layout;
    }
    layout.collapsed = collapsed;
    let selected = selectedTab.min(model.tabs.len() - 1);
    let chevronX = x + width - RIBBON_CHEVRON_W - 6.0;

    let mut cursor = x + RIBBON_TAB_PAD_X;
    for (index, tab) in model.tabs.iter().enumerate() {
        let tabWidth = (estimateTextWidth(&tab.title, 12.0) + 24.0).max(56.0);
        if cursor + tabWidth > chevronX - 4.0 {
            break;
        }
        let hit = RibbonHit {
            kind: RibbonHitKind::Tab(index),
            x: cursor,
            y,
            width: tabWidth,
            height: RIBBON_TAB_H,
            enabled: true,
        };
        layout.tabs.push(RibbonTabVisual {
            hit,
            title: tab.title.clone(),
            selected: index == selected,
        });
        layout.tabHits.push(hit);
        if index == selected {
            layout.indicator = (cursor, y + RIBBON_TAB_H - 3.0, tabWidth, 3.0);
        }
        cursor += tabWidth;
    }
    layout.collapseHit = Some(RibbonHit {
        kind: RibbonHitKind::Collapse,
        x: chevronX,
        y: y + 4.0,
        width: RIBBON_CHEVRON_W,
        height: RIBBON_TAB_H - 8.0,
        enabled: true,
    });

    let bodyY = y + RIBBON_TAB_H;
    let bodyH = (height - RIBBON_TAB_H).max(0.0);
    layout.body = (x, bodyY, width, bodyH);
    if collapsed || bodyH < 24.0 {
        return layout;
    }

    let groupY = bodyY + 3.0;
    let groupH = bodyH - 6.0;
    let itemTop = groupY + 3.0;
    let labelBottom = bodyY + bodyH - RIBBON_GROUP_LABEL_H;
    let itemBottom = labelBottom - 4.0;
    let largeH = RIBBON_LARGE_H.min((itemBottom - itemTop).max(1.0));
    let mut groupX = x + RIBBON_TAB_PAD_X + 4.0;

    for (groupIndex, group) in model.tabs[selected].groups.iter().enumerate() {
        let mut largeItems: Vec<&RibbonItem> = Vec::new();
        let mut smallItems: Vec<&RibbonItem> = Vec::new();
        for item in &group.items {
            if item.size == RibbonItemSize::Large {
                largeItems.push(item);
            } else {
                smallItems.push(item);
            }
        }
        let largeWidths: Vec<f32> = largeItems
            .iter()
            .map(|item| {
                RIBBON_LARGE_W
                    .max(estimateTextWidth(&item.label, 10.0) + 16.0)
                    .max(estimateTextWidth(&item.glyph, 20.0) + 16.0)
            })
            .collect();
        let smallBlock = if smallItems.is_empty() {
            0.0
        } else {
            let columns = 2.min(smallItems.len()).max(1);
            columns as f32 * RIBBON_SMALL_W + (columns as f32 - 1.0) * RIBBON_ITEM_GAP
        };
        let mut contentWidth = largeWidths.iter().sum::<f32>();
        if !largeItems.is_empty() && !smallItems.is_empty() {
            contentWidth += RIBBON_ITEM_GAP;
        }
        contentWidth += smallBlock;
        let groupWidth = (contentWidth + 16.0).max(48.0);
        if groupX + groupWidth > chevronX {
            break;
        }

        let launcher = group.launcher.map(|command| RibbonHit {
            kind: RibbonHitKind::Launcher(command),
            x: groupX + groupWidth - 14.0,
            y: labelBottom - 1.0,
            width: 12.0,
            height: 12.0,
            enabled: true,
        });

        let mut itemX = groupX + 8.0;
        for (item, width) in largeItems.iter().zip(largeWidths) {
            let hit = RibbonHit {
                kind: RibbonHitKind::Item(item.command),
                x: itemX,
                y: itemTop + ((itemBottom - itemTop) - largeH) * 0.5,
                width,
                height: largeH,
                enabled: item.enabled,
            };
            layout.items.push(RibbonItemVisual {
                hit,
                glyph: item.glyph.clone(),
                label: item.label.clone(),
                size: RibbonItemSize::Large,
                selected: item.selected,
            });
            layout.itemHits.push(hit);
            layout.itemLabels.push((hit.x, hit.y, item.glyph.clone(), item.selected));
            itemX += width + RIBBON_ITEM_GAP;
        }
        if !smallItems.is_empty() {
            let columns = 2.min(smallItems.len()).max(1);
            for (index, item) in smallItems.iter().enumerate() {
                let column = index % columns;
                let row = index / columns;
                let hit = RibbonHit {
                    kind: RibbonHitKind::Item(item.command),
                    x: itemX + column as f32 * (RIBBON_SMALL_W + RIBBON_ITEM_GAP),
                    y: itemTop + row as f32 * (RIBBON_SMALL_H + 4.0),
                    width: RIBBON_SMALL_W,
                    height: RIBBON_SMALL_H,
                    enabled: item.enabled,
                };
                layout.items.push(RibbonItemVisual {
                    hit,
                    glyph: item.glyph.clone(),
                    label: item.label.clone(),
                    size: RibbonItemSize::Small,
                    selected: item.selected,
                });
                layout.itemHits.push(hit);
                layout.itemLabels.push((hit.x, hit.y, item.glyph.clone(), item.selected));
            }
        }

        let titleWidth = estimateTextWidth(&group.title, 9.0);
        layout.groupLabels.push((
            groupX + (groupWidth - titleWidth) * 0.5,
            labelBottom + 1.0,
            group.title.clone(),
        ));
        layout.groups.push(RibbonGroupVisual {
            x: groupX,
            y: groupY,
            width: groupWidth,
            height: groupH,
            title: group.title.clone(),
            divider: groupIndex > 0,
            launcher,
        });
        groupX += groupWidth + RIBBON_GROUP_GAP;
    }
    layout
}

/// 命中测试：后绘制项优先（小按钮 → launcher → Tab → chevron）。
pub fn ribbonHitTest(layout: &RibbonLayout, px: f32, py: f32) -> Option<RibbonHit> {
    layout
        .items
        .iter()
        .rev()
        .map(|visual| &visual.hit)
        .chain(layout.groups.iter().rev().filter_map(|group| group.launcher.as_ref()))
        .chain(layout.tabs.iter().rev().map(|visual| &visual.hit))
        .chain(layout.collapseHit.iter())
        .find(|hit| {
            hit.enabled
                && px >= hit.x
                && px <= hit.x + hit.width
                && py >= hit.y
                && py <= hit.y + hit.height
        })
        .copied()
}

/// Office 风格 Ribbon 控件：模型驱动绘制 Tab、分组与大/小按钮。
#[allow(non_snake_case)]
#[composable]
pub fn Ribbon(modifier: Modifier, model: RibbonModel, selectedTab: usize, collapsed: bool) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let scheme = currentColorScheme();
    let h = if collapsed { RIBBON_TAB_H.min(height) } else { height };
    let layout = ribbonLayout(x, y, width, h, &model, selectedTab, collapsed);

    // Tab 条底色 + 底部分隔线；折叠时不占用主体高度。
    drawRRect(&composer, x, y, width, h, 0.0, scheme.surfaceContainerLow);
    composer.draw(DrawCmd::Rect {
        x,
        y,
        width,
        height: RIBBON_TAB_H,
        color: scheme.surfaceContainerHigh,
    });
    composer.draw(DrawCmd::Rect {
        x,
        y: y + RIBBON_TAB_H - 1.0,
        width,
        height: 1.0,
        color: scheme.outlineVariant,
    });

    // 活动 Tab：微阴影 + 抬起的 surface + 主色指示条。
    for visual in &layout.tabs {
        let hit = visual.hit;
        if visual.selected {
            drawRRect(
                &composer,
                hit.x,
                hit.y + 1.0,
                hit.width,
                hit.height - 2.0,
                5.0,
                withAlpha(scheme.onSurface, 0.12),
            );
            drawRRect(&composer, hit.x, hit.y, hit.width, hit.height - 2.0, 5.0, scheme.surface);
        }
        let textWidth = estimateTextWidth(&visual.title, 12.0);
        composer.draw(DrawCmd::Text {
            x: hit.x + (hit.width - textWidth) * 0.5,
            y: hit.y + (hit.height - 14.0) * 0.5,
            text: fitText(&visual.title, 12.0, hit.width - 8.0),
            size: 12.0,
            color: if visual.selected { scheme.onSurface } else { scheme.onSurfaceVariant },
        });
    }
    let (ix, iy, iw, ih) = layout.indicator;
    if iw > 0.0 {
        composer.draw(DrawCmd::Rect { x: ix, y: iy - 2.0, width: iw, height: ih, color: scheme.primary });
    }

    // chevron：折叠 / 展开。
    if let Some(hit) = layout.collapseHit {
        drawRRect(&composer, hit.x, hit.y - 2.0, hit.width, hit.height + 4.0, 4.0, scheme.surface);
        composer.draw(DrawCmd::Text {
            x: hit.x + 6.0,
            y: hit.y - 2.0,
            text: if collapsed { "⌄" } else { "⌃" }.to_string(),
            size: 14.0,
            color: scheme.onSurfaceVariant,
        });
    }

    if collapsed {
        return;
    }

    let (bx, by, bw, bh) = layout.body;
    if bh <= 0.0 {
        return;
    }
    composer.draw(DrawCmd::Rect { x: bx, y: by, width: bw, height: bh, color: scheme.surface });
    composer.draw(DrawCmd::Rect {
        x: bx,
        y: by + bh - 1.0,
        width: bw,
        height: 1.0,
        color: scheme.outlineVariant,
    });

    for group in &layout.groups {
        if group.divider {
            composer.draw(DrawCmd::Rect {
                x: group.x - RIBBON_GROUP_GAP * 0.5,
                y: group.y + 4.0,
                width: 1.0,
                height: group.height - 10.0,
                color: scheme.outlineVariant,
            });
        }
        let labelWidth = estimateTextWidth(&group.title, 9.0);
        composer.draw(DrawCmd::Text {
            x: group.x + (group.width - labelWidth) * 0.5,
            y: by + bh - RIBBON_GROUP_LABEL_H + 1.0,
            text: fitText(&group.title, 9.0, group.width - 8.0),
            size: 9.0,
            color: scheme.onSurfaceVariant,
        });
        if let Some(hit) = group.launcher {
            drawRRect(&composer, hit.x, hit.y, hit.width, hit.height, 2.0, scheme.surfaceContainerHigh);
            composer.draw(DrawCmd::Text {
                x: hit.x + 2.0,
                y: hit.y - 2.0,
                text: "▸".to_string(),
                size: 10.0,
                color: scheme.onSurfaceVariant,
            });
        }
    }

    for visual in &layout.items {
        let hit = visual.hit;
        let (bg, fg) = if !hit.enabled {
            (withAlpha(scheme.onSurface, 0.08), withAlpha(scheme.onSurface, 0.38))
        } else if visual.selected {
            (scheme.primaryContainer, scheme.onPrimaryContainer)
        } else {
            (scheme.surfaceContainerLow, scheme.onSurface)
        };
        drawRRect(&composer, hit.x, hit.y, hit.width, hit.height, 4.0, bg);
        match visual.size {
            RibbonItemSize::Large => {
                let glyphWidth = estimateTextWidth(&visual.glyph, 20.0);
                composer.draw(DrawCmd::Text {
                    x: hit.x + (hit.width - glyphWidth) * 0.5,
                    y: hit.y + 4.0,
                    text: visual.glyph.clone(),
                    size: 20.0,
                    color: fg,
                });
                let labelWidth = estimateTextWidth(&visual.label, 10.0);
                composer.draw(DrawCmd::Text {
                    x: hit.x + (hit.width - labelWidth) * 0.5,
                    y: hit.y + hit.height - 16.0,
                    text: fitText(&visual.label, 10.0, hit.width - 6.0),
                    size: 10.0,
                    color: fg,
                });
            }
            RibbonItemSize::Small => {
                composer.draw(DrawCmd::Text {
                    x: hit.x + 4.0,
                    y: hit.y + 4.0,
                    text: visual.glyph.clone(),
                    size: 12.0,
                    color: fg,
                });
                composer.draw(DrawCmd::Text {
                    x: hit.x + 22.0,
                    y: hit.y + 5.0,
                    text: fitText(&visual.label, 10.0, hit.width - 26.0),
                    size: 10.0,
                    color: fg,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{lightColorScheme, MaterialTheme, Shapes, Typography};
    use rustmp_runtime::runtime::ComposeContext;

    fn model() -> RibbonModel {
        RibbonModel::new(vec![
            RibbonTab::new(
                "Home",
                vec![RibbonGroup::new(
                    "Clipboard",
                    vec![
                        RibbonItem::new("Paste", "▤", RibbonCommandId(1)).large(),
                        RibbonItem::new("Cut", "✂", RibbonCommandId(2)),
                        RibbonItem::new("Copy", "⧉", RibbonCommandId(3)),
                        RibbonItem::new("Format", "✎", RibbonCommandId(4)).enabled(false),
                    ],
                )
                .launcher(RibbonCommandId(9))],
            ),
            RibbonTab::new("View", vec![RibbonGroup::new("Zoom", vec![])]),
        ])
    }

    #[test]
    fn layout_separates_large_and_small_items() {
        let layout = ribbonLayout(0.0, 0.0, 500.0, 116.0, &model(), 0, false);
        assert_eq!(layout.tabs.len(), 2);
        assert_eq!(layout.items.len(), 4);
        assert_eq!(layout.itemHits.len(), 4);
        assert!(layout.collapseHit.is_some());
        assert!(layout.groups[0].divider == false);
        let large = &layout.items[0];
        let small = &layout.items[1];
        assert_eq!(large.size, RibbonItemSize::Large);
        assert!(large.hit.height >= 50.0);
        assert_eq!(small.size, RibbonItemSize::Small);
        assert!(small.hit.height < 30.0);
        assert!(layout.items[3].hit.y > small.hit.y, "小按钮应排成两列多行");
        assert!(layout.groups[0].launcher.is_some());
        assert!(layout.indicator.2 > 0.0);
    }

    #[test]
    fn hit_test_covers_items_launcher_tabs_and_collapse() {
        let layout = ribbonLayout(0.0, 0.0, 500.0, 116.0, &model(), 0, false);
        let center = (layout.items[0].hit.x + 2.0, layout.items[0].hit.y + 2.0);
        assert_eq!(
            ribbonHitTest(&layout, center.0, center.1).map(|hit| hit.kind),
            Some(RibbonHitKind::Item(RibbonCommandId(1)))
        );
        let launcher = layout.groups[0].launcher.unwrap();
        assert_eq!(
            ribbonHitTest(&layout, launcher.x + 2.0, launcher.y + 2.0).map(|hit| hit.kind),
            Some(RibbonHitKind::Launcher(RibbonCommandId(9)))
        );
        assert_eq!(
            ribbonHitTest(&layout, layout.tabs[1].hit.x + 2.0, 2.0).map(|hit| hit.kind),
            Some(RibbonHitKind::Tab(1))
        );
        let chevron = layout.collapseHit.unwrap();
        assert_eq!(
            ribbonHitTest(&layout, chevron.x + 2.0, chevron.y + 2.0).map(|hit| hit.kind),
            Some(RibbonHitKind::Collapse)
        );
        let disabled = layout.items[3].hit;
        assert_eq!(ribbonHitTest(&layout, disabled.x + 2.0, disabled.y + 2.0), None);
    }

    #[test]
    fn collapsed_layout_has_only_tabs_and_chevron() {
        let layout = ribbonLayout(0.0, 0.0, 500.0, 116.0, &model(), 0, true);
        assert!(layout.items.is_empty());
        assert!(layout.groups.is_empty());
        assert_eq!(layout.tabs.len(), 2);
        assert!(layout.collapseHit.is_some());
    }

    #[test]
    fn ribbon_draws_office_chrome() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        context.recompose(window, |_| {
            rustmp_call!(
                MaterialTheme,
                lightColorScheme(),
                Typography::default(),
                Shapes::default(),
                || Ribbon(Modifier::new().offset(0.0, 0.0).size(500.0, 116.0), model(), 0, false)
            );
        });
        let commands = context.drawCommands(window);
        let texts: Vec<String> = commands
            .iter()
            .filter_map(|cmd| match cmd {
                DrawCmd::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
        for expected in ["Home", "View", "Paste", "Clipboard", "▤", "⌃", "▸"] {
            assert!(texts.iter().any(|text| text.contains(expected)), "应绘制 {expected}");
        }
    }
}
