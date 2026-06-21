//! `SearchableList`：按查询串过滤的列表（对齐 compose-rs `widgets/data.rs` 的 SearchableList）。

use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};

/// 对齐 `SearchableList`：`query` 由外部输入控件写入，命中行高亮并可点击选中。
#[allow(non_snake_case)]
#[composable]
pub fn SearchableList(
    items: &[String],
    query: MutableState<String>,
    selected: MutableState<usize>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    let composer = currentComposer();
    let scheme = currentColorScheme();
    let style = currentTypography().bodyLarge;
    let rowHeight = 32.0;
    let needle = query.get().to_lowercase();
    let current = selected.get();
    let mut row = 0_usize;
    for (index, item) in items.iter().enumerate() {
        if !needle.is_empty() && !item.to_lowercase().contains(&needle) {
            continue;
        }
        let rowY = y + rowHeight * row as f32;
        if rowY + rowHeight > y + height {
            break;
        }
        if index == current {
            drawRRect(
                &composer,
                x,
                rowY,
                width,
                rowHeight,
                currentShapes().small.radius(width, rowHeight),
                scheme.secondaryContainer,
            );
        }
        composer.draw(DrawCmd::Text {
            x: x + 12.0,
            y: rowY + (rowHeight - style.fontSize) / 2.0,
            text: item.clone(),
            size: style.fontSize,
            color: scheme.onSurface,
        });
        let target = selected;
        rustmp_ui::EventModifier::clickable(true, move || target.set(index))
            .applyTo(&composer, x, rowY, width, rowHeight);
        row += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::{render, texts};

    fn items() -> Vec<String> {
        vec!["Alpha".to_string(), "Beta".to_string(), "Alpine".to_string()]
    }

    #[test]
    fn searchable_list_filters_by_query() {
        let list = items();
        let commands = render(|| {
            let query = remember(|| mutableStateOf("alp".to_string()));
            let selected = remember(|| mutableStateOf(0_usize));
            rustmp_call!(SearchableList, &list, query, selected, 0.0_f32, 0.0_f32, 200.0_f32, 120.0_f32);
        });
        let all = texts(&commands);
        assert!(all.contains(&"Alpha".to_string()) && all.contains(&"Alpine".to_string()));
        assert!(!all.contains(&"Beta".to_string()));
    }

    #[test]
    fn empty_query_shows_all_items() {
        let list = items();
        let commands = render(|| {
            let query = remember(|| mutableStateOf(String::new()));
            let selected = remember(|| mutableStateOf(0_usize));
            rustmp_call!(SearchableList, &list, query, selected, 0.0_f32, 0.0_f32, 200.0_f32, 120.0_f32);
        });
        assert_eq!(texts(&commands).len(), 3);
    }
}
