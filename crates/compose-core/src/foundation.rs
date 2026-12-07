//! Compose foundation — 单位、几何、颜色、约束。
//!
//! 对齐 `androidx.compose.ui.geometry` / `unit` / `Constraints`。

use std::fmt;
use std::ops::{Add, Div, Mul, Sub};

use crate::runtime::CompositionLocal;

// ── Dp ──────────────────────────────────────────────────────────────────────

/// 密度无关像素（Compose `Dp`）。运行时按 `Density` 缩放为 px。
#[derive(Clone, Copy, PartialEq, PartialOrd, Default, Debug)]
pub struct Dp(pub f32);

pub fn dp(v: f32) -> Dp {
    Dp(v)
}
/// 可缩放文本单位（Compose `sp`）。返回 `TextUnit` 而非 `Dp`，以保留字体缩放语义。
pub fn sp(v: f32) -> TextUnit {
    TextUnit(v)
}

/// 布局方向（Compose `LayoutDirection`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LayoutDirection {
    Ltr,
    Rtl,
}

pub static LocalLayoutDirection: CompositionLocal<LayoutDirection> = CompositionLocal::new();

pub fn current_layout_direction() -> LayoutDirection {
    LocalLayoutDirection
        .try_current()
        .unwrap_or(LayoutDirection::Ltr)
}

impl Dp {
    pub const ZERO: Dp = Dp(0.0);
    pub const UNDEFINED: Dp = Dp(f32::NAN);
    pub const INFINITY: Dp = Dp(f32::INFINITY);

    pub fn to_px(self, density: f32) -> f32 {
        self.0 * density
    }

    /// 对齐 Compose `Dp.round_to_px()`：按密度换算后四舍五入到整数像素。
    pub fn round_to_px(self, density: f32) -> i32 {
        (self.0 * density).round() as i32
    }

    pub fn is_finite(self) -> bool {
        self.0.is_finite()
    }
}

impl Add for Dp {
    type Output = Dp;
    fn add(self, o: Dp) -> Dp {
        Dp(self.0 + o.0)
    }
}
impl Sub for Dp {
    type Output = Dp;
    fn sub(self, o: Dp) -> Dp {
        Dp(self.0 - o.0)
    }
}
impl Mul<f32> for Dp {
    type Output = Dp;
    fn mul(self, o: f32) -> Dp {
        Dp(self.0 * o)
    }
}
impl Div<f32> for Dp {
    type Output = Dp;
    fn div(self, o: f32) -> Dp {
        Dp(self.0 / o)
    }
}

// ── TextUnit / Sp ──────────────────────────────────────────────────────────

/// 可缩放文本单位（Compose `TextUnit` 的 `Sp` 变体）。
#[derive(Clone, Copy, PartialEq, PartialOrd, Default, Debug)]
pub struct TextUnit(pub f32);

impl TextUnit {
    pub const ZERO: TextUnit = TextUnit(0.0);
    pub fn to_px(self, density: &Density) -> f32 {
        self.0 * density.density * density.font_scale
    }
    /// 未缩放的像素值（用于不需要字体缩放的场景）。
    pub fn value(self) -> f32 {
        self.0
    }
}
impl From<f32> for TextUnit {
    fn from(v: f32) -> Self {
        TextUnit(v)
    }
}
impl From<TextUnit> for f32 {
    fn from(v: TextUnit) -> Self {
        v.0
    }
}

impl Add for TextUnit {
    type Output = TextUnit;
    fn add(self, o: TextUnit) -> TextUnit {
        TextUnit(self.0 + o.0)
    }
}
impl Mul<f32> for TextUnit {
    type Output = TextUnit;
    fn mul(self, o: f32) -> TextUnit {
        TextUnit(self.0 * o)
    }
}

// ── 整数像素域（Compose IntOffset / IntSize / IntRect）─────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Hash)]
pub struct IntOffset {
    pub x: i32,
    pub y: i32,
}
impl IntOffset {
    pub const ZERO: IntOffset = IntOffset { x: 0, y: 0 };
    pub fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Hash)]
