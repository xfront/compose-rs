//! `SkeletonText`：多行骨架文本块。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use super::skeleton::Skeleton;

/// 对齐骨架文本块：`lines` 行占位条，末行按 60% 缩短。
#[allow(non_snake_case)]
#[composable]
pub fn SkeletonText(modifier: Modifier, lines: usize, lineHeight: f32, gap: f32) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    if lines == 0 {
        return;
    }
    let barHeight = lineHeight * 0.6;
    for index in 0..lines {
        let isLast = index + 1 == lines;
        let rowWidth = if isLast && lines > 1 { width * 0.6 } else { width };
        let rowY = y + (lineHeight + gap) * index as f32;
        Skeleton(Modifier::new().offset(x, rowY).size(rowWidth, barHeight), barHeight / 2.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::common::render;
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn skeleton_text_stacks_lines() {
        let commands = render(|| {
            rustmp_call!(SkeletonText, Modifier::new().offset(0.0_f32, 0.0_f32).width(200.0_f32), 3usize, 20.0_f32, 4.0_f32);
        });
        assert_eq!(commands.len(), 3);
        // 每行按 (lineHeight + gap) 递进，末行收窄为 60%。
        let rows: Vec<(f32, f32)> = commands
            .iter()
            .map(|c| match c {
                DrawCmd::RRect { y, width, .. } => (*y, *width),
                _ => panic!("expected RRect"),
            })
            .collect();
        assert_eq!(rows[0].0, 0.0);
        assert!((rows[1].0 - 24.0).abs() < 0.01);
        assert!((rows[2].0 - 48.0).abs() < 0.01);
        assert!((rows[0].1 - 200.0).abs() < 0.01);
        assert!((rows[2].1 - 200.0 * 0.6).abs() < 0.01);
    }
}
