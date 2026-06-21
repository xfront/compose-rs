//! 容器组件共享的变体枚举、颜色 token 与工具函数。

use crate::common::withAlpha;
use crate::theme::{Color, ColorScheme};

/// Card 变体，对齐 `CardDefaults` 的 filled/elevated/outlined。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardVariant {
    Filled,
    Elevated,
    Outlined,
}

/// 对齐 `CardDefaults` 的颜色与尺寸 token。
pub struct CardDefaults;

impl CardDefaults {
    pub const CONTAINER_PADDING: f32 = 16.0;
    pub const ELEVATED_ELEVATION: f32 = 1.0;

    pub fn containerColor(scheme: &ColorScheme, variant: CardVariant) -> Color {
        match variant {
            CardVariant::Filled => scheme.surfaceContainerHighest,
            CardVariant::Elevated => scheme.surfaceContainerLow,
            CardVariant::Outlined => scheme.surface,
        }
    }

    pub fn contentColor(scheme: &ColorScheme) -> Color {
        scheme.onSurface
    }

    pub fn borderColor(scheme: &ColorScheme) -> Color {
        scheme.outlineVariant
    }
}

/// 供调用方构造半透明角色色（禁用态/覆盖层）。
pub fn contentOverlay(color: Color, alpha: f32) -> Color {
    withAlpha(color, alpha)
}
