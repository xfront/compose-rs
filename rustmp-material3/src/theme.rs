//! Material3 主题系统：ColorScheme / Typography / Shapes / MaterialTheme。
//!
//! 数据层按 KMP tokens 的 baseline 值移植；字体族、字重与字距受 `DrawCmd::Text`
//! 限制只能保留为样式数据，实际绘制时只使用字号与颜色。

use rustmp_runtime::prelude::*;

/// RGBA 颜色，直接复用 runtime 的颜色别名。
pub use rustmp_runtime::runtime::Color;

fn rgb(value: u32) -> Color {
    rgba(value, 1.0)
}

fn rgba(value: u32, alpha: f32) -> Color {
    [
        ((value >> 16) & 0xff) as f32 / 255.0,
        ((value >> 8) & 0xff) as f32 / 255.0,
        (value & 0xff) as f32 / 255.0,
        alpha,
    ]
}

fn alpha(color: Color, value: f32) -> Color {
    [color[0], color[1], color[2], value]
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn luminance(color: Color) -> f32 {
    0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2]
}

/// 对齐 `ColorScheme.kt` 的 48 个色彩角色。
#[derive(Clone, Debug, PartialEq)]
pub struct ColorScheme {
    pub primary: Color,
    pub onPrimary: Color,
    pub primaryContainer: Color,
    pub onPrimaryContainer: Color,
    pub inversePrimary: Color,
    pub secondary: Color,
    pub onSecondary: Color,
    pub secondaryContainer: Color,
    pub onSecondaryContainer: Color,
    pub tertiary: Color,
    pub onTertiary: Color,
    pub tertiaryContainer: Color,
    pub onTertiaryContainer: Color,
    pub background: Color,
    pub onBackground: Color,
    pub surface: Color,
    pub onSurface: Color,
    pub surfaceVariant: Color,
    pub onSurfaceVariant: Color,
    pub surfaceTint: Color,
    pub inverseSurface: Color,
    pub inverseOnSurface: Color,
    pub error: Color,
    pub onError: Color,
    pub errorContainer: Color,
    pub onErrorContainer: Color,
    pub outline: Color,
    pub outlineVariant: Color,
    pub scrim: Color,
    pub surfaceBright: Color,
    pub surfaceDim: Color,
    pub surfaceContainer: Color,
    pub surfaceContainerHigh: Color,
    pub surfaceContainerHighest: Color,
    pub surfaceContainerLow: Color,
    pub surfaceContainerLowest: Color,
    pub primaryFixed: Color,
    pub primaryFixedDim: Color,
    pub onPrimaryFixed: Color,
    pub onPrimaryFixedVariant: Color,
    pub secondaryFixed: Color,
    pub secondaryFixedDim: Color,
    pub onSecondaryFixed: Color,
    pub onSecondaryFixedVariant: Color,
    pub tertiaryFixed: Color,
    pub tertiaryFixedDim: Color,
    pub onTertiaryFixed: Color,
    pub onTertiaryFixedVariant: Color,
}

impl Default for ColorScheme {
    fn default() -> Self {
        lightColorScheme()
    }
}

impl ColorScheme {
    /// 对齐 `ColorScheme.contentColorFor`：找到背景角色的前景色。
    pub fn contentColorFor(&self, background: Color) -> Option<Color> {
        let pairs = [
            (self.primary, self.onPrimary),
            (self.secondary, self.onSecondary),
            (self.tertiary, self.onTertiary),
            (self.background, self.onBackground),
            (self.error, self.onError),
            (self.primaryContainer, self.onPrimaryContainer),
            (self.secondaryContainer, self.onSecondaryContainer),
            (self.tertiaryContainer, self.onTertiaryContainer),
            (self.errorContainer, self.onErrorContainer),
            (self.inverseSurface, self.inverseOnSurface),
            (self.surface, self.onSurface),
            (self.surfaceVariant, self.onSurfaceVariant),
            (self.surfaceBright, self.onSurface),
            (self.surfaceContainer, self.onSurface),
            (self.surfaceContainerHigh, self.onSurface),
            (self.surfaceContainerHighest, self.onSurface),
            (self.surfaceContainerLow, self.onSurface),
            (self.surfaceContainerLowest, self.onSurface),
            (self.surfaceDim, self.onSurface),
            (self.primaryFixed, self.onPrimaryFixed),
            (self.primaryFixedDim, self.onPrimaryFixed),
            (self.secondaryFixed, self.onSecondaryFixed),
            (self.secondaryFixedDim, self.onSecondaryFixed),
            (self.tertiaryFixed, self.onTertiaryFixed),
            (self.tertiaryFixedDim, self.onTertiaryFixed),
        ];
        pairs
            .into_iter()
            .find_map(|(candidate, content)| (candidate == background).then_some(content))
    }

