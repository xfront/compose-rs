//! `AvatarGroup`：向左重叠排布的头像组。

use rustmp_runtime::prelude::*;

use crate::theme::currentColorScheme;
use super::common::drawAvatar;

/// 对齐 `AvatarGroup`：向左重叠排布的头像组。
#[allow(non_snake_case)]
#[composable]
pub fn AvatarGroup(initials: &[String], x: f32, y: f32, size: f32) {
    let scheme = currentColorScheme();
    let step = size * 0.7;
    for (index, name) in initials.iter().enumerate() {
        drawAvatar(&composer, x + step * index as f32, y, size, name, &scheme);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::common::render;
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn avatar_group_overlaps_members() {
        let members = vec!["A".to_string(), "B".to_string(), "C".to_string()];
        let commands = render(|| {
            rustmp_call!(AvatarGroup, members.as_slice(), 0.0_f32, 0.0_f32, 40.0_f32);
        });
        assert_eq!(commands.iter().filter(|c| matches!(c, DrawCmd::RRect { radius: 20.0, .. })).count(), 3);
    }
}
