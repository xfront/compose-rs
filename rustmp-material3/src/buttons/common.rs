//! Button 家族共享的状态色、尺寸 token 与内部绘制流程。

use rustmp_foundation::MutableInteractionSource;
use rustmp_runtime::prelude::*;

use crate::common::{drawContainer, pressedColor, withAlpha};
use crate::theme::{Color, ColorScheme, MaterialShape, TextStyle, currentColorScheme};

/// 按钮状态色，对齐 `ButtonColors` 的四个角色。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonColors {
    pub container: Color,
    pub content: Color,
    pub outline: Color,
    pub disabled_container: Color,
    pub disabled_content: Color,
    pub disabled_outline: Color,
}

impl ButtonColors {
    pub fn new(container: Color, content: Color, outline: Color) -> Self {
        Self {
            container,
            content,
            outline,
            disabled_container: [0.0, 0.0, 0.0, 0.0],
            disabled_content: withAlpha(content, 0.38),
            disabled_outline: withAlpha(outline, 0.12),
        }
    }

    pub fn containerFor(&self, enabled: bool, source: &MutableInteractionSource) -> Color {
        if enabled {
            pressedColor(self.container, source)
        } else {
            self.disabled_container
        }
    }

    pub fn contentFor(&self, enabled: bool) -> Color {
        if enabled {
            self.content
        } else {
            self.disabled_content
        }
    }

    pub fn outlineFor(&self, enabled: bool) -> Color {
        if enabled {
            self.outline
        } else {
            self.disabled_outline
        }
    }

    /// 对齐 KMP `ButtonColors.copy`：透明色表示沿用当前字段值。
    pub fn copy(
        self,
        container: Color,
        content: Color,
        disabled_container: Color,
        disabled_content: Color,
    ) -> Self {
        Self {
            container: if isSpecified(container) { container } else { self.container },
            content: if isSpecified(content) { content } else { self.content },
            disabled_container: if isSpecified(disabled_container) {
                disabled_container
            } else {
                self.disabled_container
            },
            disabled_content: if isSpecified(disabled_content) {
                disabled_content
            } else {
                self.disabled_content
            },
            outline: self.outline,
            disabled_outline: self.disabled_outline,
        }
    }
}

fn isSpecified(color: Color) -> bool {
    color[3] > 0.0
}

/// Color.Unspecified 的 rustmp 表示：透明色，在 `copy` 中表示「沿用基础色」。
pub const UNSPECIFIED_COLOR: Color = [0.0, 0.0, 0.0, 0.0];

/// 对齐 KMP `PaddingValues` 的四向内容边距。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContentPadding {
    pub start: f32,
    pub top: f32,
    pub end: f32,
    pub bottom: f32,
}

impl ContentPadding {
    pub fn uniform(all: f32) -> Self {
        Self { start: all, top: all, end: all, bottom: all }
    }

    pub fn horizontal(horizontal: f32, vertical: f32) -> Self {
        Self { start: horizontal, top: vertical, end: horizontal, bottom: vertical }
    }

    pub fn horizontalPadding(self) -> f32 {
        self.start + self.end
    }
}

/// 对齐 `ButtonDefaults` 的颜色/尺寸 token。
pub struct ButtonDefaults;

impl ButtonDefaults {
    /// 对齐 `ButtonDefaults.MinWidth = 58.dp`。
    pub const MIN_WIDTH: f32 = 58.0;
    pub const MIN_HEIGHT: f32 = 40.0;
    pub const ICON_SIZE: f32 = 24.0;
    pub const CONTENT_PADDING: f32 = 16.0;

    /// 对齐 `ButtonDefaults.ContentPadding`：水平 16，垂直 8。
    pub fn contentPadding() -> ContentPadding {
        ContentPadding::horizontal(Self::CONTENT_PADDING, 8.0)
    }

    /// 对齐 `ButtonDefaults.IconSpacing`。
    pub const ICON_SPACING: f32 = 8.0;

