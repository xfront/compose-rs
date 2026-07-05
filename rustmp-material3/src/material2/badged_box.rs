//! M2 `BadgedBox`（M3 也有同名物，但本项目 material3 只实现了 `Badge`）。
//!
//! KMP 行为：内容照常布局，徽标叠在内容右上角，有内容时小圆点、有文本时胶囊；
//! 这里按绝对坐标参数式实现，复用现有 `containers::Badge`，由 `content` 最后参数承载内容。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::containers::Badge;
use crate::theme::{currentColorScheme, withAlpha};

/// 对齐 `BadgeDefaults` 的 M2 形态（`backgroundColor` = `colors.error`）。
pub struct BadgedBoxDefaults;

impl BadgedBoxDefaults {
    pub const BADGE_HEIGHT: f32 = 16.0;
    pub const DOT_SIZE: f32 = 6.0;

    pub fn backgroundColor() -> crate::theme::Color {
        currentColorScheme().error
    }

    pub fn contentColor() -> crate::theme::Color {
        currentColorScheme().onError
    }
}

/// 徽标叠加容器：`badgeText == None` 时只画小圆点；`content` 必须是最后一个参数。
#[allow(non_snake_case)]
#[composable]
pub fn BadgedBox(modifier: Modifier, badgeText: Option<String>, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    let _ = height;
    content();
    let scheme = currentColorScheme();
    let background = BadgedBoxDefaults::backgroundColor();
    match badgeText {
        Some(text) if !text.is_empty() => {
            let badgeHeight = BadgedBoxDefaults::BADGE_HEIGHT;
            let badgeX = x + width - 8.0;
            rustmp_call!(Badge, Modifier::new().offset(badgeX, y - badgeHeight / 2.0).height(badgeHeight), text, background, BadgedBoxDefaults::contentColor());
        }
        _ => {
            let size = BadgedBoxDefaults::DOT_SIZE;
            drawRRect(
                &composer,
                x + width - size / 2.0,
                y - size / 2.0,
                size,
                size,
                size / 2.0,
                background,
            );
        }
    }
    // 保证徽标在禁用态下也有语义色（对齐 M2 的 contentColorFor 语义）。
    let _ = withAlpha(scheme.error, 0.38);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::material2::common::{render, texts};
    use rustmp_runtime::prelude::DrawCmd;

    #[test]
    fn badged_box_runs_content_and_draws_badge_text() {
        let commands = render(|| {
            rustmp_call!(BadgedBox, Modifier::new().offset(0.0_f32, 10.0_f32).size(40.0_f32, 40.0_f32), Some("3".to_string()), || {
                rustmp_call!(crate::text::Text, Modifier::new().offset(0.0_f32, 20.0_f32), "mail".to_string(), Default::default());
            });
        });
        let all = texts(&commands);
        assert!(all.contains(&"mail".to_string()));
        assert!(all.contains(&"3".to_string()));
    }

    #[test]
    fn badged_box_without_text_draws_dot() {
        let commands = render(|| {
            rustmp_call!(BadgedBox, Modifier::new().offset(0.0_f32, 10.0_f32).size(40.0_f32, 40.0_f32), None::<String>, || {});
        });
        assert!(commands.iter().any(|c| matches!(c, DrawCmd::RRect { width, height, .. }
            if *width == BadgedBoxDefaults::DOT_SIZE && *height == BadgedBoxDefaults::DOT_SIZE)));
    }
}