pub struct IntSize {
    pub width: i32,
    pub height: i32,
}
impl IntSize {
    pub const ZERO: IntSize = IntSize {
        width: 0,
        height: 0,
    };
    pub fn new(w: i32, h: i32) -> Self {
        Self {
            width: w,
            height: h,
        }
    }
    pub fn is_empty(self) -> bool {
        self.width <= 0 || self.height <= 0
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Hash)]
pub struct IntRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl IntRect {
    pub fn from_ltwh(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
}

// ── DpSize / DpOffset（Compose 值类型）─────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct DpSize {
    pub width: Dp,
    pub height: Dp,
}
impl DpSize {
    pub const ZERO: DpSize = DpSize {
        width: Dp::ZERO,
        height: Dp::ZERO,
    };
    pub fn new(width: Dp, height: Dp) -> Self {
        Self { width, height }
    }
    pub fn all(v: Dp) -> Self {
        Self {
            width: v,
            height: v,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct DpOffset {
    pub x: Dp,
    pub y: Dp,
}
impl DpOffset {
    pub const ZERO: DpOffset = DpOffset {
        x: Dp::ZERO,
        y: Dp::ZERO,
    };
    pub fn new(x: Dp, y: Dp) -> Self {
        Self { x, y }
    }
}

// ── WindowInsets（Compose foundation WindowInsets）─────────────────────────

/// 四边内边距（Compose `Insets`）。
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Insets {
    pub left: Dp,
    pub top: Dp,
    pub right: Dp,
    pub bottom: Dp,
}

impl Insets {
    pub const ZERO: Insets = Insets {
        left: Dp::ZERO,
        top: Dp::ZERO,
        right: Dp::ZERO,
        bottom: Dp::ZERO,
    };
    pub const fn new(left: Dp, top: Dp, right: Dp, bottom: Dp) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
    pub const fn all(v: Dp) -> Self {
        Self::new(v, v, v, v)
    }
    pub const fn none() -> Self {
        Self::ZERO
    }
    pub fn horizontal(self) -> Dp {
        self.left + self.right
    }
    pub fn vertical(self) -> Dp {
        self.top + self.bottom
    }
    /// 叠加另一组边距（Compose `add`）。
    pub fn add(self, other: Insets) -> Insets {
        Insets::new(
            self.left + other.left,
            self.top + other.top,
            self.right + other.right,
            self.bottom + other.bottom,
        )
    }
    /// 逐边取较大值（Compose `max`）。
    pub fn max(self, other: Insets) -> Insets {
        Insets::new(
            dp(self.left.0.max(other.left.0)),
            dp(self.top.0.max(other.top.0)),
            dp(self.right.0.max(other.right.0)),
            dp(self.bottom.0.max(other.bottom.0)),
        )
    }
    /// 消费一部分边距，返回剩余（Compose `consume_insets`）。
    pub fn consume(self, consumed: Insets) -> Insets {
        Insets::new(
            dp((self.left.0 - consumed.left.0).max(0.0)),
            dp((self.top.0 - consumed.top.0).max(0.0)),
            dp((self.right.0 - consumed.right.0).max(0.0)),
            dp((self.bottom.0 - consumed.bottom.0).max(0.0)),
        )
    }
    pub fn as_padding_ltrb(self, density: f32) -> (f32, f32, f32, f32) {
        (
            self.left.to_px(density),
            self.top.to_px(density),
            self.right.to_px(density),
            self.bottom.to_px(density),
        )
    }
}

/// 窗口边距（Compose `WindowInsets`）：系统栏 + 输入法，可继续扩展 cutouts。
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct WindowInsets {
    pub system_bars: Insets,
    pub ime: Insets,
}

impl WindowInsets {
    pub const ZERO: WindowInsets = WindowInsets {
        system_bars: Insets::ZERO,
        ime: Insets::ZERO,
    };
    pub const fn new(system_bars: Insets, ime: Insets) -> Self {
        Self { system_bars, ime }
    }
    pub const fn none() -> Self {
        Self::ZERO
    }
    pub fn system_bars(self) -> Insets {
        self.system_bars
    }
    pub fn ime(self) -> Insets {
        self.ime
    }
    pub fn add(self, other: WindowInsets) -> WindowInsets {
        WindowInsets::new(
            self.system_bars.add(other.system_bars),
            self.ime.add(other.ime),
        )
    }
    pub fn consume_system_bars(self) -> WindowInsets {
        WindowInsets::new(Insets::none(), self.ime)
    }
    pub fn consume_ime(self) -> WindowInsets {
        WindowInsets::new(self.system_bars, Insets::none())
    }
}

pub static LocalWindowInsets: CompositionLocal<WindowInsets> = CompositionLocal::new();

pub fn current_window_insets() -> WindowInsets {
    LocalWindowInsets
        .try_current()
        .unwrap_or(WindowInsets::none())
}

// ── Color ───────────────────────────────────────────────────────────────────

/// 线性 s_rgba，各分量 0..1（对齐 Compose `Color`，非打包 u32）。
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// `f32` 没有 `Hash`（NaN 不等于自身，会破坏 hash/eq 契约）。渲染层要对绘制命令做
/// 内容寻址（静态/动态分区），故这里按位哈希。
///
/// 与 `PartialEq` 唯一的不一致处是 `0.0 == -0.0` 和 NaN：两者位模式不同即哈希不同，
/// 后果只是把本来相同的内容多判一帧动态，不会把不同的内容误判成静态。
#[inline]
pub(crate) fn hash_f32<H: std::hash::Hasher>(h: &mut H, v: f32) {
    std::hash::Hash::hash(&v.to_bits(), h);
}

impl std::hash::Hash for Color {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        hash_f32(state, self.r);
        hash_f32(state, self.g);
        hash_f32(state, self.b);
        hash_f32(state, self.a);
    }
}

impl Color {
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }
    pub const WHITE: Color = Self::rgb(1.0, 1.0, 1.0);
    pub const BLACK: Color = Self::rgb(0.0, 0.0, 0.0);
    pub const TRANSPARENT: Color = Self::rgba(0.0, 0.0, 0.0, 0.0);

    /// 0xRRGGBB / 0xAARRGGBB 便捷构造。
    pub const fn hex(v: u32) -> Color {
        let (a, r, g, b) = if v <= 0xFF_FFFF {
            (255, (v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF)
        } else {
            (
                (v >> 24) & 0xFF,
                (v >> 16) & 0xFF,
                (v >> 8) & 0xFF,
                v & 0xFF,
            )
        };
        Self::rgba(
            r as f32 / 255.0,
            g as f32 / 255.0,
            b as f32 / 255.0,
            a as f32 / 255.0,
        )
    }

    pub fn with_alpha(self, a: f32) -> Color {
        Self { a, ..self }
    }

    /// 线性插值（`t = 0` 取 `self`，`t = 1` 取 `other`，含 alpha）。
    pub fn mix(self, other: Color, t: f32) -> Color {
        let t = t.clamp(0.0, 1.0);
        Color {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }

    /// 相对亮度（Rec.709 权重，s_rgb 空间近似）：用于挑选 on-color 与判断暗色主题。
    pub fn luminance(self) -> f32 {
        0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b
    }

    /// 与白色/黑色混合（用于 state layer，如 ripple 底）。
    pub fn composite_over(self, other: Color) -> Color {
        let a = self.a + other.a * (1.0 - self.a);
        if a <= 0.0 {
            return Color::TRANSPARENT;
        }
        Color {
            r: (self.r * self.a + other.r * other.a * (1.0 - self.a)) / a,
            g: (self.g * self.a + other.g * other.a * (1.0 - self.a)) / a,
            b: (self.b * self.a + other.b * other.a * (1.0 - self.a)) / a,
            a,
        }
    }
}

// ── Shape / ColorFilter（Compose ui.graphics 值类型）───────────────────────

/// 圆角半径（Compose `CornerSize` 的 Dp 形式）。
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct CornerSize(pub Dp);

impl CornerSize {
    pub const ZERO: CornerSize = CornerSize(Dp::ZERO);
    pub fn to_px(self, density: f32) -> f32 {
        self.0.to_px(density)
    }
}

/// 四角可独立设置的圆角形状（Compose `RoundedCornerShape`）。
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct RoundedCornerShape {
    pub top_start: CornerSize,
    pub top_end: CornerSize,
    pub bottom_end: CornerSize,
    pub bottom_start: CornerSize,
}

impl RoundedCornerShape {
    /// 四角相同（Compose `RoundedCornerShape(size)`）。
    pub fn all(size: Dp) -> Self {
        let c = CornerSize(size);
        Self {
            top_start: c,
            top_end: c,
            bottom_end: c,
            bottom_start: c,
        }
    }

    /// 按顺时针顺序：左上、右上、右下、左下（Compose 4 参构造）。
    pub fn new(top_start: Dp, top_end: Dp, bottom_end: Dp, bottom_start: Dp) -> Self {
        Self {
            top_start: CornerSize(top_start),
            top_end: CornerSize(top_end),
            bottom_end: CornerSize(bottom_end),
            bottom_start: CornerSize(bottom_start),
        }
    }

    /// 百分比圆角（Compose `RoundedCornerShape(percent)`）；相对尺寸在绘制时解析。
    pub fn percent(percent: f32) -> Self {
        let p = Dp(percent.clamp(0.0, 100.0));
        Self::all(p)
    }

    /// 按左上/右上/右下/左下输出像素半径。
    pub fn radii_px(self, density: f32) -> [f32; 4] {
        [
            self.top_start.to_px(density),
            self.top_end.to_px(density),
            self.bottom_end.to_px(density),
            self.bottom_start.to_px(density),
        ]
    }

    /// 当前绘制管线只支持单一圆角半径；取最大值以保持外轮廓不割角。
    pub fn max_radius_px(self, density: f32) -> f32 {
        self.radii_px(density)
            .into_iter()
            .fold(0.0_f32, f32::max)
    }
}

/// 绘制裁剪/背景形状（Compose `Shape`）。
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    Rectangle,
    Circle,
    Rounded(RoundedCornerShape),
}

impl Default for Shape {
    fn default() -> Self {
        Self::Rectangle
    }
}

impl Shape {
    pub fn rounded(all: Dp) -> Self {
        Self::Rounded(RoundedCornerShape::all(all))
    }

    /// 当前绘制管线的单值圆角半径（像素）。Circle 需由调用方按尺寸取半数。
    pub fn radius_px(self, density: f32) -> f32 {
        match self {
            Self::Rectangle => 0.0,
            Self::Circle => f32::INFINITY,
            Self::Rounded(s) => s.max_radius_px(density),
        }
    }
}

/// 混合模式子集（对齐 Compose `BlendMode` 常用项）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BlendMode {
    SrcIn,
    Modulate,
    Multiply,
}

/// 颜色过滤（Compose `ColorFilter`）。
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ColorFilter {
    None,
    /// 等价于 `ColorFilter.tint(color, BlendMode::SrcIn)`。
    Tint(Color),
    Blend { color: Color, mode: BlendMode },
}

impl Default for ColorFilter {
    fn default() -> Self {
        Self::None
    }
}

impl ColorFilter {
    pub fn tint(color: Color) -> Self {
        Self::Tint(color)
    }

