//! Material 3 ColorScheme 值类型（独立于 material feature，渲染层始终可用）。

use crate::foundation::Color;

/// 颜色方案 — Compose `ColorScheme`（Material 3 精简，覆盖全部控件取色面）。
#[derive(Clone, Copy, Debug)]
pub struct ColorScheme {
    pub primary: Color,
    pub on_primary: Color,
    pub primary_container: Color,
    pub on_primary_container: Color,
    pub secondary: Color,
    pub on_secondary: Color,
    pub secondary_container: Color,
    pub on_secondary_container: Color,
    pub tertiary: Color,
    pub on_tertiary: Color,
    pub surface: Color,
    pub on_surface: Color,
    pub surface_variant: Color,
    pub on_surface_variant: Color,
    pub surface_container: Color,
    /// M3 五档容器色（Flutter `surface_container{Lowest,Low,Base,High,Highest}`）。
    /// `surface_container` = 基准档；卡片/浮层按 elevation 取对应档，不再互相近似。
    pub surface_container_lowest: Color,
    pub surface_container_low: Color,
    pub surface_container_high: Color,
    pub surface_container_highest: Color,
    /// 表面极值两档（导航栏底 / 顶部高亮）。
    pub surface_dim: Color,
    pub surface_bright: Color,
    /// 反色三件套（Snackbar / Tooltip 用 `inverse_surface`，其动作文字用 `inverse_primary`）。
    pub inverse_surface: Color,
    pub inverse_on_surface: Color,
    pub inverse_primary: Color,
    pub tertiary_container: Color,
    pub on_tertiary_container: Color,
    /// 阴影色（M3 `elevation_overlay` 的着色基准）。
    pub shadow: Color,
    pub background: Color,
    pub outline: Color,
    pub outline_variant: Color,
    pub error: Color,
    pub on_error: Color,
    pub error_container: Color,
    pub on_error_container: Color,
    pub scrim: Color,
}

impl ColorScheme {
    pub fn light() -> Self {
        Self {
            primary: Color::hex(0x6750A4),
            on_primary: Color::WHITE,
            primary_container: Color::hex(0xEADDFF),
            on_primary_container: Color::hex(0x21005D),
            secondary: Color::hex(0x625B71),
            on_secondary: Color::WHITE,
            secondary_container: Color::hex(0xE8DEF8),
            on_secondary_container: Color::hex(0x1D192B),
            tertiary: Color::hex(0x7D5260),
            on_tertiary: Color::WHITE,
            surface: Color::hex(0xFEFBFF),
            on_surface: Color::hex(0x1C1B1F),
            surface_variant: Color::hex(0xE7E0EC),
            on_surface_variant: Color::hex(0x49454F),
            surface_container: Color::hex(0xF3EDF7),
            surface_container_lowest: Color::hex(0xFFFFFF),
            surface_container_low: Color::hex(0xF7F2FA),
            surface_container_high: Color::hex(0xECE6F0),
            surface_container_highest: Color::hex(0xE6E0E9),
            surface_dim: Color::hex(0xDED8E1),
            surface_bright: Color::hex(0xF8F5F9),
            inverse_surface: Color::hex(0x322F35),
            inverse_on_surface: Color::hex(0xF4EFF4),
            inverse_primary: Color::hex(0xD0BCFF),
            tertiary_container: Color::hex(0xFFD8E4),
            on_tertiary_container: Color::hex(0x31111D),
            shadow: Color::hex(0x000000),
            background: Color::hex(0xFEFBFF),
            outline: Color::hex(0x79747E),
            outline_variant: Color::hex(0xCAC4D0),
            error: Color::hex(0xB3261E),
            on_error: Color::WHITE,
            error_container: Color::hex(0xF9DEDC),
            on_error_container: Color::hex(0x410E0B),
            scrim: Color::rgba(0.0, 0.0, 0.0, 0.32),
        }
    }
    pub fn dark() -> Self {
        Self {
            primary: Color::hex(0xD0BCFF),
            on_primary: Color::hex(0x381E72),
            primary_container: Color::hex(0x4F378B),
            on_primary_container: Color::hex(0xEADDFF),
            secondary: Color::hex(0xCCC2DC),
            on_secondary: Color::hex(0x332D41),
            secondary_container: Color::hex(0x4A4458),
            on_secondary_container: Color::hex(0xE8DEF8),
            tertiary: Color::hex(0xEFB8C8),
            on_tertiary: Color::hex(0x492532),
            surface: Color::hex(0x1C1B1F),
            on_surface: Color::hex(0xE6E1E5),
            surface_variant: Color::hex(0x49454F),
            on_surface_variant: Color::hex(0xCAC4D0),
            surface_container: Color::hex(0x211F26),
            surface_container_lowest: Color::hex(0x0F0D13),
            surface_container_low: Color::hex(0x1D1B20),
            surface_container_high: Color::hex(0x2B2930),
            surface_container_highest: Color::hex(0x36343B),
            surface_dim: Color::hex(0x141218),
            surface_bright: Color::hex(0x3D3A41),
            inverse_surface: Color::hex(0xE6E1E5),
            inverse_on_surface: Color::hex(0x322F35),
            inverse_primary: Color::hex(0x6750A4),
            tertiary_container: Color::hex(0x633B48),
            on_tertiary_container: Color::hex(0xFFD8E4),
            shadow: Color::hex(0x000000),
            background: Color::hex(0x1C1B1F),
            outline: Color::hex(0x938F99),
            outline_variant: Color::hex(0x49454F),
            error: Color::hex(0xF2B8B5),
            on_error: Color::hex(0x601410),
            error_container: Color::hex(0x8C1D18),
            on_error_container: Color::hex(0xF9DEDC),
            // M3 的 barrier  scrim 统一 32% 黑（不随主题加深，否则暗色下内容几乎不可见）。
            scrim: Color::rgba(0.0, 0.0, 0.0, 0.32),
        }
    }
}

