//! 对齐 Compose `Modifier` 链与 foundation-layout 的纯算术部分。
//!
//! 保留 `foldIn` / `foldOut` / `then` 的链语义，元素覆盖 padding / size /
//! fillMaxSize / background / border；`measurePadding` 对齐 `Padding.kt:454-473`，
//! `resolveDrawCommands` 把 background/border 元素翻译成 DrawCmd。

use rustmp_runtime::runtime::{Color, DrawCmd};

use super::border::{borderDrawCommands, calculateBorderGeometry, BorderRect, BorderStroke};
use super::shape::{CornerSize, Outline, RoundedCornerShape, Shape, Size};
use super::LayoutDirection;

/// 交叉轴对齐（对齐 KMP `Alignment.Horizontal` / `Alignment.Vertical` 的共有语义）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CrossAlignment {
    /// 主轴起点侧（Column 的 Start / Row 的 Top）。
    #[default]
    Start,
    /// 交叉轴居中。
    Center,
    /// 主轴终点侧（Column 的 End / Row 的 Bottom）。
    End,
}

/// 形状规格（避免 enum 中放 dyn Shape）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeSpec {
    Rectangle,
    Rounded(f32),
}

impl ShapeSpec {
    pub fn outline(self, size: Size) -> Outline {
        match self {
            Self::Rectangle => Outline::Rectangle,
            Self::Rounded(radius) => {
                RoundedCornerShape::new(CornerSize::Px(radius)).createOutline(size, LayoutDirection::Ltr)
            }
        }
    }
}

/// 四边 padding（px）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PaddingValues {
    pub start: f32,
    pub top: f32,
    pub end: f32,
    pub bottom: f32,
}

impl PaddingValues {
    pub fn all(value: f32) -> Self {
        Self {
            start: value,
            top: value,
            end: value,
            bottom: value,
        }
    }

    pub fn horizontalVertical(horizontal: f32, vertical: f32) -> Self {
        Self {
            start: horizontal,
            top: vertical,
            end: horizontal,
            bottom: vertical,
        }
    }

    pub fn horizontal(self) -> f32 {
        self.start + self.end
    }

    pub fn vertical(self) -> f32 {
        self.top + self.bottom
    }
}

/// 布局约束（对齐 Compose `Constraints` 的 min/max）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Constraints {
    pub minWidth: i32,
    pub maxWidth: i32,
    pub minHeight: i32,
    pub maxHeight: i32,
}

impl Constraints {
    pub const INFINITY: i32 = i32::MAX;

    const MAX_NON_FOCUS_MASK: i32 = 0x1fff;
    const MIN_NON_FOCUS_MASK: i32 = 0x7fff;
    const MIN_FOCUS_MASK: i32 = 0xffff;
    const MAX_FOCUS_MASK: i32 = 0x3ffff;

    pub fn new(min_width: i32, max_width: i32, min_height: i32, max_height: i32) -> Self {
        assert!(
            max_width >= min_width && max_height >= min_height && min_width >= 0 && min_height >= 0,
            "invalid Constraints({min_width}, {max_width}, {min_height}, {max_height})"
        );
        Self {
            minWidth: min_width,
            maxWidth: max_width,
            minHeight: min_height,
            maxHeight: max_height,
        }
    }

    pub fn fixed(width: i32, height: i32) -> Self {
        Self::new(width, width, height, height)
    }

    /// 对齐 `Constraints.copy`：显式覆盖四个边界。
    pub fn copy(self, min_width: i32, max_width: i32, min_height: i32, max_height: i32) -> Self {
        Self::new(min_width, max_width, min_height, max_height)
    }

    pub fn copyMaxDimensions(self) -> Self {
        Self::new(0, self.maxWidth, 0, self.maxHeight)
    }

    /// 对齐 `Constraints.isZero`：任一 max 为 0 时面积为 0。
    pub fn isZero(self) -> bool {
        self.maxWidth == 0 || self.maxHeight == 0
    }

    pub fn hasBoundedWidth(self) -> bool {
        self.maxWidth != Self::INFINITY
    }

    pub fn hasBoundedHeight(self) -> bool {
        self.maxHeight != Self::INFINITY
    }

    pub fn hasFixedWidth(self) -> bool {
        self.minWidth == self.maxWidth
    }

    pub fn hasFixedHeight(self) -> bool {
        self.minHeight == self.maxHeight
    }