    pub fn blend(color: Color, mode: BlendMode) -> Self {
        Self::Blend { color, mode }
    }

    /// 将过滤应用到源颜色，返回绘制颜色。
    pub fn apply(self, color: Color) -> Color {
        match self {
            Self::None => color,
            Self::Tint(tint) => Color::rgba(
                tint.r,
                tint.g,
                tint.b,
                tint.a * color.a,
            ),
            Self::Blend { color: other, mode } => match mode {
                BlendMode::SrcIn => Color::rgba(
                    other.r,
                    other.g,
                    other.b,
                    other.a * color.a,
                ),
                BlendMode::Modulate => Color::rgba(
                    (color.r * other.r).clamp(0.0, 1.0),
                    (color.g * other.g).clamp(0.0, 1.0),
                    (color.b * other.b).clamp(0.0, 1.0),
                    (color.a * other.a).clamp(0.0, 1.0),
                ),
                BlendMode::Multiply => Color::rgba(
                    (color.r * other.r).clamp(0.0, 1.0),
                    (color.g * other.g).clamp(0.0, 1.0),
                    (color.b * other.b).clamp(0.0, 1.0),
                    color.a,
                ),
            },
        }
    }
}

// ── 几何 ────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Offset {
    pub x: f32,
    pub y: f32,
}