    pub fn filledColors(scheme: &ColorScheme) -> ButtonColors {
        let mut colors = ButtonColors::new(scheme.primary, scheme.onPrimary, [0.0; 4]);
        colors.disabled_container = withAlpha(scheme.onSurface, 0.12);
        colors.disabled_content = withAlpha(scheme.onSurface, 0.38);
        colors
    }

    pub fn tonalColors(scheme: &ColorScheme) -> ButtonColors {
        let mut colors = ButtonColors::new(
            scheme.secondaryContainer,
            scheme.onSecondaryContainer,
            [0.0; 4],
        );
        colors.disabled_container = withAlpha(scheme.onSurface, 0.12);
        colors.disabled_content = withAlpha(scheme.onSurface, 0.38);
        colors
    }

    pub fn outlinedColors(scheme: &ColorScheme) -> ButtonColors {
        ButtonColors::new([0.0; 4], scheme.primary, scheme.outline)
    }

    pub fn textColors(scheme: &ColorScheme) -> ButtonColors {
        ButtonColors::new([0.0; 4], scheme.primary, [0.0; 4])
    }

    pub fn elevatedColors(scheme: &ColorScheme) -> ButtonColors {
        let mut colors = ButtonColors::new(
            scheme.surfaceContainerLow,
            scheme.primary,
            [0.0; 4],
        );
        colors.disabled_container = withAlpha(scheme.onSurface, 0.12);
        colors.disabled_content = withAlpha(scheme.onSurface, 0.38);
        colors
    }

    pub fn fabColors(scheme: &ColorScheme) -> ButtonColors {
        ButtonColors::new(scheme.primaryContainer, scheme.onPrimaryContainer, [0.0; 4])
    }

    pub fn iconColors(scheme: &ColorScheme) -> ButtonColors {
        ButtonColors::new([0.0; 4], scheme.onSurfaceVariant, scheme.outline)
    }
}

pub(crate) fn composeButton(
    composer: &Composer,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    colors: ButtonColors,
    shape: MaterialShape,
    enabled: bool,
    border: bool,
    elevation: f32,
    source: &MutableInteractionSource,
) {
    let scheme = currentColorScheme();
    let container = colors.containerFor(enabled, source);
    let outline = if border {
        Some((1.0_f32, colors.outlineFor(enabled)))
    } else {
        None
    };
    drawContainer(
        composer,
        x,
        y,
        width,
        height,
        container,
        shape,
        outline,
        elevation,
        scheme.scrim,
    );
}

pub(crate) fn composeLabelButton(
    composer: &Composer,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    label: String,
    colors: ButtonColors,
    shape: MaterialShape,
    style: TextStyle,
    enabled: bool,
    border: bool,
    elevation: f32,
    source: &MutableInteractionSource,
) {
    composeButton(
        composer, x, y, width, height, colors, shape, enabled, border, elevation, source,
    );
    let contentColor = colors.contentFor(enabled);
    let metrics = measureText(&label, style.fontSize);
    // valo 段落以左上角为原点绘制，按真实行高垂直居中，避免 fontSize 近似导致偏下。
    let lineHeight = if metrics.height > 0.0 { metrics.height } else { style.fontSize };
    composer.draw(DrawCmd::Text {
        x: x + (width - metrics.width) / 2.0,
        y: y + (height - lineHeight) / 2.0,
        text: label,
        size: style.fontSize,
        color: contentColor,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_defaults_match_kmp_tokens() {
        assert_eq!(ButtonDefaults::MIN_WIDTH, 58.0);
        let padding = ButtonDefaults::contentPadding();
        assert_eq!(padding, ContentPadding::horizontal(16.0, 8.0));
        assert_eq!(padding.horizontalPadding(), 32.0);
        let base = ButtonColors::new([0.1, 0.2, 0.3, 1.0], [1.0, 1.0, 1.0, 1.0], [0.0; 4]);
        let copied = base.copy([0.9, 0.8, 0.7, 1.0], UNSPECIFIED_COLOR, UNSPECIFIED_COLOR, UNSPECIFIED_COLOR);
        assert_eq!(copied.container, [0.9, 0.8, 0.7, 1.0]);
        assert_eq!(copied.content, base.content);
        assert_eq!(copied.disabled_content, base.disabled_content);
    }
}