    pub fn constrainWidth(self, value: i32) -> i32 {
        value.clamp(self.minWidth, self.maxWidth)
    }

    pub fn constrainHeight(self, value: i32) -> i32 {
        value.clamp(self.minHeight, self.maxHeight)
    }

    pub fn constrainSize(self, width: i32, height: i32) -> (i32, i32) {
        (self.constrainWidth(width), self.constrainHeight(height))
    }

    pub fn constrain(self, other: Self) -> Self {
        Self::new(
            other.minWidth.clamp(self.minWidth, self.maxWidth),
            other.maxWidth.clamp(self.minWidth, self.maxWidth),
            other.minHeight.clamp(self.minHeight, self.maxHeight),
            other.maxHeight.clamp(self.minHeight, self.maxHeight),
        )
    }

    pub fn isSatisfiedBy(self, width: i32, height: i32) -> bool {
        width >= self.minWidth
            && width <= self.maxWidth
            && height >= self.minHeight
            && height <= self.maxHeight
    }

    /// `PaddingNode.measure` 传入负值以扣除 padding；max 为 Infinity 时保持不变。
    pub fn offset(self, horizontal: i32, vertical: i32) -> Self {
        Self::new(
            self.minWidth.wrapping_add(horizontal).max(0),
            Self::addMaxWithMinimum(self.maxWidth, horizontal),
            self.minHeight.wrapping_add(vertical).max(0),
            Self::addMaxWithMinimum(self.maxHeight, vertical),
        )
    }

    pub fn fitPrioritizingWidth(
        min_width: i32,
        max_width: i32,
        min_height: i32,
        max_height: i32,
    ) -> Self {
        let min_width = min_width.min(Self::MAX_FOCUS_MASK - 1);
        let max_width = if max_width == Self::INFINITY {
            Self::INFINITY
        } else {
            max_width.min(Self::MAX_FOCUS_MASK - 1)
        };
        let consumed = if max_width == Self::INFINITY { min_width } else { max_width };
        let max_allowed = Self::maxAllowedForSize(consumed);
        Self::new(
            min_width,
            max_width,
            min_height.min(max_allowed),
            if max_height == Self::INFINITY { Self::INFINITY } else { max_height.min(max_allowed) },
        )
    }

    pub fn fitPrioritizingHeight(
        min_width: i32,
        max_width: i32,
        min_height: i32,
        max_height: i32,
    ) -> Self {
        let min_height = min_height.min(Self::MAX_FOCUS_MASK - 1);
        let max_height = if max_height == Self::INFINITY {
            Self::INFINITY
        } else {
            max_height.min(Self::MAX_FOCUS_MASK - 1)
        };
        let consumed = if max_height == Self::INFINITY { min_height } else { max_height };
        let max_allowed = Self::maxAllowedForSize(consumed);
        Self::new(
            min_width.min(max_allowed),
            if max_width == Self::INFINITY { Self::INFINITY } else { max_width.min(max_allowed) },
            min_height,
            max_height,
        )
    }

    fn addMaxWithMinimum(max: i32, value: i32) -> i32 {
        if max == Self::INFINITY {
            max
        } else {
            (max + value).max(0)
        }
    }

    fn maxAllowedForSize(size: i32) -> i32 {
        if size < Self::MAX_NON_FOCUS_MASK {
            (1 << 18) - 2
        } else if size < Self::MIN_NON_FOCUS_MASK {
            (1 << 16) - 2
        } else if size < Self::MIN_FOCUS_MASK {
            (1 << 15) - 2
        } else if size < Self::MAX_FOCUS_MASK {
            (1 << 13) - 2
        } else {
            panic!("invalid Constraints size: {size}")
        }
    }
}

/// padding 测量结果：对齐 `Padding.kt:459-468`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaddedMeasureResult {
    pub width: f32,
    pub height: f32,
    pub placeX: f32,
    pub placeY: f32,
}

