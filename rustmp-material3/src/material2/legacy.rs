//! M2 形态差异项：M3 有同名物但签名 / 语义不同，本项目 material3 也未实现的形态。
//! * `MaterialDivider`：`Divider(startIndent)`（M3 无 startIndent）；
//! * `AlertDialogWithButtons`：`AlertDialog(buttons)` 重载（M3 只有 confirmButton 版）；
//! * `BottomAppBarWithCutout`：`BottomAppBar(cutoutShape)` 的 FAB 凹槽（M3 无）。
//! 颜色 / 排版 / 形状统一取 material3 主题。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::{drawContainer, drawRRect};
use crate::theme::{currentColorScheme, currentShapes, currentTypography, MaterialShape};

/// 对齐 M2 `Divider(startIndent, thickness)`：从 `startIndent` 处开始画分割线。
#[allow(non_snake_case)]
#[composable]
pub fn MaterialDivider(modifier: Modifier, thickness: f32, startIndent: f32) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let color = currentColorScheme().outlineVariant;
    let indent = startIndent.clamp(0.0, width);
    drawRRect(&composer, x + indent, y, (width - indent).max(0.0), thickness.max(0.5), 0.0, color);
}

/// 对齐 M2 `AlertDialog(onDismissRequest, buttons)` 重载：动作区由 `buttons` 槽位提供。
#[allow(non_snake_case)]
#[composable]
pub fn AlertDialogWithButtons(modifier: Modifier, title: String, text: String, buttons: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let style = currentTypography();
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        scheme.surfaceContainerHigh,
        currentShapes().extraLarge,
        None,
        3.0,
        scheme.scrim,
    );
    let pad = 24.0;
    composer.draw(DrawCmd::Text {
        x: x + pad,
        y: y + pad,
        text: title,
        size: style.headlineSmall.fontSize,
        color: scheme.onSurface,
    });
    if !text.is_empty() {
        composer.draw(DrawCmd::Text {
            x: x + pad,
            y: y + pad + style.headlineSmall.fontSize + 12.0,
            text,
            size: style.bodyMedium.fontSize,
            color: scheme.onSurfaceVariant,
        });
    }
    buttons();
}

/// 对齐 M2 `BottomAppBar(cutoutShape)`：顶边中央的 FAB 凹槽。
/// `cutoutShape` 为 `Some` 时按形状半径把凹槽挖成背景色椭圆（DrawCmd 近似）。
#[allow(non_snake_case)]
#[composable]
pub fn BottomAppBarWithCutout(modifier: Modifier, cutoutShape: Option<MaterialShape>, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        scheme.surfaceContainer,
        currentShapes().extraSmall,
        None,
        3.0,
        scheme.scrim,
    );
    if let Some(shape) = cutoutShape {
        let cutoutWidth = 72.0;
        let cutoutHeight = 28.0;
        let radius = shape.radius(cutoutWidth, cutoutHeight).max(cutoutHeight / 2.0);
        // 凹槽：用主题背景色盖在栏体顶边，形成 FAB 半嵌入缺口。
        drawRRect(
            &composer,
            x + (width - cutoutWidth) / 2.0,
            y - cutoutHeight / 2.0,
            cutoutWidth,
            cutoutHeight,
            radius.min(cutoutHeight / 2.0),
            scheme.surface,
        );
    }
    content();
}

/// M2 `AppBarDefaults` 的等价默认形状（M3 token）。
pub fn appBarShape() -> MaterialShape {
    currentShapes().extraSmall
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material2::common::{render, texts};
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn divider_start_indent_offsets_rect() {
        let commands = render(|| {
            rustmp_call!(MaterialDivider, Modifier::new().offset(10.0_f32, 20.0_f32).width(100.0_f32), 1.0_f32, 16.0_f32);
        });
        assert!(commands.iter().any(|c| matches!(c, DrawCmd::Rect { x, width, .. }
            if *x == 26.0 && *width == 84.0)));
    }

    #[test]
    fn alert_dialog_buttons_slot_runs() {
        let commands = render(|| {
            rustmp_call!(AlertDialogWithButtons, Modifier::new().offset(0.0_f32, 0.0_f32).size(320.0_f32, 180.0_f32), "Title".to_string(), "Body".to_string(), || {
                    rustmp_call!(crate::text::Text, Modifier::new().offset(24.0_f32, 140.0_f32), "Buttons".to_string(), Default::default());
                });
        });
        let all = texts(&commands);
        assert!(all.contains(&"Title".to_string()) && all.contains(&"Buttons".to_string()));
    }

    #[test]
    fn bottom_app_bar_cutout_emits_extra_shape() {
        let without = render(|| {
            rustmp_call!(BottomAppBarWithCutout, Modifier::new().offset(0.0_f32, 0.0_f32).size(400.0_f32, 64.0_f32), None::<MaterialShape>, || {});
        });
        let with = render(|| {
            rustmp_call!(BottomAppBarWithCutout, Modifier::new().offset(0.0_f32, 0.0_f32).size(400.0_f32, 64.0_f32), Some(MaterialShape::Medium), || {});
        });
        assert_eq!(with.len(), without.len() + 1, "cutoutShape 应多绘制一个凹槽");
    }
}
