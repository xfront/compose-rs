//! 对齐 `androidx.compose.ui.layout` 的纯测量/放置协议。
//!
//! 这里不接入 Subcomposition/Modifier.Node owner，只提供 `Measurable -> MeasureResult`
//! 的确定性算法，供控件与自定义布局复用。

pub use rustmp_foundation::Constraints as LayoutConstraints;
use rustmp_foundation::LayoutDirection;

/// 对齐 `Alignment` 的常用位置集合。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment {
    TopStart,
    TopCenter,
    TopEnd,
    CenterStart,
    Center,
    CenterEnd,
    BottomStart,
    BottomCenter,
    BottomEnd,
}

impl Alignment {
    /// 对齐 `Alignment.align(size, space, layoutDirection)`：返回主轴起点偏移。
    pub fn align(self, size: i32, space: i32, layoutDirection: LayoutDirection) -> i32 {
        let available = (space - size).max(0);
        let horizontalStart = |fraction: i32| {
            if layoutDirection == LayoutDirection::Rtl {
                available - available * fraction / 2
            } else {
                available * fraction / 2
            }
        };
        match self {
            Self::TopStart | Self::CenterStart | Self::BottomStart => horizontalStart(0),
            Self::TopCenter | Self::Center | Self::BottomCenter => horizontalStart(1),
            Self::TopEnd | Self::CenterEnd | Self::BottomEnd => horizontalStart(2),
        }
    }

    /// 垂直方向的位置，返回 top 偏移。
    pub fn alignVertical(self, size: i32, space: i32) -> i32 {
        let available = (space - size).max(0);
        match self {
            Self::TopStart | Self::TopCenter | Self::TopEnd => 0,
            Self::CenterStart | Self::Center | Self::CenterEnd => available / 2,
            Self::BottomStart | Self::BottomCenter | Self::BottomEnd => available,
        }
    }
}

/// 对齐 `Arrangement`（KMP 中位于 foundation-layout，这里作为布局算法补齐）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrangement {
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceEvenly,
    SpaceAround,
    SpacedBy(i32),
}

impl Arrangement {
    /// 给定主轴总空间与子项尺寸，返回每个子项起点。
    pub fn arrange(self, totalSize: i32, sizes: &[i32]) -> Vec<i32> {
        let used: i32 = sizes.iter().sum();
        let gaps = sizes.len().saturating_sub(1) as i32;
        let remaining = (totalSize - used).max(0);
        let (mut current, spacing) = match self {
            Self::Start | Self::SpacedBy(_) => (0, 0),
            Self::Center => (remaining / 2, 0),
            Self::End => (remaining, 0),
            Self::SpaceBetween if gaps > 0 => (0, remaining / gaps),
            Self::SpaceEvenly if gaps > 0 => {
                let gap = remaining / (gaps + 1);
                (gap, gap)
            }
            Self::SpaceAround if gaps > 0 => {
                let half_gap = remaining / (gaps * 2);
                (half_gap, half_gap * 2)
            }
            _ => (0, 0),
        };
        let spacing = if let Self::SpacedBy(value) = self {
            value.max(0)
        } else {
            spacing
        };
        let mut positions = Vec::with_capacity(sizes.len());
        for (index, size) in sizes.iter().enumerate() {
            positions.push(current);
            current += size;
            if (index as i32) < gaps {
                current += spacing;
            }
        }
        positions
    }
}

/// 对齐 `Measurable`：只有尺寸，真实 Subcomposition 尚未接入。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measurable {
    pub width: i32,
    pub height: i32,
}

impl Measurable {
    pub fn new(width: i32, height: i32) -> Self {
        Self { width, height }
    }

    /// 对齐 `Measurable.measure(constraints)`。
    pub fn measure(&self, constraints: rustmp_foundation::Constraints) -> Placeable {
        Placeable {
            width: constraints.constrainWidth(self.width),
            height: constraints.constrainHeight(self.height),
            x: 0,
            y: 0,
        }
    }
}

/// 对齐 `Placeable`：测量后的尺寸与位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placeable {
    pub width: i32,
    pub height: i32,
    pub x: i32,
    pub y: i32,
}

impl Placeable {
    pub fn placeAt(mut self, x: i32, y: i32) -> Self {
        self.x = x;
        self.y = y;
        self
    }
}

/// 对齐 `MeasureResult`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeasureResult {
    pub width: i32,
    pub height: i32,
    pub children: Vec<Placeable>,
}

impl MeasureResult {
    pub fn placeChildren(&self) -> &[Placeable] {
        &self.children
    }
}

/// 对齐 `MeasureScope.layout`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeasureScope {
    pub constraints: rustmp_foundation::Constraints,
}

