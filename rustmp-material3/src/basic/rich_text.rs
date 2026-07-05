//! `RichText` / `TextSpan`：按片段串排的富文本（对齐 compose-rs `widgets/advanced.rs` 的 RichText）。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentTypography, Color};

/// 一段带样式的文本。
#[derive(Clone, Debug, PartialEq)]
pub struct TextSpan {
    pub text: String,
    pub size: f32,
    pub color: Option<Color>,
    pub bold: bool,
}

impl TextSpan {
    pub fn new(text: impl Into<String>, size: f32) -> Self {
        Self { text: text.into(), size, color: None, bold: false }
    }

    pub fn withColor(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }
}

/// 对齐 `RichText(spans)`：顺序累加文本宽度，逐段发射 `DrawCmd::Text`。
#[allow(non_snake_case)]
#[composable]
pub fn RichText(modifier: Modifier, spans: &[TextSpan]) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let defaultSize = currentTypography().bodyMedium.fontSize;
    let mut cursor = x;
    for span in spans {
        let size = if span.size > 0.0 { span.size } else { defaultSize };
        let textWidth = estimateTextWidth(&span.text, size);
        if cursor + textWidth > x + width {
            break;
        }
        let color = span.color.unwrap_or(scheme.onSurface);
        composer.draw(DrawCmd::Text {
            x: cursor,
            y,
            text: span.text.clone(),
            size,
            color,
        });
        cursor += textWidth;
        if span.bold {
            // 字重在当前 DrawCmd 里不参与栅格化，用一次重叠描字近似加粗。
            composer.draw(DrawCmd::Text {
                x: cursor - textWidth + 0.6,
                y,
                text: span.text.clone(),
                size,
                color,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{render, texts};

    #[test]
    fn rich_text_draws_every_span_in_order() {
        let spans = vec![
            TextSpan::new("Hello ", 14.0),
            TextSpan::new("World", 14.0).withColor([1.0, 0.0, 0.0, 1.0]),
        ];
        let commands = render(|| {
            rustmp_call!(RichText, Modifier::new().offset(0.0_f32, 0.0_f32).width(300.0_f32), &spans);
        });
        let all = texts(&commands);
        assert_eq!(all[0], "Hello ");
        assert_eq!(all[1], "World");
    }

    #[test]
    fn rich_text_stops_at_width() {
        let spans = vec![TextSpan::new("a very long sentence", 14.0), TextSpan::new("tail", 14.0)];
        let commands = render(|| {
            rustmp_call!(RichText, Modifier::new().offset(0.0_f32, 0.0_f32).width(40.0_f32), &spans);
        });
        assert!(texts(&commands).is_empty());
    }
}
