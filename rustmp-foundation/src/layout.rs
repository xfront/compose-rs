//! 对齐 `androidx.compose.foundation.layout` 的纯布局算术（不含 Placeable / Subcomposition）。
//!
//! 这里只实现 Row/Column 主轴上的尺寸分配与位置计算，供上层测量策略复用，
//! 与 KMP `Arrangement.kt` / `RowColumnMeasurePolicy.kt` 的数值语义保持一致。

use crate::shape::LayoutDirection;

/// 主轴排列方式，对齐 `Arrangement.HorizontalOrVertical` 的常用实现。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrangement {
    /// 靠主轴起点。
    Start,
    /// 靠主轴终点。
    End,
    /// 居中。
    Center,
    /// 首尾及相邻项之间等距。
    SpaceEvenly,
    /// 仅相邻项之间等距。
    SpaceBetween,
    /// 首尾间距为相邻项间距的一半。
    SpaceAround,
    /// 相邻项固定间距（可为负，表示重叠）。
    SpacedBy(i32),
}

impl Arrangement {
    /// 对齐 `Arrangement.spacing`：相邻项之间的固定间距。
    pub fn spacing(self) -> i32 {
        match self {
            Arrangement::SpacedBy(space) => space,
            _ => 0,
        }
    }

    /// 对齐 `Density.arrange`：返回每个子项相对主轴起点的位置（像素，四舍五入）。
    pub fn arrange(
        self,
        total_size: i32,
        sizes: &[i32],
        layoutDirection: LayoutDirection,
    ) -> Vec<i32> {
        let mut out = vec![0i32; sizes.len()];
        if sizes.is_empty() {
            return out;
        }
        let consumed: i32 = sizes.iter().sum();
        let reverse = layoutDirection == LayoutDirection::Rtl;
        let order: Vec<usize> = if reverse {
            (0..sizes.len()).rev().collect()
        } else {
            (0..sizes.len()).collect()
        };
        let mut current = 0.0f32;
        match self {
            Arrangement::Start | Arrangement::SpacedBy(_) => {
                let space = self.spacing() as f32;
                if reverse {
                    current = (total_size - consumed) as f32 - space * (sizes.len() - 1) as f32;
                }
                for index in order {
                    out[index] = current.round() as i32;
                    current += sizes[index] as f32 + space;
                }
            }
            Arrangement::End => {
                if !reverse {
                    current = (total_size - consumed) as f32;
                }
                for index in order {
                    out[index] = current.round() as i32;
                    current += sizes[index] as f32;
                }
            }
            Arrangement::Center => {
                current = (total_size - consumed) as f32 / 2.0;
                for index in order {
                    out[index] = current.round() as i32;
                    current += sizes[index] as f32;
                }
            }
            Arrangement::SpaceEvenly => {
                let gap = (total_size - consumed) as f32 / (sizes.len() as f32 + 1.0);
                current = gap;
                for index in order {
                    out[index] = current.round() as i32;
                    current += sizes[index] as f32 + gap;
                }
            }
            Arrangement::SpaceBetween => {
                let gaps = (sizes.len() - 1).max(1) as f32;
                let gap = (total_size - consumed) as f32 / gaps;
                if reverse && sizes.len() == 1 {
                    current = gap;
                }
                for index in order {
                    out[index] = current.round() as i32;
                    current += sizes[index] as f32 + gap;
                }
            }
            Arrangement::SpaceAround => {
                let gap = (total_size - consumed) as f32 / sizes.len() as f32;
                current = gap / 2.0;
                for index in order {
                    out[index] = current.round() as i32;
                    current += sizes[index] as f32 + gap;
                }
            }
        }
        out
    }
}

/// Row/Column 主轴上的子项输入（对齐 `RowColumnMeasurePolicy` 的 weight 处理）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MainAxisChild {
    /// 无 weight 时的固定尺寸（像素）。
    pub size: i32,
    /// 权重；大于 0 时按剩余空间比例分配。
    pub weight: f32,
}

impl MainAxisChild {
    pub fn fixed(size: i32) -> Self {
        Self { size, weight: 0.0 }
    }

    pub fn weighted(size: i32, weight: f32) -> Self {
        Self { size, weight: weight.max(0.0) }
    }
}

/// 主轴测量结果：每个子项最终尺寸与位置。
#[derive(Clone, Debug, PartialEq)]
pub struct MainAxisMeasureResult {
    pub sizes: Vec<i32>,
    pub positions: Vec<i32>,
    pub used: i32,
}

/// 对齐 `RowColumnMeasurePolicy` 的主轴测量：先分配 weight，再交给 `Arrangement`。
pub fn measureMainAxis(
    children: &[MainAxisChild],
    available: i32,
    arrangement: Arrangement,
    layoutDirection: LayoutDirection,
) -> MainAxisMeasureResult {
    let fixed: i32 = children.iter().filter(|child| child.weight <= 0.0).map(|child| child.size).sum();
    let weightSum: f32 = children.iter().map(|child| child.weight).sum();
    let spacing = if weightSum > 0.0 {
        arrangement.spacing() * (children.len().saturating_sub(1)) as i32
    } else {
        0
    };
    let remaining = (available - fixed - spacing).max(0) as f32;
    let sizes: Vec<i32> = children
        .iter()
        .map(|child| {
            if child.weight > 0.0 && weightSum > 0.0 {
                (remaining * child.weight / weightSum).round() as i32
            } else {
                child.size
            }
        })
        .collect();
    let positions = arrangement.arrange(available, &sizes, layoutDirection);
    let used = sizes.iter().sum::<i32>() + spacing;
    MainAxisMeasureResult { sizes, positions, used }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrangement_matches_kmp_distributions() {
        let sizes = [10, 20, 30];
        assert_eq!(Arrangement::Start.arrange(100, &sizes, LayoutDirection::Ltr), vec![0, 10, 30]);
        assert_eq!(Arrangement::End.arrange(100, &sizes, LayoutDirection::Ltr), vec![40, 50, 70]);
        assert_eq!(Arrangement::Center.arrange(100, &sizes, LayoutDirection::Ltr), vec![20, 30, 50]);
        assert_eq!(Arrangement::SpaceEvenly.arrange(100, &sizes, LayoutDirection::Ltr), vec![10, 30, 60]);
        assert_eq!(Arrangement::SpaceBetween.arrange(100, &sizes, LayoutDirection::Ltr), vec![0, 30, 70]);
        assert_eq!(Arrangement::SpaceAround.arrange(100, &sizes, LayoutDirection::Ltr), vec![7, 30, 63]);
        assert_eq!(
            Arrangement::SpacedBy(5).arrange(100, &sizes, LayoutDirection::Ltr),
            vec![0, 15, 40]
        );
    }

    #[test]
    fn arrangement_respects_rtl() {
        let sizes = [10, 20];
        assert_eq!(Arrangement::Start.arrange(100, &sizes, LayoutDirection::Rtl), vec![90, 70]);
        assert_eq!(Arrangement::End.arrange(100, &sizes, LayoutDirection::Rtl), vec![20, 0]);
    }

    #[test]
    fn weights_share_remaining_main_axis_space() {
        let children = [
            MainAxisChild::fixed(20),
            MainAxisChild::weighted(0, 1.0),
            MainAxisChild::weighted(0, 3.0),
        ];
        let result = measureMainAxis(&children, 220, Arrangement::SpacedBy(10), LayoutDirection::Ltr);
        assert_eq!(result.sizes, vec![20, 45, 135]);
        assert_eq!(result.used, 220);
        assert_eq!(result.positions, vec![0, 30, 85]);
    }
}
