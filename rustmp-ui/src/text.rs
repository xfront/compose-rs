//! 对齐 `ui-text` 的样式与带注解字符串数据层。
//!
//! 字体文件、Paragraph 排版与 IME 依赖平台，这里只实现可组合样式与注解区间。

use crate::unit::{Density, TextUnit};

use rustmp_runtime::runtime::Color;

/// 对齐 `FontWeight` 的常用枚举。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontWeight {
    Thin,
    ExtraLight,
    Light,
    Normal,
    Medium,
    SemiBold,
    Bold,
    ExtraBold,
    Black,
}

impl FontWeight {
    pub fn value(self) -> u32 {
        match self {
            Self::Thin => 100,
            Self::ExtraLight => 200,
            Self::Light => 300,
            Self::Normal => 400,
            Self::Medium => 500,
            Self::SemiBold => 600,
            Self::Bold => 700,
            Self::ExtraBold => 800,
            Self::Black => 900,
        }
    }
}

/// 对齐 `FontStyle`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontStyle {
    Normal,
    Italic,
}

/// 对齐 `FontFamily` 的通用别名。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FontFamily {
    Default,
    Serif,
    SansSerif,
    Monospace,
    Custom(String),
}

/// 对齐 `TextAlign`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Right,
    Center,
    Justify,
    Start,
    End,
}

/// 对齐 `TextOverflow`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextOverflow {
    Clip,
    Ellipsis,
    Visible,
}

/// 对齐 `SpanStyle`：作用于一段字符的样式。
#[derive(Clone, Debug, PartialEq)]
pub struct SpanStyle {
    pub color: Option<Color>,
    pub fontSize: Option<TextUnit>,
    pub fontWeight: Option<FontWeight>,
    pub fontStyle: Option<FontStyle>,
    pub fontFamily: Option<FontFamily>,
    pub letterSpacing: Option<TextUnit>,
}

impl Default for SpanStyle {
    fn default() -> Self {
        Self {
            color: None,
            fontSize: None,
            fontWeight: None,
            fontStyle: None,
            fontFamily: None,
            letterSpacing: None,
        }
    }
}

/// 对齐 `ParagraphStyle`：作用于整段的排版属性。
#[derive(Clone, Debug, PartialEq)]
pub struct ParagraphStyle {
    pub textAlign: Option<TextAlign>,
    pub lineHeight: Option<TextUnit>,
    pub textOverflow: Option<TextOverflow>,
}

impl Default for ParagraphStyle {
    fn default() -> Self {
        Self {
            textAlign: None,
            lineHeight: None,
            textOverflow: None,
        }
    }
}

/// 对齐 `TextStyle`：组合 SpanStyle 与 ParagraphStyle。
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    pub spanStyle: SpanStyle,
    pub paragraphStyle: ParagraphStyle,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            spanStyle: SpanStyle::default(),
            paragraphStyle: ParagraphStyle::default(),
        }
    }
}

impl TextStyle {
    pub fn fontSize(self) -> Option<TextUnit> {
        self.spanStyle.fontSize
    }

    pub fn color(self) -> Option<Color> {
        self.spanStyle.color
    }

    /// 解析为 `DrawCmd::Text` 可用的字号（像素）。
    pub fn resolveFontSize(self, density: Density) -> f32 {
        let base = 14.0 * density.fontScale;
        match self.spanStyle.fontSize {
            Some(unit) if unit.isSp() => density.textUnitToPx(unit),
            Some(unit) if unit.isEm() => unit.emToPx(base),
            Some(unit) if unit.isUnspecified() => base,
            _ => base,
        }
    }
}

/// 带区间的字符串，对齐 `AnnotatedString`。
#[derive(Clone, Debug, PartialEq)]
pub struct AnnotatedString {
    pub text: String,
    pub spanStyles: Vec<(usize, usize, SpanStyle)>,
    pub paragraphStyles: Vec<(usize, usize, ParagraphStyle)>,
}

impl AnnotatedString {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            spanStyles: Vec::new(),
            paragraphStyles: Vec::new(),
        }
    }

    pub fn addSpanStyle(&mut self, start: usize, end: usize, style: SpanStyle) {
        self.spanStyles.push((start, end, style));
    }

    pub fn addParagraphStyle(&mut self, start: usize, end: usize, style: ParagraphStyle) {
        self.paragraphStyles.push((start, end, style));
    }

    pub fn length(&self) -> usize {
        self.text.chars().count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_style_resolves_font_size_with_density() {
        let style = TextStyle {
            spanStyle: SpanStyle {
                fontSize: Some(TextUnit::sp(12.0)),
                ..SpanStyle::default()
            },
            ..TextStyle::default()
        };
        assert_eq!(style.resolveFontSize(Density::new(2.0, 1.5)), 36.0);
        assert_eq!(FontWeight::Bold.value(), 700);
    }

    #[test]
    fn annotated_string_keeps_style_ranges() {
        let mut text = AnnotatedString::new("Hello world");
        text.addSpanStyle(0, 5, SpanStyle {
            fontWeight: Some(FontWeight::Bold),
            ..SpanStyle::default()
        });
        assert_eq!(text.length(), 11);
        assert_eq!(text.spanStyles.len(), 1);
    }
}