impl Offset {
    pub const ZERO: Offset = Offset { x: 0.0, y: 0.0 };
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub fn is_zero(self) -> bool {
        self.x == 0.0 && self.y == 0.0
    }
    pub fn add(self, o: Offset) -> Offset {
        Offset::new(self.x + o.x, self.y + o.y)
    }
    pub fn sub(self, o: Offset) -> Offset {
        Offset::new(self.x - o.x, self.y - o.y)
    }
}
impl Add for Offset {
    type Output = Offset;
    fn add(self, o: Offset) -> Offset {
        self.add(o)
    }
}
impl Sub for Offset {
    type Output = Offset;
    fn sub(self, o: Offset) -> Offset {
        self.sub(o)
    }
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const ZERO: Size = Size {
        width: 0.0,
        height: 0.0,
    };
    pub fn new(w: f32, h: f32) -> Self {
        Self {
            width: w,
            height: h,
        }
    }
    pub fn infinite() -> Self {
        Self {
            width: f32::INFINITY,
            height: f32::INFINITY,
        }
    }
    pub fn contains(self, p: Offset) -> bool {
        p.x >= 0.0 && p.y >= 0.0 && p.x <= self.width && p.y <= self.height
    }
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub fn from_ltwh(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }
    pub fn width(&self) -> f32 {
        self.right - self.left
    }
    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }
    pub fn contains(&self, p: Offset) -> bool {
        p.x >= self.left && p.x < self.right && p.y >= self.top && p.y < self.bottom
    }
}