/// 对齐 `Padding.kt:454-473`：扣掉 padding 测子项，再加回 padding 并夹回约束。
pub fn measurePadding(
    constraints: Constraints,
    padding: PaddingValues,
    child_width: f32,
    child_height: f32,
) -> PaddedMeasureResult {
    let horizontal = padding.horizontal();
    let vertical = padding.vertical();
    let inner = constraints.offset(-(horizontal.ceil() as i32), -(vertical.ceil() as i32));
    let measured_width = inner.constrainWidth(child_width.ceil() as i32) as f32;
    let measured_height = inner.constrainHeight(child_height.ceil() as i32) as f32;
    PaddedMeasureResult {
        width: constraints.constrainWidth((measured_width + horizontal).ceil() as i32) as f32,
        height: constraints.constrainHeight((measured_height + vertical).ceil() as i32) as f32,
        placeX: padding.start,
        placeY: padding.top,
    }
}

/// Modifier 链中的元素。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ModifierElement {
    Padding(PaddingValues),
    /// 固定尺寸；`None` 表示该维度未声明（对齐 `Modifier.width` / `Modifier.height` 不约束另一维）。
    Size { width: Option<f32>, height: Option<f32> },
    FillMaxSize(f32),
    /// 对齐 `Modifier.offset(x, y)`：把内容坐标原点平移 `(x, y)`。
    Offset { x: f32, y: f32 },
    /// 对齐 `ColumnScope.weight` / `RowScope.weight`：按权重分配剩余主轴空间。
    Weight(f32),
    /// 对齐 `ColumnScope.align` / `RowScope.align`：子项在交叉轴的对齐。
    Align(CrossAlignment),
    Background { color: Color, shape: ShapeSpec },
    Border { stroke: BorderStroke, shape: ShapeSpec },
}

/// 对齐 `androidx.compose.ui.Modifier` 的链式容器。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Modifier {
    elements: Vec<ModifierElement>,
}

impl Modifier {
    pub fn new() -> Self {
        Self::default()
    }

    /// 对齐 `Modifier.then`：空链直接返回自身。
    pub fn then(mut self, other: Modifier) -> Self {
        if other.elements.is_empty() {
            return self;
        }
        self.elements.extend(other.elements);
        self
    }

    pub fn isEmpty(&self) -> bool {
        self.elements.is_empty()
    }

    pub fn elements(&self) -> &[ModifierElement] {
        &self.elements
    }

    /// 从链头向尾折叠，对齐 `foldIn`。
    pub fn foldIn<R>(&self, initial: R, operation: impl Fn(R, &ModifierElement) -> R) -> R {
        self.elements
            .iter()
            .fold(initial, |acc, element| operation(acc, element))
    }

    /// 从链尾向头折叠，对齐 `foldOut`。
    pub fn foldOut<R>(&self, initial: R, operation: impl Fn(&ModifierElement, R) -> R) -> R {
        self.elements
            .iter()
            .rev()
            .fold(initial, |acc, element| operation(element, acc))
    }

    pub fn any(&self, predicate: impl Fn(&ModifierElement) -> bool) -> bool {
        self.elements.iter().any(predicate)
    }

    pub fn all(&self, predicate: impl Fn(&ModifierElement) -> bool) -> bool {
        self.elements.iter().all(predicate)
    }

    /// 对齐 `Modifier.offset(x, y)`：链式追加平移。
    pub fn offset(self, x: f32, y: f32) -> Self {
        self.then(Modifier {
            elements: vec![ModifierElement::Offset { x, y }],
        })
    }

    /// 对齐 `ColumnScope.weight` / `RowScope.weight`：链式追加弹性权重。
    pub fn weight(self, weight: f32) -> Self {
        self.then(Modifier {
            elements: vec![ModifierElement::Weight(weight.max(0.0))],
        })
    }

    /// 对齐 `ColumnScope.align` / `RowScope.align`：链式追加交叉轴对齐。
    pub fn align(self, alignment: CrossAlignment) -> Self {
        self.then(Modifier {
            elements: vec![ModifierElement::Align(alignment)],
        })
    }

    /// 提取 `Modifier.weight` 的权重（未声明为 0，表示固定尺寸）。
    pub fn weightValue(&self) -> f32 {
        self.foldIn(0.0f32, |acc, element| match *element {
            ModifierElement::Weight(weight) => weight,
            _ => acc,
        })
    }

    /// 提取 `Modifier.align` 的交叉轴对齐（未声明为 None）。
    pub fn alignValue(&self) -> Option<CrossAlignment> {
        self.foldIn(None, |acc, element| match *element {
            ModifierElement::Align(alignment) => Some(alignment),
            _ => acc,
        })
    }