impl MeasureScope {
    pub fn new(constraints: rustmp_foundation::Constraints) -> Self {
        Self { constraints }
    }

    pub fn layout(self, width: i32, height: i32, children: Vec<Placeable>) -> MeasureResult {
        MeasureResult {
            width: self.constraints.constrainWidth(width),
            height: self.constraints.constrainHeight(height),
            children,
        }
    }
}

/// 对齐 `MeasurePolicy` 的函数式接口。
pub trait MeasurePolicy {
    fn measure(
        &self,
        measurables: &[Measurable],
        constraints: rustmp_foundation::Constraints,
    ) -> MeasureResult;
}

/// 常用行布局策略：按主轴顺序排列，交叉轴取最大高度。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowMeasurePolicy {
    pub arrangement: Arrangement,
}

impl RowMeasurePolicy {
    pub fn new(arrangement: Arrangement) -> Self {
        Self { arrangement }
    }
}

impl MeasurePolicy for RowMeasurePolicy {
    fn measure(
        &self,
        measurables: &[Measurable],
        constraints: rustmp_foundation::Constraints,
    ) -> MeasureResult {
        let scope = MeasureScope::new(constraints);
        let placeables: Vec<Placeable> = measurables.iter().map(|item| item.measure(constraints)).collect();
        let widths: Vec<i32> = placeables.iter().map(|item| item.width).collect();
        let positions = self.arrangement.arrange(0, &widths);
        let children: Vec<Placeable> = placeables
            .into_iter()
            .zip(positions)
            .map(|(placeable, x)| placeable.placeAt(x, 0))
            .collect();
        let width = children
            .iter()
            .map(|item| item.x + item.width)
            .max()
            .unwrap_or(0);
        let height = children.iter().map(|item| item.height).max().unwrap_or(0);
        scope.layout(width, height, children)
    }
}

/// 常用列布局策略。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnMeasurePolicy {
    pub arrangement: Arrangement,
}

impl ColumnMeasurePolicy {
    pub fn new(arrangement: Arrangement) -> Self {
        Self { arrangement }
    }
}

impl MeasurePolicy for ColumnMeasurePolicy {
    fn measure(
        &self,
        measurables: &[Measurable],
        constraints: rustmp_foundation::Constraints,
    ) -> MeasureResult {
        let scope = MeasureScope::new(constraints);
        let placeables: Vec<Placeable> = measurables.iter().map(|item| item.measure(constraints)).collect();
        let heights: Vec<i32> = placeables.iter().map(|item| item.height).collect();
        let positions = self.arrangement.arrange(0, &heights);
        let children: Vec<Placeable> = placeables
            .into_iter()
            .zip(positions)
            .map(|(placeable, y)| placeable.placeAt(0, y))
            .collect();
        let height = children
            .iter()
            .map(|item| item.y + item.height)
            .max()
            .unwrap_or(0);
        let width = children.iter().map(|item| item.width).max().unwrap_or(0);
        scope.layout(width, height, children)
    }
}

/// 对齐 `Alignment` 的二维定位助手。
pub fn alignPosition(
    alignment: Alignment,
    size: (i32, i32),
    space: (i32, i32),
    layoutDirection: LayoutDirection,
) -> (i32, i32) {
    (
        alignment.align(size.0, space.0, layoutDirection),
        alignment.alignVertical(size.1, space.1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alignment_respects_layout_direction() {
        assert_eq!(Alignment::CenterStart.align(10, 20, LayoutDirection::Ltr), 0);
        assert_eq!(Alignment::Center.align(10, 20, LayoutDirection::Ltr), 5);
        assert_eq!(Alignment::CenterEnd.align(10, 20, LayoutDirection::Ltr), 10);
        assert_eq!(Alignment::CenterStart.align(10, 20, LayoutDirection::Rtl), 10);
    }

    #[test]
    fn arrangement_distributes_space() {
        assert_eq!(Arrangement::Start.arrange(20, &[4, 4]), vec![0, 4]);
        assert_eq!(Arrangement::Center.arrange(20, &[4, 4]), vec![6, 10]);
        assert_eq!(Arrangement::End.arrange(20, &[4, 4]), vec![12, 16]);
        assert_eq!(Arrangement::SpaceBetween.arrange(20, &[4, 4]), vec![0, 16]);
    }

    #[test]
    fn row_policy_measures_and_places_children() {
        let constraints = rustmp_foundation::Constraints::new(0, 100, 0, 100);
        let measurables = vec![Measurable::new(10, 20), Measurable::new(15, 30)];
        let result = RowMeasurePolicy::new(Arrangement::SpacedBy(5)).measure(&measurables, constraints);
        assert_eq!(result.width, 30);
        assert_eq!(result.height, 30);
        assert_eq!(result.children[1].x, 15);
    }
}
