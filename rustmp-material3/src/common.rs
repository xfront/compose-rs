//! Material3 组件共用的绘制与状态色工具。

use rustmp_foundation::{
    collectIsFocusedAsState, collectIsHoveredAsState, collectIsPressedAsState,
    InteractionSource, MutableInteractionSource,
};
use rustmp_runtime::prelude::*;
#[cfg(test)]
use crate::ui::Modifier;

use crate::theme::{currentColorScheme, glassSpecFor, Color, MaterialShape};
pub use crate::theme::withAlpha;

pub fn darken(color: Color, factor: f32) -> Color {
    [
        (color[0] * factor).clamp(0.0, 1.0),
        (color[1] * factor).clamp(0.0, 1.0),
        (color[2] * factor).clamp(0.0, 1.0),
        color[3],
    ]
}

pub fn overlay(base: Color, top: Color, alpha: f32) -> Color {
    [
        base[0] * (1.0 - alpha) + top[0] * alpha,
        base[1] * (1.0 - alpha) + top[1] * alpha,
        base[2] * (1.0 - alpha) + top[2] * alpha,
        base[3],
    ]
}

fn stateLayerTop(base: Color) -> Color {
    if currentColorScheme().isDark() {
        [1.0, 1.0, 1.0, base[3]]
    } else {
        [0.0, 0.0, 0.0, base[3]]
    }
}

/// 将 Press/Hover/Focus 交互近似为 state layer 颜色（KMP 的 ripple/state layer）。
pub fn stateColor(base: Color, source: &MutableInteractionSource) -> Color {
    let top = stateLayerTop(base);
    if source.isPressed() {
        overlay(base, top, 0.12)
    } else if source.isHovered() {
        overlay(base, top, 0.08)
    } else if source.isFocused() {
        overlay(base, top, 0.10)
    } else {
        base
    }
}

/// 按下态的简便入口；保留独立函数以避免组件重复调用派生状态。
pub fn pressedColor(base: Color, source: &MutableInteractionSource) -> Color {
    let pressed = collectIsPressedAsState(source);
    let hovered = collectIsHoveredAsState(source);
    let focused = collectIsFocusedAsState(source);
    let top = stateLayerTop(base);
    if pressed.value() {
        overlay(base, top, 0.12)
    } else if hovered.value() {
        overlay(base, top, 0.08)
    } else if focused.value() {
        overlay(base, top, 0.10)
    } else {
        base
    }
}

/// 发射圆角/直角容器；border 通过外框 + 内缩填充近似。
pub fn drawContainer(
    composer: &Composer,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    container: Color,
    shape: MaterialShape,
    border: Option<(f32, Color)>,
    elevation: f32,
    scrim: Color,
) {
    let radius = shape.radius(width, height).min(width / 2.0).min(height / 2.0);

    // 玻璃态：按容器色解析材质，深色容器保留深色不透明玻璃，避免浅色前景「白底白字」。
    let spec = glassSpecFor(container).withRadius(radius);
    if spec.enabled {
        composer.glassPanel(
            x,
            y,
            width,
            height,
            spec.radius,
            spec.tint,
            spec.blur,
            spec.highlight,
            spec.outline,
            spec.line,
        );
        return;
    }

    if elevation > 0.0 {
        drawRRect(
            composer,
            x,
            y + elevation * 0.5,
            width,
            height,
            radius,
            [scrim[0], scrim[1], scrim[2], 0.12],
        );
    }

    if let Some((strokeWidth, strokeColor)) = border {
        let strokeWidth = strokeWidth.max(0.0);
        drawRRect(composer, x, y, width, height, radius, strokeColor);
        drawRRect(
            composer,
            x + strokeWidth,
            y + strokeWidth,
            (width - strokeWidth * 2.0).max(0.0),
            (height - strokeWidth * 2.0).max(0.0),
            (radius - strokeWidth).max(0.0),
            container,
        );
    } else {
        drawRRect(composer, x, y, width, height, radius, container);
    }
}

/// radius 为 0 时退化为 Rect，否则使用 RRect。
pub fn drawRRect(
    composer: &Composer,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
    color: Color,
) {
    if radius <= 0.0 {
        composer.draw(DrawCmd::Rect { x, y, width, height, color });
    } else {
        composer.draw(DrawCmd::RRect { x, y, width, height, radius, color });
    }
}

/// crate 内通用测试工具：在 M3 主题下把一段组合渲染为绘制命令（复用已有 window）。
#[cfg(test)]
pub(crate) fn renderOn<F: FnOnce()>(window: rustmp_runtime::runtime::WindowId, content: F) -> Vec<DrawCmd> {
    use crate::theme::{MaterialTheme, Shapes, Typography, lightColorScheme};
    use rustmp_runtime::runtime::ComposeContext;

    let context = ComposeContext;
    context.recompose(window, |_| {
        rustmp_call!(MaterialTheme, lightColorScheme(), Typography::default(), Shapes::default(), content);
    });
    context.drawCommands(window)
}

/// crate 内通用测试工具：自建 context / window 后渲染（不复用外部 `MutableState`）。
#[cfg(test)]
pub(crate) fn render<F: FnOnce()>(content: F) -> Vec<DrawCmd> {
    let context = rustmp_runtime::runtime::ComposeContext::new();
    let window = context.createWindow();
    let _ = context;
    renderOn(window, content)
}