    /// 对齐 `surfaceColorAtElevation`：用 surfaceTint 叠加近似 tonal elevation。
    pub fn surfaceColorAtElevation(&self, elevation: f32) -> Color {
        let weight = (elevation / (elevation + 16.0)).clamp(0.0, 1.0);
        let base = self.surface;
        let tint = self.surfaceTint;
        [
            base[0] * (1.0 - weight) + tint[0] * weight,
            base[1] * (1.0 - weight) + tint[1] * weight,
            base[2] * (1.0 - weight) + tint[2] * weight,
            1.0,
        ]
    }

    /// 按 surface 亮度判断明暗，玻璃材质据此选择高光方向。
    pub fn isDark(&self) -> bool {
        self.surface[0] + self.surface[1] + self.surface[2] < 1.5
    }

    /// 从种子色派生完整色板（对齐 compose-rs `ColorScheme::from_seed`）。
    pub fn fromSeed(seed: Color, dark: bool) -> Self {
        let base = if dark { darkColorScheme() } else { lightColorScheme() };
        let white = rgb(0xffffff);
        let black = rgb(0x000000);
        let gray = rgb((luminance(seed) * 255.0) as u32);
        let desat = |color: Color, amount: f32| mix(color, gray, amount);
        let hueTurn = |color: Color| [color[1], color[2], color[0], color[3]];
        let tint = |color: Color, amount: f32| mix(color, seed, amount);

        let (primary, onPrimary, primaryContainer, onPrimaryContainer) = if dark {
            (
                mix(seed, white, 0.62),
                mix(seed, black, 0.72),
                mix(seed, black, 0.48),
                mix(seed, white, 0.84),
            )
        } else {
            (
                seed,
                if luminance(seed) > 0.62 { black } else { white },
                mix(seed, white, 0.82),
                mix(seed, black, 0.60),
            )
        };
        let secondary = mix(
            desat(seed, 0.62),
            if dark { white } else { black },
            if dark { 0.42 } else { 0.12 },
        );
        let secondaryContainer = if dark { mix(seed, black, 0.52) } else { mix(seed, white, 0.86) };
        let mut tertiary = mix(hueTurn(seed), seed, 0.35);
        tertiary = mix(tertiary, base.tertiary, 0.22);
        tertiary = if dark { mix(tertiary, white, 0.45) } else { mix(tertiary, black, 0.18) };
        let tertiaryContainer = if dark { mix(tertiary, black, 0.52) } else { mix(tertiary, white, 0.84) };

        Self {
            primary,
            onPrimary,
            primaryContainer,
            onPrimaryContainer,
            secondary,
            onSecondary: if dark { mix(seed, black, 0.72) } else { white },
            secondaryContainer,
            onSecondaryContainer: if dark { mix(seed, white, 0.82) } else { mix(seed, black, 0.55) },
            tertiary,
            onTertiary: if dark { mix(black, seed, 0.2) } else { white },
            tertiaryContainer,
            onTertiaryContainer: if dark { mix(tertiary, white, 0.8) } else { mix(tertiary, black, 0.55) },
            surface: tint(base.surface, if dark { 0.04 } else { 0.02 }),
            surfaceContainerLowest: tint(base.surfaceContainerLowest, if dark { 0.04 } else { 0.01 }),
            surfaceContainerLow: tint(base.surfaceContainerLow, if dark { 0.05 } else { 0.025 }),
            surfaceContainer: tint(base.surfaceContainer, if dark { 0.06 } else { 0.03 }),
            surfaceContainerHigh: tint(base.surfaceContainerHigh, if dark { 0.07 } else { 0.035 }),
            surfaceContainerHighest: tint(base.surfaceContainerHighest, if dark { 0.08 } else { 0.04 }),
            surfaceDim: tint(base.surfaceDim, 0.04),
            surfaceBright: tint(base.surfaceBright, 0.02),
            surfaceVariant: tint(base.surfaceVariant, if dark { 0.10 } else { 0.07 }),
            background: tint(base.background, if dark { 0.04 } else { 0.02 }),
            outline: tint(base.outline, 0.10),
            outlineVariant: tint(base.outlineVariant, 0.08),
            surfaceTint: primary,
            ..base
        }
    }
}

/// 命名预设色板（对齐 compose-rs `ThemePreset` / `THEME_PRESETS`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemePreset {
    pub name: &'static str,
    pub seed: u32,
}

