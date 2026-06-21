//! Material3 `Text` 控件。

use rustmp_runtime::prelude::*;

use crate::theme::{TextStyle, currentContentColor};

/// 对齐 `androidx.compose.material3.Text`：读取 `LocalContentColor` 后发射文本。
#[allow(non_snake_case)]
#[composable]
pub fn Text(text: String, x: f32, y: f32, style: TextStyle) {
    let _ = composer.addNode("material3_text");
    let fallback = currentContentColor();
    let resolved = style.resolvedColor(fallback);
    composer.draw(DrawCmd::Text {
        x,
        y,
        text,
        size: style.fontSize,
        color: resolved,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{MaterialTheme, lightColorScheme};
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn text_uses_theme_content_color_and_style() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let scheme = lightColorScheme();
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, scheme.clone(), Default::default(), Default::default(), || {
                rustmp_call!(Text, "Hello".to_string(), 4.0_f32, 8.0_f32, Default::default());
            });
        });
        let commands = context.drawCommands(window);
        assert!(commands.iter().any(|command| matches!(
            command,
            DrawCmd::Text { text, color, .. } if text == "Hello" && *color == scheme.onSurface
        )));
    }
}
