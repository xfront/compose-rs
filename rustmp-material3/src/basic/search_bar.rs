//! `SearchBar`：圆角搜索字段外观。

use rustmp_runtime::prelude::*;

use crate::common::drawContainer;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};
use super::common::drawGlyph;

/// 对齐 `SearchBar`：圆角搜索字段外观（放大镜 + 文本 / 占位符）。
#[allow(non_snake_case)]
#[composable]
pub fn SearchBar(query: String, placeholder: String, x: f32, y: f32, width: f32, height: f32) {
    let scheme = currentColorScheme();
    let style = currentTypography().bodyLarge;
    drawContainer(
        &composer,
        x,
        y,
        width,
        height,
        scheme.surfaceContainerHigh,
        currentShapes().full,
        Some((1.0_f32, scheme.outlineVariant)),
        0.0,
        scheme.scrim,
    );
    drawGlyph(&composer, x + 24.0, y + height / 2.0, "⌕", 20.0, scheme.onSurfaceVariant);
    let hasQuery = !query.is_empty();
    composer.draw(DrawCmd::Text {
        x: x + 44.0,
        y: y + (height - style.fontSize) / 2.0,
        text: if hasQuery { query } else { placeholder },
        size: style.fontSize,
        color: if hasQuery { scheme.onSurface } else { scheme.onSurfaceVariant },
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::common::{render, texts};

    #[test]
    fn search_bar_prefers_query_over_placeholder() {
        let withQuery = render(|| {
            rustmp_call!(SearchBar, "rust".to_string(), "Search".to_string(), 0.0_f32, 0.0_f32, 300.0_f32, 48.0_f32);
        });
        let all = texts(&withQuery);
        assert!(all.iter().any(|t| t == "rust"));
        assert!(!all.iter().any(|t| t == "Search"));

        let empty = render(|| {
            rustmp_call!(SearchBar, String::new(), "Search".to_string(), 0.0_f32, 0.0_f32, 300.0_f32, 48.0_f32);
        });
        assert!(texts(&empty).iter().any(|t| t == "Search"));
    }
}