pub const THEME_PRESETS: [ThemePreset; 5] = [
    ThemePreset { name: "Violet", seed: 0x6750a4 },
    ThemePreset { name: "Ocean", seed: 0x00639b },
    ThemePreset { name: "Forest", seed: 0x3e6837 },
    ThemePreset { name: "Amber", seed: 0x8b5000 },
    ThemePreset { name: "Rose", seed: 0x9a4058 },
];

/// `index == 0` 保留 M3 baseline，其余按种子派生。
pub fn schemeForPreset(index: usize, dark: bool) -> ColorScheme {
    let preset = THEME_PRESETS[index.min(THEME_PRESETS.len() - 1)];
    if index == 0 {
        if dark { darkColorScheme() } else { lightColorScheme() }
    } else {
        ColorScheme::fromSeed(rgb(preset.seed), dark)
    }
}

/// 液态玻璃材质规格（对齐 compose-rs `GlassSpec`）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassSpec {
    pub enabled: bool,
    pub blur: f32,
    pub tint: Color,
    pub highlight: Color,
    pub outline: Color,
    pub line: f32,
    pub radius: f32,
}

impl GlassSpec {
    pub fn off() -> Self {
        Self {
            enabled: false,
            blur: 0.0,
            tint: [0.0, 0.0, 0.0, 0.0],
            highlight: [1.0, 1.0, 1.0, 0.0],
            outline: [1.0, 1.0, 1.0, 0.0],
            line: 1.0,
            radius: 12.0,
        }
    }

    pub fn withRadius(self, radius: f32) -> Self {
        Self { radius, ..self }
    }

    pub fn withBlur(self, blur: f32) -> Self {
        Self { blur, ..self }
    }
}

/// 对齐 `lightColorScheme()` 的 baseline token 值。
pub fn lightColorScheme() -> ColorScheme {
    let primary = rgb(0x6750A4);
    ColorScheme {
        primary,
        onPrimary: rgb(0xFFFFFF),
        primaryContainer: rgb(0xEADDFF),
        onPrimaryContainer: rgb(0x21005D),
        inversePrimary: rgb(0xD0BCFF),
        secondary: rgb(0x625B71),
        onSecondary: rgb(0xFFFFFF),
        secondaryContainer: rgb(0xE8DEF8),
        onSecondaryContainer: rgb(0x1D192B),
        tertiary: rgb(0x7D5260),
        onTertiary: rgb(0xFFFFFF),
        tertiaryContainer: rgb(0xFFD8E4),
        onTertiaryContainer: rgb(0x31111D),
        background: rgb(0xFEF7FF),
        onBackground: rgb(0x1D1B20),
        surface: rgb(0xFEF7FF),
        onSurface: rgb(0x1D1B20),
        surfaceVariant: rgb(0xE7E0EC),
        onSurfaceVariant: rgb(0x49454F),
        surfaceTint: primary,
        inverseSurface: rgb(0x322F35),
        inverseOnSurface: rgb(0xF5EFF7),
        error: rgb(0xB3261E),
        onError: rgb(0xFFFFFF),
        errorContainer: rgb(0xF9DEDC),
        onErrorContainer: rgb(0x410E0B),
        outline: rgb(0x79747E),
        outlineVariant: rgb(0xCAC4D0),
        scrim: rgb(0x000000),
        surfaceBright: rgb(0xFEF7FF),
        surfaceDim: rgb(0xDED8E1),
        surfaceContainer: rgb(0xF3EDF7),
        surfaceContainerHigh: rgb(0xECE6F0),
        surfaceContainerHighest: rgb(0xE6E0E9),
        surfaceContainerLow: rgb(0xF7F2FA),
        surfaceContainerLowest: rgb(0xFFFFFF),
        primaryFixed: rgb(0xEADDFF),
        primaryFixedDim: rgb(0xD0BCFF),
        onPrimaryFixed: rgb(0x21005D),
        onPrimaryFixedVariant: rgb(0x4F378B),
        secondaryFixed: rgb(0xE8DEF8),
        secondaryFixedDim: rgb(0xCCC2DC),
        onSecondaryFixed: rgb(0x1D192B),
        onSecondaryFixedVariant: rgb(0x4A4458),
        tertiaryFixed: rgb(0xFFD8E4),
        tertiaryFixedDim: rgb(0xEFB8C8),
        onTertiaryFixed: rgb(0x31111D),
        onTertiaryFixedVariant: rgb(0x633B48),
    }
}