/// 抽取绘制命令里的文本。
#[cfg(test)]
pub(crate) fn texts(commands: &[DrawCmd]) -> Vec<String> {
    commands
        .iter()
        .filter_map(|c| match c {
            DrawCmd::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{
        setLiquidGlass, MaterialTheme, Shapes, Typography, lightColorScheme,
    };
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn overlay_blends_rgb_and_keeps_alpha() {
        let base: Color = [0.2, 0.4, 0.6, 1.0];
        let result = overlay(base, [1.0, 1.0, 1.0, 1.0], 0.5);
        assert_eq!(result, [0.6, 0.7, 0.8, 1.0]);
    }

    #[test]
    fn draw_container_emits_glass_panel_when_enabled() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        setLiquidGlass(true);
        context.recompose(window, |composer| {
            rustmp_call!(MaterialTheme, lightColorScheme(), Typography::default(), Shapes::default(), || {
                drawContainer(
                    composer,
                    0.0,
                    0.0,
                    100.0,
                    40.0,
                    [1.0, 1.0, 1.0, 1.0],
                    MaterialShape::Medium,
                    None,
                    0.0,
                    [0.0, 0.0, 0.0, 1.0],
                );
            });
        });
        let commands = context.drawCommands(window);
        assert!(commands.iter().any(|cmd| matches!(cmd, DrawCmd::GlassPanel { .. })));
        setLiquidGlass(false);
    }

    #[test]
    fn one_toggle_glassifies_all_control_surfaces() {
        use crate::containers::{Card, CardVariant, Panel};
        use crate::ribbon::{RibbonCommandId, RibbonGroup, RibbonItem, RibbonModel, RibbonTab};

        let model = RibbonModel::new(vec![RibbonTab::new(
            "Home",
            vec![RibbonGroup::new(
                "Clipboard",
                vec![
                    RibbonItem::new("Paste", "▤", RibbonCommandId(1)),
                    RibbonItem::new("Cut", "✂", RibbonCommandId(2)),
                ],
            )],
        )]);
        let context = ComposeContext::new();
        let window = context.createWindow();
        setLiquidGlass(true);
        context.recompose(window, |composer| {
            rustmp_call!(
                MaterialTheme,
                lightColorScheme(),
                Typography::default(),
                Shapes::default(),
                || {
                    rustmp_call!(Panel, Modifier::new().offset(10.0_f32, 10.0_f32).size(120.0_f32, 60.0_f32), 8.0_f32, [1.0, 1.0, 1.0, 1.0]);
                    rustmp_call!(Card, Modifier::new().offset(150.0_f32, 10.0_f32).size(120.0_f32, 60.0_f32), CardVariant::Filled, || {});
                    rustmp_call!(crate::ribbon::Ribbon, Modifier::new().offset(0.0_f32, 100.0_f32).size(400.0_f32, 116.0_f32), model, 0_usize, false);
                    let _ = composer;
                }
            );
        });
        let commands = context.drawCommands(window);
        let glassPanels = commands
            .iter()
            .filter(|cmd| matches!(cmd, DrawCmd::GlassPanel { .. }))
            .count();
        assert!(glassPanels >= 4, "所有面板类控件都应随一个开关切成玻璃，实际 {glassPanels}");
        setLiquidGlass(false);
    }

    #[test]
    fn dark_container_keeps_opaque_tint_for_light_foreground() {
        use crate::buttons::{ButtonDefaults, FilledButton};
        use crate::containers::Snackbar;
        use rustmp_foundation::mutableInteractionSourceOf;

        let context = ComposeContext::new();
        let window = context.createWindow();
        setLiquidGlass(true);
        let scheme = lightColorScheme();
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, scheme.clone(), Typography::default(), Shapes::default(), || {
                rustmp_call!(
                    FilledButton,
                    Modifier::new().offset(0.0_f32, 0.0_f32).size(100.0_f32, 40.0_f32),
                    "OK".to_string(),
                    true,
                    mutableInteractionSourceOf()
                );
                rustmp_call!(Snackbar, Modifier::new().offset(0.0_f32, 60.0_f32).size(300.0_f32, 48.0_f32), "Saved".to_string(), None);
            });
        });
        let commands = context.drawCommands(window);
        let panels: Vec<_> = commands
            .iter()
            .filter_map(|cmd| match cmd {
                DrawCmd::GlassPanel { tint, .. } => Some(*tint),
                _ => None,
            })
            .collect();
        assert_eq!(panels.len(), 2);
        assert_eq!(panels[0][0..3], scheme.primary[0..3], "FilledButton 保留 primary 深色玻璃");
        assert!(panels[0][3] > 0.8, "深色容器玻璃需足够不透明，否则 onPrimary 白字看不清");
        assert_eq!(panels[1][0..3], scheme.inverseSurface[0..3], "Snackbar 保留 inverseSurface 深色玻璃");
        assert!(panels[1][3] > 0.8, "Snackbar 需深色玻璃，否则 inverseOnSurface 浅字看不清");
        assert_eq!(ButtonDefaults::filledColors(&scheme).content, scheme.onPrimary);
        setLiquidGlass(false);
    }
}