    /// 累加 `Modifier.offset` 与 `Modifier.padding` 产生的原点偏移 `(dx, dy)`。
    pub fn offsetValue(&self) -> (f32, f32) {
        self.foldIn((0.0f32, 0.0f32), |(dx, dy), element| match *element {
            ModifierElement::Offset { x, y } => (dx + x, dy + y),
            ModifierElement::Padding(values) => (dx + values.start, dy + values.top),
            _ => (dx, dy),
        })
    }
}

pub fn paddingAll(value: f32) -> Modifier {
    Modifier {
        elements: vec![ModifierElement::Padding(PaddingValues::all(value))],
    }
}

pub fn padding(start: f32, top: f32, end: f32, bottom: f32) -> Modifier {
    Modifier {
        elements: vec![ModifierElement::Padding(PaddingValues {
            start,
            top,
            end,
            bottom,
        })],
    }
}

pub fn size(width: f32, height: f32) -> Modifier {
    Modifier {
        elements: vec![ModifierElement::Size {
            width: Some(width),
            height: Some(height),
        }],
    }
}

pub fn width(width: f32) -> Modifier {
    Modifier {
        elements: vec![ModifierElement::Size { width: Some(width), height: None }],
    }
}

pub fn height(height: f32) -> Modifier {
    Modifier {
        elements: vec![ModifierElement::Size { width: None, height: Some(height) }],
    }
}

pub fn fillMaxSize(fraction: f32) -> Modifier {
    assert!((0.0..=1.0).contains(&fraction), "fraction must be in [0,1]");
    Modifier {
        elements: vec![ModifierElement::FillMaxSize(fraction)],
    }
}

pub fn background(color: Color, shape: ShapeSpec) -> Modifier {
    Modifier {
        elements: vec![ModifierElement::Background { color, shape }],
    }
}

pub fn border(stroke: BorderStroke, shape: ShapeSpec) -> Modifier {
    Modifier {
        elements: vec![ModifierElement::Border { stroke, shape }],
    }
}

/// 折叠 Modifier 链，得到最终约束与绘制命令。
#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedModifier {
    pub constraints: Constraints,
    pub padding: PaddingValues,
    pub commands: Vec<DrawCmd>,
}