/// 对齐 `darkColorScheme()` 的 baseline token 值。
///
/// 相比 M3 默认暗色板整体抬亮 surface 系列：桌面停靠式 UI 的层级多、面积大，
/// 近黑（0x141218）会让相邻容器几乎无差别且文字发闷。这里把 surface / container
/// 抬到可辨识的中暗灰，onSurface 系列同步提亮，outline 提高以恢复边界可读性。
pub fn darkColorScheme() -> ColorScheme {
    let primary = rgb(0xD0BCFF);
    ColorScheme {
        primary,
        onPrimary: rgb(0x381E72),
        primaryContainer: rgb(0x4F378B),
        onPrimaryContainer: rgb(0xEADDFF),
        inversePrimary: rgb(0x6750A4),
        secondary: rgb(0xCCC2DC),
        onSecondary: rgb(0x332D41),
        secondaryContainer: rgb(0x4A4458),
        onSecondaryContainer: rgb(0xE8DEF8),
        tertiary: rgb(0xEFB8C8),
        onTertiary: rgb(0x492532),
        tertiaryContainer: rgb(0x633B48),
        onTertiaryContainer: rgb(0xFFD8E4),
        background: rgb(0x1E1D22),
        onBackground: rgb(0xF5F0F8),
        surface: rgb(0x212026),
        onSurface: rgb(0xF5F0F8),
        surfaceVariant: rgb(0x55515C),
        onSurfaceVariant: rgb(0xDCD6E3),
        surfaceTint: primary,
        inverseSurface: rgb(0xE6E0E9),
        inverseOnSurface: rgb(0x322F35),
        error: rgb(0xF2B8B5),
        onError: rgb(0x601410),
        errorContainer: rgb(0x8C1D18),
        onErrorContainer: rgb(0xF9DEDC),
        outline: rgb(0xA8A3AE),
        outlineVariant: rgb(0x5E5A66),
        scrim: rgb(0x000000),
        surfaceBright: rgb(0x48454F),
        surfaceDim: rgb(0x1A191E),
        surfaceContainer: rgb(0x2E2C34),
        surfaceContainerHigh: rgb(0x39363F),
        surfaceContainerHighest: rgb(0x45424B),
        surfaceContainerLow: rgb(0x27252C),
        surfaceContainerLowest: rgb(0x1B1A1F),
        primaryFixed: rgb(0xEADDFF),
        primaryFixedDim: rgb(0xD0BCFF),
        onPrimaryFixed: rgb(0x21005D),
        onPrimaryFixedVariant: rgb(0x4F378B),
        secondaryFixed: rgb(0xE8DEF8),
        secondaryFixedDim: rgb(0xCCC2DC),
        onSecondaryFixed: rgb(0x1D192B),
        onSecondaryFixedVariant: rgb(0x4A4458),
        tertiaryFixed: rgb(0xFFD8E4),
        tertiaryFixedDim: rgb(0xEFB8C8),
        onTertiaryFixed: rgb(0x31111D),
        onTertiaryFixedVariant: rgb(0x633B48),
    }
}

/// 对齐 `FontWeight`，保留数值以便未来接入真实字体。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontWeight {
    Thin,
    Light,
    Normal,
    Medium,
    SemiBold,
    Bold,
    Black,
}

impl FontWeight {
    pub fn value(self) -> u32 {
        match self {
            Self::Thin => 100,
            Self::Light => 300,
            Self::Normal => 400,
            Self::Medium => 500,
            Self::SemiBold => 600,
            Self::Bold => 700,
            Self::Black => 900,
        }
    }
}

/// 对齐 `TextStyle` 中可移植的排版字段。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub fontSize: f32,
    pub lineHeight: f32,
    pub letterSpacing: f32,
    pub fontWeight: FontWeight,
    pub color: Option<Color>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            fontSize: 14.0,
            lineHeight: 20.0,
            letterSpacing: 0.0,
            fontWeight: FontWeight::Normal,
            color: None,
        }
    }
}

impl TextStyle {
    pub fn new(fontSize: f32, lineHeight: f32) -> Self {
        Self {
            fontSize,
            lineHeight,
            ..Self::default()
        }
    }

    pub fn withWeight(mut self, fontWeight: FontWeight) -> Self {
        self.fontWeight = fontWeight;
        self
    }

