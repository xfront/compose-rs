//! `Breadcrumb`：水平路径面包屑。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentTypography};

/// 对齐 `Breadcrumb`：水平路径，段间以 `›` 分隔，末段为主色前景、其余为次级色。
#[allow(non_snake_case)]
#[composable]
pub fn Breadcrumb(modifier: Modifier, items: &[String]) {
    let (x, y) = modifier.offsetValue();

    let scheme = currentColorScheme();
    let typography = currentTypography();
    let style = typography.bodyMedium;
    let sep = "›";
    let sepWidth = estimateTextWidth(sep, style.fontSize) + 12.0;
    let mut cursor = x;
    let last = items.len().saturating_sub(1);
    for (index, item) in items.iter().enumerate() {
        let isLast = index == last;
        composer.draw(DrawCmd::Text {
            x: cursor,
            y,
            text: item.clone(),
            size: style.fontSize,
            color: if isLast { scheme.onSurface } else { scheme.onSurfaceVariant },
        });
        cursor += estimateTextWidth(item, style.fontSize);
        if !isLast {
            composer.draw(DrawCmd::Text {
                x: cursor + 6.0,
                y,
                text: sep.to_string(),
                size: style.fontSize,
                color: scheme.outline,
            });
            cursor += sepWidth;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::common::{render, texts};

    #[test]
    fn breadcrumb_separates_segments() {
        let trail = vec!["Root".to_string(), "Docs".to_string(), "Page".to_string()];
        let commands = render(|| {
            rustmp_call!(Breadcrumb, Modifier::new().offset(0.0_f32, 0.0_f32), trail.as_slice());
        });
        let all = texts(&commands);
        assert_eq!(all.iter().filter(|t| *t == "›").count(), 2);
        assert!(all.iter().any(|t| t == "Page"));
    }
}
