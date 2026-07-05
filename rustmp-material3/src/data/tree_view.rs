//! `TreeView`：按层级缩进的树行列表（含 [`TreeRow`] 数据）。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};
use super::common::drawGlyph;

/// 树行数据（扁平表达，`depth` 控制缩进；`hasChildren` / `expanded` 控制展开标记）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub label: String,
    pub depth: usize,
    pub hasChildren: bool,
    pub expanded: bool,
}

impl TreeRow {
    pub fn new(label: impl Into<String>, depth: usize) -> Self {
        Self { label: label.into(), depth, hasChildren: false, expanded: false }
    }

    pub fn with_children(mut self, expanded: bool) -> Self {
        self.hasChildren = true;
        self.expanded = expanded;
        self
    }
}

/// 对齐 `TreeView`：按层级缩进的树行列表，带子节点的行渲染展开箭头。
#[allow(non_snake_case)]
#[composable]
pub fn TreeView(modifier: Modifier, rows: &[TreeRow], selected: usize) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let typography = currentTypography();
    let style = typography.bodyMedium;
    let rowHeight = 36.0;
    let indent = 20.0;
    for (index, row) in rows.iter().enumerate() {
        let rowY = y + rowHeight * index as f32;
        let isSelected = index == selected;
        if isSelected {
            drawRRect(&composer, x, rowY, width, rowHeight, currentShapes().extraSmall.radius(width, rowHeight), scheme.secondaryContainer);
        }
        let textX = x + 12.0 + indent * row.depth as f32;
        if row.hasChildren {
            drawGlyph(
                &composer,
                textX + 8.0,
                rowY + rowHeight / 2.0,
                if row.expanded { "⌄" } else { "›" },
                14.0,
                scheme.onSurfaceVariant,
            );
        }
        composer.draw(DrawCmd::Text {
            x: textX + (if row.hasChildren { 24.0 } else { 0.0 }),
            y: rowY + (rowHeight - style.fontSize) / 2.0,
            text: row.label.clone(),
            size: style.fontSize,
            color: if isSelected { scheme.onSecondaryContainer } else { scheme.onSurface },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::common::{render, texts};

    #[test]
    fn tree_view_indents_children() {
        let rows = vec![
            TreeRow::new("Root", 0).with_children(true),
            TreeRow::new("Child", 1),
        ];
        let commands = render(|| {
            rustmp_call!(TreeView, Modifier::new().offset(0.0_f32, 0.0_f32).width(300.0_f32), rows.as_slice(), 0usize);
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "Root"));
        assert!(all.iter().any(|t| t == "Child"));
        assert!(all.iter().any(|t| t == "⌄"));
    }
}
