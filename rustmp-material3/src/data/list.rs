//! `List` / `ListCustom`：纵向列表（选中行胶囊高亮）。

use rustmp_runtime::prelude::*;

use super::common::ListItemData;
use super::list_item::ListItem;

/// 单个列表条目的固定高度近似（对齐 M3 two-line 上限）。
const LIST_ROW_HEIGHT: f32 = 56.0;

/// 对齐 `List`：字符串纵向列表，选中行胶囊高亮。
#[allow(non_snake_case)]
#[composable]
pub fn List(items: &[String], selected: usize, x: f32, y: f32, width: f32) {
    let labels: Vec<ListItemData> = items
        .iter()
        .map(|label| ListItemData {
            primary: label.clone(),
            secondary: None,
            leading: None,
            trailing: None,
        })
        .collect();
    ListCustom(labels.as_slice(), selected, x, y, width);
}

/// 对齐 `ListCustom`：可副标题 / 图标的纵向列表。
#[allow(non_snake_case)]
#[composable]
pub fn ListCustom(items: &[ListItemData], selected: usize, x: f32, y: f32, width: f32) {
    for (index, item) in items.iter().enumerate() {
        let rowY = y + LIST_ROW_HEIGHT * index as f32;
        ListItem(
            item.primary.clone(),
            item.secondary.clone(),
            item.leading.clone(),
            item.trailing.clone(),
            index == selected,
            x,
            rowY,
            width,
            LIST_ROW_HEIGHT,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::common::{render, texts};

    #[test]
    fn list_renders_every_row() {
        let items = vec!["A".to_string(), "B".to_string(), "C".to_string()];
        let commands = render(|| {
            rustmp_call!(List, items.as_slice(), 1usize, 0.0_f32, 0.0_f32, 240.0_f32);
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "A"));
        assert!(all.iter().any(|t| t == "C"));
    }
}
