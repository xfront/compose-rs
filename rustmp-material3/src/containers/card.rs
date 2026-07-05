//! `Card`：三种常用变体（filled / elevated / outlined）。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawContainer;
use crate::theme::{currentColorScheme, currentShapes};
use super::common::{CardDefaults, CardVariant};

/// 对齐 `Card` 的三种常用变体。
#[allow(non_snake_case)]
#[composable]
pub fn Card(modifier: Modifier, variant: CardVariant, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let shapes = currentShapes();
    let border = if variant == CardVariant::Outlined {
        Some((1.0_f32, CardDefaults::borderColor(&scheme)))
    } else {
        None
    };
    let elevation = if variant == CardVariant::Elevated {
        CardDefaults::ELEVATED_ELEVATION
    } else {
        0.0
    };
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        CardDefaults::containerColor(&scheme, variant),
        shapes.medium,
        border,
        elevation,
        scheme.scrim,
    );
    content();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{
        MaterialTheme, Shapes, darkColorScheme, lightColorScheme, localColorScheme,
        setLiquidGlass,
    };
    use rustmp_runtime::prelude::DrawCmd;
    use rustmp_runtime::runtime::ComposeContext;

    fn render<F: FnOnce()>(content: F) -> Vec<DrawCmd> {
        let context = ComposeContext::new();
        let window = context.createWindow();
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, lightColorScheme(), Default::default(), Shapes::default(), content);
        });
        context.drawCommands(window)
    }

    fn renderDark<F: FnOnce()>(content: F) -> Vec<DrawCmd> {
        let context = ComposeContext::new();
        let window = context.createWindow();
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, darkColorScheme(), Default::default(), Shapes::default(), content);
        });
        context.drawCommands(window)
    }

    #[test]
    fn cards_are_dark_in_dark_theme() {
        let scheme = darkColorScheme();
        for variant in [CardVariant::Filled, CardVariant::Elevated, CardVariant::Outlined] {
            let commands = renderDark(|| {
                rustmp_call!(Card, Modifier::new().offset(0.0_f32, 0.0_f32).size(100.0_f32, 80.0_f32), variant, || {});
            });
            // 填充色必须来自暗色 token（outlined 会先发描边，故按精确颜色匹配）。
            let expected = CardDefaults::containerColor(&scheme, variant);
            assert!(
                commands.iter().any(|cmd| matches!(cmd, DrawCmd::RRect { color, .. } if *color == expected)),
                "{variant:?} Card 未发出暗色填充 {expected:?}，实际 {:?}",
                commands
            );
        }
    }

    #[test]
    fn card_follows_composition_local_override() {
        // 复刻 Story 的 documentsContent：外层 MaterialTheme 是浅色，文档面板再用
        // CompositionLocalProvider 覆盖为当前 scheme；Card 必须跟随覆盖值。
        let scheme = darkColorScheme();
        let context = ComposeContext::new();
        let window = context.createWindow();
        setLiquidGlass(false);
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, lightColorScheme(), Default::default(), Shapes::default(), || {
                CompositionLocalProvider(localColorScheme(), scheme.clone(), || {
                    rustmp_call!(Card, Modifier::new().offset(0.0_f32, 0.0_f32).size(100.0_f32, 80.0_f32), CardVariant::Filled, || {});
                });
            });
        });
        let commands = context.drawCommands(window);
        let expected = CardDefaults::containerColor(&scheme, CardVariant::Filled);
        assert!(
            commands.iter().any(|cmd| matches!(cmd, DrawCmd::RRect { color, .. } if *color == expected)),
            "Card 必须跟从 provider 覆盖的暗色 scheme，实际 {:?}",
            commands
        );
    }

    #[test]
    fn card_glass_tint_is_dark_under_override() {
        // 液态玻璃开启：GlassPanel 的 tint 必须来自 provider 覆盖后的暗色 scheme。
        let scheme = darkColorScheme();
        let context = ComposeContext::new();
        let window = context.createWindow();
        setLiquidGlass(true);
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, lightColorScheme(), Default::default(), Shapes::default(), || {
                CompositionLocalProvider(localColorScheme(), scheme.clone(), || {
                    rustmp_call!(Card, Modifier::new().offset(0.0_f32, 0.0_f32).size(100.0_f32, 80.0_f32), CardVariant::Filled, || {});
                });
            });
        });
        let commands = context.drawCommands(window);
        match commands.iter().find(|cmd| matches!(cmd, DrawCmd::GlassPanel { .. })) {
            Some(DrawCmd::GlassPanel { tint, .. }) => {
                assert!(tint[3] > 0.8, "暗色玻璃 tint 必须接近不透明，实际 alpha {}", tint[3]);
                let lum = 0.2126 * tint[0] + 0.7152 * tint[1] + 0.0722 * tint[2];
                assert!(lum < 0.35, "玻璃面板 tint 必须是暗色，实际 {:?}", tint);
            }
            other => panic!("液态玻璃下 Card 应发 GlassPanel，实际 {other:?}"),
        }
        setLiquidGlass(false);
    }

    #[test]
    fn outlined_card_draws_border_then_fill() {
        let commands = render(|| {
            rustmp_call!(Card, Modifier::new().offset(0.0_f32, 0.0_f32).size(100.0_f32, 80.0_f32), CardVariant::Outlined, || {});
        });
        assert_eq!(commands.len(), 2);
        assert_eq!(
            commands[0],
            DrawCmd::RRect {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 80.0,
                radius: 12.0,
                color: lightColorScheme().outlineVariant,
            }
        );
    }
}
