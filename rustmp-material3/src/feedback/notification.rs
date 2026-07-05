//! `Notification` / `NotificationStack`：通知卡片及其堆叠。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::{drawContainer, drawRRect};
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentShapes, currentTypography};
use super::common::drawGlyph;

/// 一条通知的数据 —— 对齐参考 `Notification` 的可变内容部分。
#[derive(Clone, Debug, PartialEq)]
pub struct NotificationData {
    pub title: String,
    pub body: String,
    pub time: String,
    pub icon: Option<String>,
}

impl NotificationData {
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            time: String::new(),
            icon: None,
        }
    }

    pub fn withTime(mut self, time: impl Into<String>) -> Self {
        self.time = time.into();
        self
    }

    pub fn withIcon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }
}

/// 单条通知固定高度。
const NOTIFICATION_HEIGHT: f32 = 64.0;

/// 对齐 `Notification`：图标 + 标题 / 正文 + 右上角时间。
#[allow(non_snake_case)]
#[composable]
pub fn Notification(modifier: Modifier, data: NotificationData) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    let scheme = currentColorScheme();
    let typography = currentTypography();
    drawContainer(
        &composer,
        x,
        y,
        width,
        NOTIFICATION_HEIGHT,
        scheme.surfaceContainer,
        currentShapes().extraSmall,
        None,
        1.0,
        scheme.scrim,
    );

    let leftPad = 16.0;
    let mut textX = x + leftPad;
    if let Some(icon) = data.icon {
        let iconCx = textX + 12.0;
        let iconCy = y + NOTIFICATION_HEIGHT / 2.0;
        drawRRect(&composer, iconCx - 14.0, iconCy - 14.0, 28.0, 28.0, 14.0, scheme.secondaryContainer);
        drawGlyph(&composer, iconCx, iconCy, &icon, 16.0, scheme.onSecondaryContainer);
        textX = iconCx + 14.0 + 12.0;
    }

    let titleStyle = typography.titleSmall;
    let bodyStyle = typography.bodySmall;
    let hasBody = !data.body.is_empty();
    let titleY = if hasBody { y + 14.0 } else { y + (NOTIFICATION_HEIGHT - titleStyle.fontSize) / 2.0 };

    // 时间占据右侧一列，标题/正文可用宽度相应收窄。
    let timeWidth = if data.time.is_empty() {
        0.0
    } else {
        estimateTextWidth(&data.time, typography.labelSmall.fontSize) + 16.0
    };

    composer.draw(DrawCmd::Text {
        x: textX,
        y: titleY,
        text: data.title,
        size: titleStyle.fontSize,
        color: scheme.onSurface,
    });
    if hasBody {
        composer.draw(DrawCmd::Text {
            x: textX,
            y: titleY + titleStyle.fontSize + 4.0,
            text: data.body,
            size: bodyStyle.fontSize,
            color: scheme.onSurfaceVariant,
        });
    }
    if !data.time.is_empty() {
        let timeStyle = typography.labelSmall;
        composer.draw(DrawCmd::Text {
            x: x + width - timeWidth,
            y: y + 14.0,
            text: data.time,
            size: timeStyle.fontSize,
            color: scheme.onSurfaceVariant,
        });
    }
}

/// 对齐 `NotificationStack`：自上而下堆叠通知，间距 `gap`。
#[allow(non_snake_case)]
#[composable]
pub fn NotificationStack(modifier: Modifier, items: &[NotificationData], gap: f32) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);

    for (index, item) in items.iter().enumerate() {
        let top = y + (NOTIFICATION_HEIGHT + gap) * index as f32;
        Notification(Modifier::new().offset(x, top).width(width), item.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::common::{render, texts};

    #[test]
    fn notification_stack_lays_out_each_item() {
        let items = vec![
            NotificationData::new("A", "first"),
            NotificationData::new("B", "second"),
        ];
        let commands = render(|| {
            rustmp_call!(NotificationStack, Modifier::new().offset(0.0_f32, 0.0_f32).width(320.0_f32), items.as_slice(), 8.0_f32);
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "A"));
        assert!(all.iter().any(|t| t == "B"));
    }

    #[test]
    fn notification_shows_title_body_time() {
        let data = NotificationData::new("Build", "Completed in 3s")
            .withTime("now")
            .withIcon("✓");
        let commands = render(move || {
            rustmp_call!(Notification, Modifier::new().offset(0.0_f32, 0.0_f32).width(320.0_f32), data.clone());
        });
        let all = texts(&commands);
        assert!(all.iter().any(|t| t == "Build"));
        assert!(all.iter().any(|t| t == "Completed in 3s"));
        assert!(all.iter().any(|t| t == "now"));
    }
}
