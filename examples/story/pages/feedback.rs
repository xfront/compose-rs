//! Feedback 组：Tooltip / Skeleton / EmptyState 与 Dialogs / Alerts / Banner。

use crate::common::*;
use crate::prelude::*;
use examples::story_i18n::tr;

pub(crate) fn page_tooltip_skeleton(_env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();

    groupBox(x, y, w, 96.0, "Tooltip");
    drawText(&tr("Hover target →"), x + 16.0, y + 52.0, 13.0, scheme.onSurface);
    Tooltip(Modifier::new().offset(x + 150.0, y + 44.0), "A helpful hint".into());

    groupBox(x, y + 112.0, w, 120.0, "Skeleton · SkeletonText");
    Skeleton(Modifier::new().offset(x + 16.0, y + 156.0).size(96.0, 96.0), 12.0);
    SkeletonText(Modifier::new().offset(x + 132.0, y + 160.0).width((w - 164.0).max(120.0)), 3, 18.0, 10.0);

    groupBox(x, y + 248.0, w, 168.0, "Empty state");
    EmptyState(Modifier::new().offset(x + 16.0, y + 288.0).size(w - 32.0, 116.0), "◎".into(), "Nothing here yet".into(), "Create your first item to see it listed.".into());
}

pub(crate) fn page_dialogs(_env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();

    groupBox(x, y, w, 220.0, "AlertDialog · Popover");
    // 内联渲染一个对话框卡片外观。
    let dw = (w - 32.0).min(360.0);
    AlertDialog(Modifier::new().offset(x + 16.0, y + 44.0).size(dw, 150.0), "Delete project?".into(), "This action cannot be undone. All 12 scenes will be removed.".into(), Some("Delete".into()), Some("Cancel".into()));
    let px = x + 16.0 + dw + 20.0;
    if px + 180.0 < x + w {
        Popover(Modifier::new().offset(px, y + 56.0).size(176.0, 96.0), || {
            drawText(&tr("Popover content"), px + 14.0, y + 72.0, 12.5, scheme.onSurface);
            drawText(&tr("Rendered via a composable closure."), px + 14.0, y + 96.0, 11.5, scheme.onSurfaceVariant);
        });
    }

    groupBox(x, y + 236.0, w, 176.0, "InlineAlert · Banner");
    InlineAlert(Modifier::new().offset(x + 16.0, y + 280.0).width(w - 32.0), AlertKind::Info, "Heads up".into(), "Auto-save is enabled for this workspace.".into());
    InlineAlert(Modifier::new().offset(x + 16.0, y + 330.0).width(w - 32.0), AlertKind::Error, "Build failed".into(), "3 errors in rustmp-material3.".into());
    Banner(Modifier::new().offset(x + 16.0, y + 380.0).width(w - 32.0), AlertKind::Warning, "Unsaved changes".into(), "Your edits are not committed yet.".into(), Some("Save".into()));
}

// ══════════════════════════ Overlays ══════════════════════════

pub(crate) fn page_overlays(_env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();

    groupBox(x, y, w, 128.0, "Notification");
    Notification(Modifier::new().offset(x + 16.0, y + 48.0).width(w - 32.0), NotificationData::new("Build succeeded", "rustmp workspace · 3.2s").withTime("now").withIcon("✓"));

    let ny = y + 144.0;
    groupBox(x, ny, w, 244.0, "NotificationStack");
    let items: Vec<NotificationData> = vec![
        NotificationData::new("ana pushed to dev", "2 commits · fix docking").withTime("2m").withIcon("⬆"),
        NotificationData::new("High memory usage", "renderer exceeds 512 MB").withTime("5m").withIcon("⚠"),
    ];
    NotificationStack(Modifier::new().offset(x + 16.0, ny + 48.0).width(w - 32.0), items.as_slice(), 8.0);

    let oy = ny + 260.0;
    groupBox(x, oy, w, 264.0, "Snackbar · BottomSheet");
    Snackbar(Modifier::new().offset(x + 16.0, oy + 48.0).size(w - 32.0, 48.0), "Item archived".into(), Some("Undo".into()));
    let sw = (w - 32.0).min(380.0);
    BottomSheet(Modifier::new().offset(x + 16.0, oy + 112.0).size(sw, 132.0), || {
        drawText(&tr("Share “report.pdf”"), x + 36.0, oy + 134.0, 15.0, scheme.onSurface);
        drawText(&tr("Copy link"), x + 36.0, oy + 168.0, 13.0, scheme.onSurfaceVariant);
        drawText(&tr("Send to device"), x + 36.0, oy + 196.0, 13.0, scheme.onSurfaceVariant);
        drawText(&tr("Delete"), x + 36.0, oy + 224.0, 13.0, scheme.error);
    });
}

// ══════════════════════════ Rating / ColorPicker / TimePicker ══════════════════════════

#[composable]
pub(crate) fn page_rating(env: &PageEnv, rect: DockRect) {
    let tabChoice = remember(|| mutableStateOf(0_usize));
    let (x, y, w, _h) = rect;
    groupBox(x, y, w, 148.0, "Rating");
    // 星级绘制与点击写入由 extra 标准控件内部完成。
    rustmp_call!(Rating, Modifier::new().offset(x, y), tabChoice);
}

#[composable]
pub(crate) fn page_color_picker(env: &PageEnv, rect: DockRect) {
    let slider = remember(|| mutableStateOf(0.42_f32));
    let (x, y, w, _h) = rect;
    groupBox(x, y, w, 228.0, "ColorPicker");
    let state = ColorPickerState::from_state(slider);
    // 色带绘制、拖动取色与预览均由控件内部自洽。
    rustmp_call!(ColorPicker, Modifier::new().offset(x + 16.0, y).width(w - 32.0), state);
}

#[composable]
pub(crate) fn page_time_picker(env: &PageEnv, rect: DockRect) {
    let tabChoice = remember(|| mutableStateOf(0_usize));
    let (x, y, w, _h) = rect;
    groupBox(x, y, w, 268.0, "TimePicker");
    let state = TimePickerState::from_state(tabChoice);
    rustmp_call!(TimePicker, Modifier::new().offset(x, y).width(w), state);
}

// ══════════════════════════ DatePicker / CommandPalette ══════════════════════════

#[composable]
pub(crate) fn page_date_picker(env: &PageEnv, rect: DockRect) {
    let tabChoice = remember(|| mutableStateOf(0_usize));
    let (x, y, w, _h) = rect;
    groupBox(x, y, w, 288.0, "DatePicker");
    let state = DatePickerState::from_state(tabChoice);
    rustmp_call!(DatePicker, Modifier::new().offset(x, y).width(w), state);
}

#[composable]
pub(crate) fn page_command_palette(env: &PageEnv, rect: DockRect) {
    let fieldFocus = remember(|| mutableStateOf(0_usize));
    let commandField = remember(|| InputFieldState::new(mutableStateOf(String::new()), fieldFocus, 4));
    let (x, y, w, _h) = rect;
    let commands = ["Open file", "Run build", "Toggle theme", "Search symbols", "Close window"]
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    groupBox(x, y, w, 232.0, "CommandPalette");
    let counter = env.actionCount;
    let on_command = std::rc::Rc::new(move |_index: usize| counter.set(counter.get().wrapping_add(1)));
    rustmp_call!(CommandPalette, Modifier::new().offset(x + 16.0, y + 44.0).width(w - 32.0), commandField, commands.as_slice(), on_command);
}
