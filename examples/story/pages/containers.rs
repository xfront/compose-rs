//! Containers 组：Card 三变体 / Panel / Divider / Badge。

use crate::common::*;
use crate::prelude::*;
use examples::story_i18n::tr;

pub(crate) fn page_cards(_env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();

    // 三种 Card 变体。
    let gap = 16.0;
    let cw = ((w - gap * 2.0) / 3.0).max(120.0);
    let ch = 132.0;
    let variants: [(&str, CardVariant); 3] = [
        ("Filled", CardVariant::Filled),
        ("Elevated", CardVariant::Elevated),
        ("Outlined", CardVariant::Outlined),
    ];
    for (i, &(name, variant)) in variants.iter().enumerate() {
        let cx = x + i as f32 * (cw + gap);
        Card(Modifier::new().offset(cx, y).size(cw, ch), variant, || {
            drawText(name, cx + 16.0, y + 20.0, 15.0, scheme.onSurface);
            drawText(
                "Material 3 surface · container color + medium radius.",
                cx + 16.0,
                y + 46.0,
                11.5,
                scheme.onSurfaceVariant,
            );
            Badge(Modifier::new().offset(cx + 16.0, y + 88.0).height(22.0), "tag".into(), scheme.primaryContainer, scheme.onPrimaryContainer);
        });
    }

    // Divider 分隔。
    let dy = y + ch + 24.0;
    Divider(Modifier::new().offset(x, dy).width(w), 1.0, scheme.outlineVariant);
    drawText(&tr("Divider"), x, dy + 10.0, 11.0, scheme.onSurfaceVariant);

    // Panel 容器示例。
    let py = dy + 40.0;
    groupBox(x, py, w, 104.0, "Panel");
    Panel(Modifier::new().offset(x + 16.0, py + 40.0).size((w - 44.0) / 2.0, 48.0), 10.0, scheme.secondaryContainer);
    drawText("Panel(color)", x + 32.0, py + 58.0, 13.0, scheme.onSecondaryContainer);
    Panel(Modifier::new().offset(x + 28.0 + (w - 44.0) / 2.0, py + 40.0).size((w - 44.0) / 2.0, 48.0), 10.0, scheme.tertiaryContainer);
    drawText("Panel(radius)", x + 44.0 + (w - 44.0) / 2.0, py + 58.0, 13.0, scheme.onTertiaryContainer);
}

// ══════════════════════════ Surfaces & Groups ══════════════════════════

pub(crate) fn page_surfaces(_env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();

    groupBox(x, y, w, 214.0, "Surface · GroupBox");
    let sy = y + 46.0;
    let half = (w - 40.0) / 2.0;
    Surface(Modifier::new().offset(x + 16.0, sy).size(half, 150.0), scheme.surfaceContainerLow, MaterialShape::Medium, Some((1.0, scheme.outline)), 2.0, || {
            drawText(&tr("Surface"), x + 32.0, sy + 20.0, 15.0, scheme.onSurface);
            drawText(&tr("container + border + elevation"), x + 32.0, sy + 44.0, 11.5, scheme.onSurfaceVariant);
        });
    GroupBox(Modifier::new().offset(x + 24.0 + half, sy).size(half, 150.0), "GroupBox".into(), || {
        drawText(&tr("titled container"), x + 40.0 + half, sy + 30.0, 13.0, scheme.onSurfaceVariant);
    });

    groupBox(x, y + 230.0, w, 176.0, "ImagePlaceholder · AvatarGroup · Divider");
    let ry = y + 230.0 + 46.0;
    ImagePlaceholder(Modifier::new().offset(x + 16.0, ry).size(156.0, 100.0), "cover".into());
    AvatarGroup(Modifier::new().offset(x + 196.0, ry + 6.0).size(40.0, 40.0), &["AB".into(), "CD".into(), "EF".into()]);
    VerticalDivider(Modifier::new().offset(x + 330.0, ry).height(100.0), 1.0, scheme.outlineVariant);
    drawText(&tr("stacked avatars"), x + 346.0, ry + 20.0, 12.0, scheme.onSurfaceVariant);
    Divider(Modifier::new().offset(x + 346.0, ry + 52.0).width(180.0), 1.0, scheme.outlineVariant);
}