    pub fn withColor(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    pub fn withLetterSpacing(mut self, letterSpacing: f32) -> Self {
        self.letterSpacing = letterSpacing;
        self
    }

    /// 按 `LocalContentColor` 解析未显式指定的颜色。
    pub fn resolvedColor(self, fallback: Color) -> Color {
        self.color.unwrap_or(fallback)
    }
}

fn style(size: f32, line_height: f32, weight: FontWeight) -> TextStyle {
    TextStyle::new(size, line_height).withWeight(weight)
}

/// 对齐 `Typography` 的 15 个基础样式与 15 个 emphasized 样式。
#[derive(Clone, Debug, PartialEq)]
pub struct Typography {
    pub displayLarge: TextStyle,
    pub displayMedium: TextStyle,
    pub displaySmall: TextStyle,
    pub headlineLarge: TextStyle,
    pub headlineMedium: TextStyle,
    pub headlineSmall: TextStyle,
    pub titleLarge: TextStyle,
    pub titleMedium: TextStyle,
    pub titleSmall: TextStyle,
    pub bodyLarge: TextStyle,
    pub bodyMedium: TextStyle,
    pub bodySmall: TextStyle,
    pub labelLarge: TextStyle,
    pub labelMedium: TextStyle,
    pub labelSmall: TextStyle,
    pub displayLargeEmphasized: TextStyle,
    pub displayMediumEmphasized: TextStyle,
    pub displaySmallEmphasized: TextStyle,
    pub headlineLargeEmphasized: TextStyle,
    pub headlineMediumEmphasized: TextStyle,
    pub headlineSmallEmphasized: TextStyle,
    pub titleLargeEmphasized: TextStyle,
    pub titleMediumEmphasized: TextStyle,
    pub titleSmallEmphasized: TextStyle,
    pub bodyLargeEmphasized: TextStyle,
    pub bodyMediumEmphasized: TextStyle,
    pub bodySmallEmphasized: TextStyle,
    pub labelLargeEmphasized: TextStyle,
    pub labelMediumEmphasized: TextStyle,
    pub labelSmallEmphasized: TextStyle,
}

impl Default for Typography {
    fn default() -> Self {
        Self {
            displayLarge: style(57.0, 64.0, FontWeight::Normal),
            displayMedium: style(45.0, 52.0, FontWeight::Normal),
            displaySmall: style(36.0, 44.0, FontWeight::Normal),
            headlineLarge: style(32.0, 40.0, FontWeight::Normal),
            headlineMedium: style(28.0, 36.0, FontWeight::Normal),
            headlineSmall: style(24.0, 32.0, FontWeight::Normal),
            titleLarge: style(22.0, 28.0, FontWeight::Normal),
            titleMedium: style(16.0, 24.0, FontWeight::Medium),
            titleSmall: style(14.0, 20.0, FontWeight::Medium),
            bodyLarge: style(16.0, 24.0, FontWeight::Normal),
            bodyMedium: style(14.0, 20.0, FontWeight::Normal),
            bodySmall: style(12.0, 16.0, FontWeight::Normal),
            labelLarge: style(14.0, 20.0, FontWeight::Medium),
            labelMedium: style(12.0, 16.0, FontWeight::Medium),
            labelSmall: style(11.0, 16.0, FontWeight::Medium),
            displayLargeEmphasized: style(57.0, 64.0, FontWeight::Bold),
            displayMediumEmphasized: style(45.0, 52.0, FontWeight::Bold),
            displaySmallEmphasized: style(36.0, 44.0, FontWeight::Bold),
            headlineLargeEmphasized: style(32.0, 40.0, FontWeight::Bold),
            headlineMediumEmphasized: style(28.0, 36.0, FontWeight::Bold),
            headlineSmallEmphasized: style(24.0, 32.0, FontWeight::Bold),
            titleLargeEmphasized: style(22.0, 28.0, FontWeight::Bold),
            titleMediumEmphasized: style(16.0, 24.0, FontWeight::Bold),
            titleSmallEmphasized: style(14.0, 20.0, FontWeight::Bold),
            bodyLargeEmphasized: style(16.0, 24.0, FontWeight::Bold),
            bodyMediumEmphasized: style(14.0, 20.0, FontWeight::Bold),
            bodySmallEmphasized: style(12.0, 16.0, FontWeight::Bold),
            labelLargeEmphasized: style(14.0, 20.0, FontWeight::Bold),
            labelMediumEmphasized: style(12.0, 16.0, FontWeight::Bold),
            labelSmallEmphasized: style(11.0, 16.0, FontWeight::Bold),
        }
    }
}

/// Material3 shape token，对齐 `ShapeDefaults` 与 `ShapeTokens`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MaterialShape {
    None,
    ExtraSmall,
    Small,
    Medium,
    Large,
    ExtraLarge,
    Full,
    Rounded(f32),
    Top(f32),
}