/// 按 Kotlin 的顺序语义解析 Modifier：padding/size 先改约束，绘制元素后发命令。
pub fn resolveModifier(
    modifier: &Modifier,
    constraints: Constraints,
    width: f32,
    height: f32,
    density: f32,
) -> ResolvedModifier {
    let mut current = constraints;
    let mut padding = PaddingValues::default();
    let mut current_commands = Vec::new();
    for element in &modifier.elements {
        match *element {
            ModifierElement::Padding(values) => {
                padding.start += values.start;
                padding.top += values.top;
                padding.end += values.end;
                padding.bottom += values.bottom;
                current = current.offset(
                    -(values.horizontal().ceil() as i32),
                    -(values.vertical().ceil() as i32),
                );
            }
            ModifierElement::Size { width, height } => {
                let (min_w, max_w) = match width {
                    Some(w) => {
                        let v = current.constrainWidth(w.ceil() as i32);
                        (v, v)
                    }
                    None => (current.minWidth, current.maxWidth),
                };
                let (min_h, max_h) = match height {
                    Some(h) => {
                        let v = current.constrainHeight(h.ceil() as i32);
                        (v, v)
                    }
                    None => (current.minHeight, current.maxHeight),
                };
                current = Constraints::new(min_w, max_w, min_h, max_h);
            }
            ModifierElement::FillMaxSize(fraction) => {
                let max_width = (constraints.maxWidth as f32 * fraction).ceil() as i32;
                let max_height = (constraints.maxHeight as f32 * fraction).ceil() as i32;
                current = Constraints::new(
                    current.constrainWidth(max_width),
                    current.constrainWidth(max_width),
                    current.constrainHeight(max_height),
                    current.constrainHeight(max_height),
                );
            }
            // 布局偏移/权重/对齐由组合期 ApplyModifier 施加，不改变测量约束。
            ModifierElement::Offset { .. } | ModifierElement::Weight(_) | ModifierElement::Align(_) => {}
            ModifierElement::Background { color, shape } => {
                let size = Size::new(width, height);
                match shape.outline(size) {
                    Outline::Rectangle => current_commands.push(DrawCmd::Rect {
                        x: 0.0,
                        y: 0.0,
                        width,
                        height,
                        color,
                    }),
                    Outline::Rounded(rect) => current_commands.push(DrawCmd::RRect {
                        x: rect.left,
                        y: rect.top,
                        width: rect.width(),
                        height: rect.height(),
                        radius: rect.topLeft.x,
                        color,
                    }),
                }
            }
            ModifierElement::Border { stroke, shape } => {
                let outline = shape.outline(Size::new(width, height));
                current_commands.extend(borderDrawCommands(
                    &calculateBorderGeometry(&stroke, density, BorderRect::new(0.0, 0.0, width, height))
                        .expect("valid border geometry"),
                    &outline,
                    stroke.color,
                    [0.0, 0.0, 0.0, 0.0],
                ));
            }
        }
    }

    ResolvedModifier {
        constraints: current,
        padding,
        commands: current_commands,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifier_fold_direction_and_then() {
        let chain = paddingAll(4.0)
            .then(background([1.0; 4], ShapeSpec::Rectangle))
            .then(Modifier::new());
        assert_eq!(chain.elements().len(), 2);
        let names = chain.foldIn(Vec::new(), |mut acc, element| {
            acc.push(match element {
                ModifierElement::Padding(_) => "padding",
                ModifierElement::Background { .. } => "background",
                _ => "other",
            });
            acc
        });
        assert_eq!(names, vec!["padding", "background"]);
        let reversed = chain.foldOut(Vec::new(), |element, mut acc| {
            acc.push(match element {
                ModifierElement::Padding(_) => "padding",
                ModifierElement::Background { .. } => "background",
                _ => "other",
            });
            acc
        });
        assert_eq!(reversed, vec!["background", "padding"]);
    }

    #[test]
    fn padding_measure_matches_kotlin_arithmetic() {
        let constraints = Constraints::new(0, 100, 0, 60);
        let result = measurePadding(constraints, PaddingValues::all(8.0), 50.0, 30.0);
        assert_eq!(result.width, 66.0);
        assert_eq!(result.height, 46.0);
        assert_eq!(result.placeX, 8.0);
        assert_eq!(result.placeY, 8.0);
    }

    #[test]
    fn constraints_offset_and_predicates_match_compose() {
        let constraints = Constraints::new(2, 10, 5, Constraints::INFINITY);
        assert_eq!(constraints.offset(2, 3), Constraints::new(4, 12, 8, Constraints::INFINITY));
        assert_eq!(constraints.offset(-4, -8), Constraints::new(0, 6, 0, Constraints::INFINITY));
        assert!(constraints.hasBoundedWidth());
        assert!(!constraints.hasBoundedHeight());
        assert!(Constraints::fixed(10, 20).hasFixedWidth());
        assert!(Constraints::new(0, 0, 0, 10).isZero());
        assert_eq!(constraints.constrainSize(20, 2), (10, 5));
        assert!(constraints.isSatisfiedBy(5, 100));
        assert_eq!(constraints.copy(1, 9, 2, 8), Constraints::new(1, 9, 2, 8));
        assert_eq!(constraints.copyMaxDimensions(), Constraints::new(0, 10, 0, Constraints::INFINITY));
    }

    #[test]
    fn constraints_fit_prioritizing_dimensions_stays_representable() {
        let width_first = Constraints::fitPrioritizingWidth(0, 500_000, 0, 500_000);
        assert_eq!(width_first.maxWidth, 262_142);
        assert_eq!(width_first.maxHeight, 8190);
        let height_first = Constraints::fitPrioritizingHeight(0, 500_000, 0, 500_000);
        assert_eq!(height_first.maxHeight, 262_142);
        assert_eq!(height_first.maxWidth, 8190);
    }

    #[test]
    fn resolve_emits_background_then_border() {
        let chain = background([1.0, 0.0, 0.0, 1.0], ShapeSpec::Rectangle).then(border(
            BorderStroke::new(2.0, [0.0, 0.0, 0.0, 1.0]),
            ShapeSpec::Rectangle,
        ));
        let resolved = resolveModifier(&chain, Constraints::new(0, 100, 0, 50), 40.0, 20.0, 1.0);
        assert_eq!(resolved.commands.len(), 5);
        assert_eq!(resolved.commands[0], DrawCmd::Rect {
            x: 0.0, y: 0.0, width: 40.0, height: 20.0, color: [1.0, 0.0, 0.0, 1.0],
        });
    }
}