// ── Constraints（Compose `Constraints`）─────────────────────────────────────

/// 双向 [min, max] 测量约束。`max = INFINITY` 表示无界。
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Constraints {
    pub min_width: f32,
    pub max_width: f32,
    pub min_height: f32,
    pub max_height: f32,
}

impl Constraints {
    pub const INFINITY: f32 = f32::INFINITY;

    pub fn new(min_w: f32, max_w: f32, min_h: f32, max_h: f32) -> Self {
        Self {
            min_width: min_w,
            max_width: max_w,
            min_height: min_h,
            max_height: max_h,
        }
    }
    pub fn tight(w: f32, h: f32) -> Self {
        Self::new(w, w, h, h)
    }
    pub fn loose(max_w: f32, max_h: f32) -> Self {
        Self::new(0.0, max_w, 0.0, max_h)
    }

    pub fn has_bounded_width(&self) -> bool {
        self.max_width.is_finite()
    }
    pub fn has_bounded_height(&self) -> bool {
        self.max_height.is_finite()
    }
    pub fn is_tight(&self) -> bool {
        self.min_width == self.max_width && self.min_height == self.max_height
    }

    pub fn constrain(&self, w: f32, h: f32) -> Size {
        Size::new(self.constrain_width(w), self.constrain_height(h))
    }
    pub fn constrain_width(&self, w: f32) -> f32 {
        w.clamp(self.min_width, self.max_width)
    }
    pub fn constrain_height(&self, h: f32) -> f32 {
        h.clamp(self.min_height, self.max_height)
    }

    /// 收紧 min 边界（Compose `copy(min_width = …)` 组合）。
    pub fn with_min(&self, min_w: f32, min_h: f32) -> Constraints {
        Self::new(
            min_w.max(self.min_width),
            self.max_width.max(min_w.max(self.min_width)),
            min_h.max(self.min_height),
            self.max_height.max(min_h.max(self.min_height)),
        )
    }
}

impl Default for Constraints {
    fn default() -> Self {
        Self::new(0.0, Self::INFINITY, 0.0, Self::INFINITY)
    }
}

impl fmt::Display for Constraints {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Constraints(w {}..{}, h {}..{})",
            self.min_width, self.max_width, self.min_height, self.max_height
        )
    }
}

// ── Density ─────────────────────────────────────────────────────────────────

/// 密度上下文（Compose `Density`），desktop 默认 1.0。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Density {
    /// 屏幕密度：1 dp 对应多少 px。
    pub density: f32,
    /// 字体缩放：1 sp 对应多少 dp。
    pub font_scale: f32,
}

impl Density {
    pub fn new(density: f32) -> Self {
        Self {
            density,
            font_scale: 1.0,
        }
    }

    pub fn with_font_scale(mut self, font_scale: f32) -> Self {
        self.font_scale = font_scale;
        self
    }

    pub fn dp_to_px(&self, dp: Dp) -> f32 {
        dp.0 * self.density
    }
    pub fn px_to_dp(&self, px: f32) -> Dp {
        Dp(px / self.density)
    }
    pub fn sp_to_px(&self, sp: TextUnit) -> f32 {
        sp.0 * self.font_scale * self.density
    }
    /// 对齐 Compose `Density.round_to_px()`。
    pub fn round_to_px(&self, dp: Dp) -> i32 {
        self.dp_to_px(dp).round() as i32
    }
}

impl Default for Density {
    fn default() -> Self {
        Self {
            density: 1.0,
            font_scale: 1.0,
        }
    }
}

/// `LocalDensity` — Compose 的密度 CompositionLocal。
///
/// 未显式 provide 时回退到 `Density::default()`（desktop 1.0）。
pub static LocalDensity: crate::runtime::CompositionLocal<Density> =
    crate::runtime::CompositionLocal::new();

/// 读取当前密度（组合外安全回退默认值）。
pub fn current_density() -> Density {
    LocalDensity.try_current().unwrap_or_default()
}