impl MaterialShape {
    /// 计算可直接传给 `DrawCmd::RRect` 的半径。
    pub fn radius(self, width: f32, height: f32) -> f32 {
        match self {
            Self::None => 0.0,
            Self::ExtraSmall => 4.0,
            Self::Small => 8.0,
            Self::Medium => 12.0,
            Self::Large => 16.0,
            Self::ExtraLarge => 28.0,
            Self::Full => width.min(height) / 2.0,
            Self::Rounded(value) | Self::Top(value) => value,
        }
    }
}

/// 对齐 `Shapes` 的默认 shape scale。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shapes {
    pub extraSmall: MaterialShape,
    pub small: MaterialShape,
    pub medium: MaterialShape,
    pub large: MaterialShape,
    pub extraLarge: MaterialShape,
    pub full: MaterialShape,
}

impl Default for Shapes {
    fn default() -> Self {
        Self {
            extraSmall: MaterialShape::ExtraSmall,
            small: MaterialShape::Small,
            medium: MaterialShape::Medium,
            large: MaterialShape::Large,
            extraLarge: MaterialShape::ExtraLarge,
            full: MaterialShape::Full,
        }
    }
}

#[derive(Clone, Copy)]
struct ThemeLocals {
    colorScheme: CompositionLocal<ColorScheme>,
    typography: CompositionLocal<Typography>,
    shapes: CompositionLocal<Shapes>,
    contentColor: CompositionLocal<Color>,
    textStyle: CompositionLocal<TextStyle>,
}

impl Default for ThemeLocals {
    fn default() -> Self {
        Self {
            colorScheme: compositionLocalOf(lightColorScheme()),
            typography: compositionLocalOf(Typography::default()),
            shapes: compositionLocalOf(Shapes::default()),
            contentColor: compositionLocalOf(lightColorScheme().onSurface),
            textStyle: compositionLocalOf(TextStyle::default()),
        }
    }
}

fn locals() -> ThemeLocals {
    *extension::<ThemeLocals>().borrow()
}

pub fn localColorScheme() -> CompositionLocal<ColorScheme> {
    locals().colorScheme
}

pub fn localTypography() -> CompositionLocal<Typography> {
    locals().typography
}

pub fn localShapes() -> CompositionLocal<Shapes> {
    locals().shapes
}

pub fn localContentColor() -> CompositionLocal<Color> {
    locals().contentColor
}

pub fn localTextStyle() -> CompositionLocal<TextStyle> {
    locals().textStyle
}

pub fn currentColorScheme() -> ColorScheme {
    currentLocal(localColorScheme())
}

pub fn currentTypography() -> Typography {
    currentLocal(localTypography())
}

pub fn currentShapes() -> Shapes {
    currentLocal(localShapes())
}

pub fn currentContentColor() -> Color {
    currentLocal(localContentColor())
}

pub fn currentTextStyle() -> TextStyle {
    currentLocal(localTextStyle())
}

/// 对齐 `MaterialTheme.colorScheme.contentColorFor` 与顶层 `contentColorFor`。
pub fn contentColorFor(background: Color) -> Color {
    currentColorScheme()
        .contentColorFor(background)
        .unwrap_or_else(currentContentColor)
}

/// 提供完整主题；KMP 的多重载在 Rust 中拆为 `MaterialTheme` + `LightMaterialTheme`/`DarkMaterialTheme`。
#[allow(non_snake_case)]
#[composable]
pub fn MaterialTheme(
    colorScheme: ColorScheme,
    typography: Typography,
    shapes: Shapes,
    content: impl FnOnce(),
) {
    let contentColor = colorScheme.contentColorFor(colorScheme.surface).unwrap_or(colorScheme.onSurface);
    let bodyMedium = typography.bodyMedium;
    CompositionLocalProvider(localColorScheme(), colorScheme, move || {
        CompositionLocalProvider(localTypography(), typography, move || {
            CompositionLocalProvider(localShapes(), shapes, move || {
                CompositionLocalProvider(localContentColor(), contentColor, move || {
                    CompositionLocalProvider(localTextStyle(), bodyMedium, content);
                });
            });
        });
    });
}

#[allow(non_snake_case)]
#[composable]
pub fn LightMaterialTheme(content: impl FnOnce()) {
    let scheme = lightColorScheme();
    MaterialTheme(scheme, Typography::default(), Shapes::default(), content);
}

