//! `Avatar`：圆形首字母头像。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::theme::currentColorScheme;
use super::common::drawAvatar;

/// 对齐 `Avatar`：圆形首字母头像。
#[allow(non_snake_case)]
#[composable]
pub fn Avatar(modifier: Modifier, initials: String) {
    let (x, y) = modifier.offsetValue();
    let size = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    drawAvatar(&composer, x, y, size, &initials, &scheme);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::common::{render, texts};
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn avatar_is_round_and_initials() {
        let commands = render(|| {
            rustmp_call!(Avatar, Modifier::new().offset(0.0_f32, 0.0_f32).size(40.0_f32, 40.0_f32), "JD".to_string());
        });
        assert!(matches!(commands[0], DrawCmd::RRect { width: 40.0, height: 40.0, radius: 20.0, .. }));
        assert!(texts(&commands).iter().any(|t| t == "JD"));
    }
}