impl ColorScheme {
    /// 暗色主题判定（按 Surface 亮度，玻璃材质据此取高光方向）。
    pub fn is_dark(&self) -> bool {
        (self.surface.r + self.surface.g + self.surface.b) < 1.5
    }

    /// 从种子色生成完整 M3 色板（品牌色替换 + 中性面带极轻色调）。
    ///
    /// 不是完整的 HCT 色调映射（不引入算法依赖），但保持 M3 的层级关系：
    /// 容器色 = 种子色与白/黑按固定比例混合，表面色只吃 3–5% 色调，
    /// 保证任何种子色都不会破坏正文对比度。
    pub fn from_seed(seed: Color, dark: bool) -> Self {
        let base = if dark { Self::dark() } else { Self::light() };
        let white = Color::WHITE;
        let black = Color::BLACK;
        let desat = |c: Color, amount: f32| c.mix(Color::rgb(c.luminance(), c.luminance(), c.luminance()), amount);
        let hue_turn = |c: Color| Color::rgb(c.g, c.b, c.r);

        let (primary, on_primary, primary_container, on_primary_container) = if dark {
            (
                seed.mix(white, 0.62),
                seed.mix(black, 0.72),
                seed.mix(black, 0.48),
                seed.mix(white, 0.84),
            )
        } else {
            (
                seed,
                if seed.luminance() > 0.62 { black } else { white },
                seed.mix(white, 0.82),
                seed.mix(black, 0.60),
            )
        };
        let secondary = desat(seed, 0.62).mix(if dark { white } else { black }, if dark { 0.42 } else { 0.12 });
        let secondary_container = if dark {
            seed.mix(black, 0.52)
        } else {
            seed.mix(white, 0.86)
        };
        let tertiary = hue_turn(seed).mix(seed, 0.35).mix(base.tertiary, 0.22);
        let tertiary = if dark { tertiary.mix(white, 0.45) } else { tertiary.mix(black, 0.18) };
        let tertiary_container = if dark {
            tertiary.mix(black, 0.52)
        } else {
            tertiary.mix(white, 0.84)
        };
        let tint = |c: Color, amount: f32| c.mix(seed, amount);

        Self {
            primary,
            on_primary,
            primary_container,
            on_primary_container,
            secondary,
            on_secondary: if dark { seed.mix(black, 0.72) } else { white },
            secondary_container,
            on_secondary_container: if dark { seed.mix(white, 0.82) } else { seed.mix(black, 0.55) },
            tertiary,
            on_tertiary: if dark { black.mix(seed, 0.2) } else { white },
            tertiary_container,
            on_tertiary_container: if dark { tertiary.mix(white, 0.8) } else { tertiary.mix(black, 0.55) },
            surface: tint(base.surface, if dark { 0.04 } else { 0.02 }),
            surface_container_lowest: tint(base.surface_container_lowest, if dark { 0.04 } else { 0.01 }),
            surface_container_low: tint(base.surface_container_low, if dark { 0.05 } else { 0.025 }),
            surface_container: tint(base.surface_container, if dark { 0.06 } else { 0.03 }),
            surface_container_high: tint(base.surface_container_high, if dark { 0.07 } else { 0.035 }),
            surface_container_highest: tint(base.surface_container_highest, if dark { 0.08 } else { 0.04 }),
            surface_dim: tint(base.surface_dim, 0.04),
            surface_bright: tint(base.surface_bright, 0.02),
            surface_variant: tint(base.surface_variant, if dark { 0.10 } else { 0.07 }),
            outline: tint(base.outline, 0.10),
            outline_variant: tint(base.outline_variant, 0.08),
            background: tint(base.background, if dark { 0.04 } else { 0.02 }),
            ..base
        }
    }
}

/// 渲染/布局层取当前配色；`material` feature 关闭时退回固定亮色方案。
#[cfg(feature = "material")]
pub(crate) fn current_colors_for_render() -> ColorScheme {
    crate::material::current_colors_global()
}

#[cfg(not(feature = "material"))]
pub(crate) fn current_colors_for_render() -> ColorScheme {
    ColorScheme::light()
}