#[allow(non_snake_case)]
#[composable]
pub fn DarkMaterialTheme(content: impl FnOnce()) {
    let scheme = darkColorScheme();
    MaterialTheme(scheme, Typography::default(), Shapes::default(), content);
}

/// 对齐 `ProvideContentColorTextStyle`：同时提供前景色与文本样式。
#[allow(non_snake_case)]
#[composable]
pub fn ProvideContentColorTextStyle(
    contentColor: Color,
    textStyle: TextStyle,
    content: impl FnOnce(),
) {
    CompositionLocalProvider(localContentColor(), contentColor, move || {
        CompositionLocalProvider(localTextStyle(), textStyle, content);
    });
}

/// 带透明度的颜色，供状态层与禁用态复用。
pub fn withAlpha(color: Color, value: f32) -> Color {
    alpha(color, value)
}

/// 液态玻璃全局状态；组合内读取会登记依赖。
pub fn liquidGlassState() -> MutableState<bool> {
    rustmp_runtime::runtime::liquidGlassState()
}

/// 切换液态玻璃，返回切换后的状态。
pub fn toggleLiquidGlass() -> bool {
    rustmp_runtime::runtime::toggleLiquidGlass()
}

/// 直接设置液态玻璃开关。
pub fn setLiquidGlass(on: bool) {
    rustmp_runtime::runtime::setLiquidGlass(on);
}

/// 不登记依赖地读取液态玻璃开关。
pub fn liquidGlassEnabled() -> bool {
    rustmp_runtime::runtime::liquidGlassEnabled()
}

/// 由当前主题 + 开关解析玻璃材质；关闭时返回 `enabled = false`。
///
/// 显式走此函数的控件（按钮 / Card / Surface 等）使用主题精确材质；其余直接发
/// `Rect` / `RRect` 的控件（停靠层 / Ribbon / 图表 / 外壳）由 `Composer::draw`
/// 的全局策略随同一个开关升级，做到一键覆盖所有控件。
pub fn glassSpec() -> GlassSpec {
    glassSpecFor([0.0; 4])
}

/// 按容器色解析玻璃材质：实心容器沿用自身色作为 tint，保住 `onPrimary` /
/// `inverseOnSurface` 等浅色前景的对比度，避免浅色主题下「白底白字」。
/// 透明容器（描边 / 文字按钮 / 外壳）仍走主题玻璃材质。
/// 对齐 `Composer::draw` 的全局 `glassify` 明暗分支策略。
pub fn glassSpecFor(container: Color) -> GlassSpec {
    if !liquidGlassState().get() {
        return GlassSpec::off();
    }
    let scheme = currentColorScheme();
    let themeDark = scheme.isDark();
    if container[3] <= 0.85 {
        let base = if themeDark { scheme.surfaceContainer } else { rgb(0xFFFFFF) };
        return GlassSpec {
            enabled: true,
            blur: 16.0,
            tint: [base[0], base[1], base[2], if themeDark { 0.86 } else { 0.34 }],
            highlight: if themeDark { [1.0, 1.0, 1.0, 0.16] } else { [1.0, 1.0, 1.0, 0.90] },
            outline: if themeDark { [1.0, 1.0, 1.0, 0.14] } else { [1.0, 1.0, 1.0, 0.75] },
            line: 1.2,
            radius: 18.0,
        };
    }
    let luminance = 0.2126 * container[0] + 0.7152 * container[1] + 0.0722 * container[2];
    let containerDark = luminance < 0.5;
    // 深色容器用高不透明深色玻璃；暗色主题下的浅色容器（如 primary→onPrimary）也需高不透明，
    // 否则半透明浅色透出暗底会变暗、压住深色前景。浅色主题下的浅色容器保持通透。
    let alpha = if containerDark { 0.85 } else if themeDark { 0.86 } else { 0.34 };
    let high = if containerDark || themeDark { 0.16 } else { 0.90 };
    let border = if containerDark || themeDark { 0.14 } else { 0.75 };
    GlassSpec {
        enabled: true,
        blur: 16.0,
        tint: [container[0], container[1], container[2], alpha],
        highlight: [1.0, 1.0, 1.0, high],
        outline: [1.0, 1.0, 1.0, border],
        line: 1.2,
        radius: 18.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn baseline_tokens_match_kmp_palette() {
        let light = lightColorScheme();
        assert_eq!(light.primary, rgb(0x6750A4));
        assert_eq!(light.onPrimary, rgb(0xFFFFFF));
        assert_eq!(light.primaryContainer, rgb(0xEADDFF));
        assert_eq!(light.surfaceTint, light.primary);

        let dark = darkColorScheme();
        assert_eq!(dark.primary, rgb(0xD0BCFF));
        assert_eq!(dark.surface, rgb(0x212026));
        assert_eq!(dark.surfaceTint, dark.primary);
        // 暗色下所有容器角色必须真的"暗"（供 isDark 与玻璃策略判定）。
        assert!(dark.isDark());
        assert!(!lightColorScheme().isDark());
    }

    #[test]
    fn dark_surfaces_keep_readable_contrast() {
        let dark = darkColorScheme();
        let fg = luminance(dark.onSurface);
        // 暗色 surface 从最底的容器到最高容器都要与前景拉开足够亮度差。
        for container in [
            dark.surface,
            dark.surfaceContainerLowest,
            dark.surfaceContainerLow,
            dark.surfaceContainer,
            dark.surfaceContainerHigh,
            dark.surfaceContainerHighest,
            dark.surfaceBright,
        ] {
            let bg = luminance(container);
            assert!(
                fg - bg > 0.55,
                "前景 {fg:.2} 与容器 {bg:.2} 对比不足，暗色文字会看不清"
            );
        }
        // 相邻容器层级也要有可辨识的亮度差（VS2022 停靠层级多，不能糊成一片）。
        let ladder = [
            dark.surfaceContainerLowest,
            dark.surfaceContainerLow,
            dark.surfaceContainer,
            dark.surfaceContainerHigh,
            dark.surfaceContainerHighest,
        ];
        for pair in ladder.windows(2) {
            let lower = luminance(pair[0]);
            let upper = luminance(pair[1]);
            assert!(
                upper - lower > 0.01,
                "容器层级亮度差太小：{lower:.3} -> {upper:.3}"
            );
        }
    }

    #[test]
    fn content_color_for_matches_roles() {
        let scheme = lightColorScheme();
        assert_eq!(scheme.contentColorFor(scheme.primary), Some(scheme.onPrimary));
        assert_eq!(scheme.contentColorFor(scheme.secondaryContainer), Some(scheme.onSecondaryContainer));
        assert_eq!(scheme.contentColorFor(rgb(0x123456)), None);
    }

    #[test]
    fn material_theme_provides_all_locals() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let scheme = darkColorScheme();
        let typography = Typography::default();
        let shapes = Shapes::default();
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, scheme.clone(), typography.clone(), shapes, || {
                assert_eq!(currentColorScheme(), scheme);
                assert_eq!(currentTypography(), typography);
                assert_eq!(currentShapes(), shapes);
                assert_eq!(currentContentColor(), scheme.onSurface);
                assert_eq!(currentTextStyle(), typography.bodyMedium);
            });
        });
    }

    #[test]
    fn presets_derive_distinct_light_and_dark_schemes() {
        assert_eq!(THEME_PRESETS.len(), 5);
        let violet = schemeForPreset(0, false);
        assert_eq!(violet.primary, rgb(0x6750a4));
        let ocean = schemeForPreset(1, false);
        assert_ne!(ocean.primary, violet.primary);
        assert_ne!(ocean.surfaceContainer, violet.surfaceContainer);
        assert!(schemeForPreset(1, true).isDark());
        assert!(!schemeForPreset(1, false).isDark());
    }

    #[test]
    fn glass_spec_follows_toggle_and_theme() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        setLiquidGlass(false);
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, lightColorScheme(), Typography::default(), Shapes::default(), || {
                assert!(!glassSpec().enabled);
            });
        });
        setLiquidGlass(true);
        context.recompose(window, |_| {
            rustmp_call!(MaterialTheme, darkColorScheme(), Typography::default(), Shapes::default(), || {
                let spec = glassSpec();
                assert!(spec.enabled);
                assert_eq!(spec.blur, 16.0);
                assert_eq!(spec.line, 1.2);
                assert!(spec.tint[3] > 0.8, "暗色玻璃应足够不透明，避免透出亮底泛白");
                assert_eq!(spec.withRadius(9.0).radius, 9.0);
            });
        });
        setLiquidGlass(false);
    }

    #[test]
    fn typography_and_shapes_follow_type_scale() {
        let typography = Typography::default();
        assert_eq!(typography.displayLarge.fontSize, 57.0);
        assert_eq!(typography.bodyMedium.fontSize, 14.0);
        assert_eq!(typography.labelLargeEmphasized.fontWeight, FontWeight::Bold);
        let shapes = Shapes::default();
        assert_eq!(shapes.medium.radius(100.0, 40.0), 12.0);
        assert_eq!(shapes.full.radius(100.0, 40.0), 20.0);
    }
}
