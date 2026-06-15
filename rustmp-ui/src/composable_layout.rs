//! 对齐 `androidx.compose.foundation.layout` 的声明式布局组合函数：
//! `Column` / `Row` / `Box` / `Spacer`，以及各自的 `ColumnScope` / `RowScope` / `BoxScope`。
//!
//! 接口形态与 Jetpack Compose 一致：
//!
//! ```ignore
//! Column(Modifier::new(), VerticalArrangement::SpacedBy(4.0), HorizontalAlignment::Start, |scope| {
//!     scope.Item(Modifier::new().height(40.0), || title_bar());
//!     scope.Item(Modifier::new().weight(1.0), || content());
//! });
//! ```
//!
//! 实现策略契合本工程「组合期直接绘制」架构：`content` 先向 Scope 收集每个子项的
//! `Modifier` 与绘制闭包（此时不绘制），收集完毕后按 KMP 的主轴测量与放置算法
//! （`measureMainAxis` + `Arrangement` + 交叉轴 `Alignment` + `weight`）求出每个子项的
//! 相对坐标，再逐个用 `withLayoutOffset` 执行子闭包。子闭包只执行一次，remember/slot
//! 槽位与 restart group 语义不受影响，绘制命令与 `register*` 命中区同步平移。

use rustmp_foundation::{
    Arrangement as MainAxisArrangement, CrossAlignment, LayoutDirection, MainAxisChild,
    measureMainAxis,
};
use rustmp_runtime::prelude::*;
use rustmp_runtime::runtime::LayoutAxis;

use crate::{Alignment, Modifier};

/// 对齐 `Arrangement.Vertical`（Column 主轴排列）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum VerticalArrangement {
    #[default]
    Top,
    Bottom,
    Center,
    SpaceEvenly,
    SpaceBetween,
    SpaceAround,
    SpacedBy(f32),
}

impl VerticalArrangement {
    /// 对齐 `Arrangement.spacedBy`。
    pub fn spacedBy(space: f32) -> Self {
        Self::SpacedBy(space)
    }

    fn to_main_axis(self) -> MainAxisArrangement {
        match self {
            Self::Top => MainAxisArrangement::Start,
            Self::Bottom => MainAxisArrangement::End,
            Self::Center => MainAxisArrangement::Center,
            Self::SpaceEvenly => MainAxisArrangement::SpaceEvenly,
            Self::SpaceBetween => MainAxisArrangement::SpaceBetween,
            Self::SpaceAround => MainAxisArrangement::SpaceAround,
            Self::SpacedBy(space) => MainAxisArrangement::SpacedBy(space.round() as i32),
        }
    }

    fn spacing(self) -> f32 {
        match self {
            Self::SpacedBy(space) => space,
            _ => 0.0,
        }
    }
}

/// 对齐 `Arrangement.Horizontal`（Row 主轴排列）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum HorizontalArrangement {
    #[default]
    Start,
    End,
    Center,
    SpaceEvenly,
    SpaceBetween,
    SpaceAround,
    SpacedBy(f32),
}

impl HorizontalArrangement {
    /// 对齐 `Arrangement.spacedBy`。
    pub fn spacedBy(space: f32) -> Self {
        Self::SpacedBy(space)
    }

    fn to_main_axis(self) -> MainAxisArrangement {
        match self {
            Self::Start => MainAxisArrangement::Start,
            Self::End => MainAxisArrangement::End,
            Self::Center => MainAxisArrangement::Center,
            Self::SpaceEvenly => MainAxisArrangement::SpaceEvenly,
            Self::SpaceBetween => MainAxisArrangement::SpaceBetween,
            Self::SpaceAround => MainAxisArrangement::SpaceAround,
            Self::SpacedBy(space) => MainAxisArrangement::SpacedBy(space.round() as i32),
        }
    }

    fn spacing(self) -> f32 {
        match self {
            Self::SpacedBy(space) => space,
            _ => 0.0,
        }
    }
}

/// 对齐 `Alignment.Horizontal`（Column 交叉轴对齐）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HorizontalAlignment {
    #[default]
    Start,
    CenterHorizontally,
    End,
}

impl HorizontalAlignment {
    fn to_cross(self) -> CrossAlignment {
        match self {
            Self::Start => CrossAlignment::Start,
            Self::CenterHorizontally => CrossAlignment::Center,
            Self::End => CrossAlignment::End,
        }
    }
}

/// 对齐 `Alignment.Vertical`（Row 交叉轴对齐）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VerticalAlignment {
    #[default]
    Top,
    CenterVertically,
    Bottom,
}

impl VerticalAlignment {
    fn to_cross(self) -> CrossAlignment {
        match self {
            Self::Top => CrossAlignment::Start,
            Self::CenterVertically => CrossAlignment::Center,
            Self::Bottom => CrossAlignment::End,
        }
    }
}

/// Scope 中登记的一个子项：布局 `Modifier` + 延迟执行的绘制闭包。
struct LayoutChild<'a> {
    modifier: Modifier,
    content: std::boxed::Box<dyn FnOnce() + 'a>,
}

/// 主轴测量结果：每个子项 `(主轴起点, 主轴尺寸)`。
struct LinearSolution {
    placements: Vec<(f32, f32)>,
}

impl LinearSolution {
    /// 对齐 `RowColumnMeasurePolicy`：先按 weight 分配剩余空间，再交给 Arrangement。
    fn solve(
        children: &[LayoutChild<'_>],
        axis: LayoutAxis,
        container_main: Option<f32>,
        arrangement: MainAxisArrangement,
        spacing: f32,
    ) -> Self {
        let fixed_of = |m: &Modifier| match axis {
            LayoutAxis::Vertical => m.fixedHeight(),
            LayoutAxis::Horizontal => m.fixedWidth(),
        };
        let declared_fixed: f32 = children.iter()
            .filter(|c| c.modifier.weightValue() <= 0.0)
            .map(|c| fixed_of(&c.modifier).unwrap_or(0.0))
            .sum();
        let gaps = spacing * children.len().saturating_sub(1) as f32;
        // 容器有显式主轴尺寸时按该尺寸分配；否则内容自适应（weight 退化为声明尺寸）。
        let main_size = container_main.unwrap_or(declared_fixed + gaps);
        let child_specs: Vec<MainAxisChild> = children.iter().map(|c| {
            let weight = c.modifier.weightValue();
            let size = fixed_of(&c.modifier).unwrap_or(0.0).round() as i32;
            if weight > 0.0 {
                MainAxisChild::weighted(size, weight)
            } else {
                MainAxisChild::fixed(size)
            }
        }).collect();
        let result = measureMainAxis(&child_specs, main_size.round() as i32, arrangement, LayoutDirection::Ltr);
        Self {
            placements: result.positions.into_iter()
                .zip(result.sizes)
                .map(|(pos, size)| (pos as f32, size as f32))
                .collect(),
        }
    }

    /// 交叉轴偏移：子项可用 `Modifier.align` 覆盖容器默认对齐。
    fn cross_offset(
        &self,
        child: &LayoutChild<'_>,
        axis: LayoutAxis,
        container_cross: Option<f32>,
        default: CrossAlignment,
    ) -> f32 {
        let (Some(space), Some(child_size)) = (container_cross, match axis {
            LayoutAxis::Vertical => child.modifier.fixedWidth(),
            LayoutAxis::Horizontal => child.modifier.fixedHeight(),
        }) else { return 0.0 };
        match child.modifier.alignValue().unwrap_or(default) {
            CrossAlignment::Start => 0.0,
            CrossAlignment::Center => ((space - child_size) / 2.0).max(0.0),
            CrossAlignment::End => (space - child_size).max(0.0),
        }
    }
}

/// 执行收集到的子项：按求解结果施加 `(dx, dy)` 偏移，并逐项落地 `Modifier` 装饰。
fn place_children(
    children: Vec<LayoutChild<'_>>,
    solution: &LinearSolution,
    axis: LayoutAxis,
    container_cross: Option<f32>,
    default_cross: CrossAlignment,
) {
    let composer = currentComposer();
    for (child, (main_pos, _main_size)) in children.into_iter().zip(solution.placements.iter().copied()) {
        let cross = solution.cross_offset(&child, axis, container_cross, default_cross);
        let (dx, dy) = match axis {
            LayoutAxis::Vertical => (cross, main_pos),
            LayoutAxis::Horizontal => (main_pos, cross),
        };
        let (mod_dx, mod_dy) = child.modifier.offsetValue();
        composer.withLayoutOffset(dx + mod_dx, dy + mod_dy, || {
            let _ = (child.content)();
        });
    }
}

/// `ColumnScope`：对齐 `androidx.compose.foundation.layout.ColumnScope`。
/// 提供 `weight`/`align` 子项 Modifier 构造与 `Item` 子项登记。
pub struct ColumnScope<'a> {
    children: Vec<LayoutChild<'a>>,
}

impl<'a> ColumnScope<'a> {
    pub fn new() -> Self {
        Self { children: Vec::new() }
    }

    /// 登记一个子项，对齐 KMP 中在 `ColumnScope` 内调用子组合函数并传入 Modifier。
    pub fn Item(&mut self, modifier: Modifier, content: impl FnOnce() + 'a) {
        self.children.push(LayoutChild { modifier, content: std::boxed::Box::new(content) });
    }

    /// 对齐 `ColumnScope.weight(weight, fill)`：按剩余高度比例分配。
    pub fn weight(&self, weight: f32) -> Modifier {
        Modifier::new().weight(weight)
    }

    /// 对齐 `ColumnScope.align(alignment)`：子项在水平方向的对齐。
    pub fn align(&self, alignment: HorizontalAlignment) -> Modifier {
        Modifier::new().align(alignment.to_cross())
    }

    /// 对齐 `Modifier.spacer` / `Spacer`：占据固定高度。
    pub fn Spacer(&mut self, height: f32) {
        self.Item(Modifier::new().height(height), || {});
    }
}

impl Default for ColumnScope<'_> {
    fn default() -> Self {
        Self::new()
    }
}

/// `RowScope`：对齐 `androidx.compose.foundation.layout.RowScope`。
pub struct RowScope<'a> {
    children: Vec<LayoutChild<'a>>,
}

impl<'a> RowScope<'a> {
    pub fn new() -> Self {
        Self { children: Vec::new() }
    }

    /// 登记一个子项。
    pub fn Item(&mut self, modifier: Modifier, content: impl FnOnce() + 'a) {
        self.children.push(LayoutChild { modifier, content: std::boxed::Box::new(content) });
    }

    /// 对齐 `RowScope.weight(weight, fill)`：按剩余宽度比例分配。
    pub fn weight(&self, weight: f32) -> Modifier {
        Modifier::new().weight(weight)
    }

    /// 对齐 `RowScope.align(alignment)`：子项在垂直方向的对齐。
    pub fn align(&self, alignment: VerticalAlignment) -> Modifier {
        Modifier::new().align(alignment.to_cross())
    }

    /// 占据固定宽度。
    pub fn Spacer(&mut self, width: f32) {
        self.Item(Modifier::new().width(width), || {});
    }
}

impl Default for RowScope<'_> {
    fn default() -> Self {
        Self::new()
    }
}

/// 对齐 `androidx.compose.foundation.layout.Column`：
/// 子项自上而下排列，支持 `verticalArrangement` / `horizontalAlignment` 与 `Modifier.weight/align`。
#[allow(non_snake_case)]
#[composable]
pub fn Column<'a>(
    modifier: Modifier,
    verticalArrangement: VerticalArrangement,
    horizontalAlignment: HorizontalAlignment,
    content: impl FnOnce(&mut ColumnScope<'a>),
) {
    let (dx, dy) = modifier.offsetValue();
    composer.withLayoutOffset(dx, dy, || {
        let mut scope = ColumnScope::new();
        content(&mut scope);
        let solution = LinearSolution::solve(
            &scope.children,
            LayoutAxis::Vertical,
            modifier.fixedHeight(),
            verticalArrangement.to_main_axis(),
            verticalArrangement.spacing(),
        );
        place_children(
            scope.children,
            &solution,
            LayoutAxis::Vertical,
            modifier.fixedWidth(),
            horizontalAlignment.to_cross(),
        );
    });
}

/// 对齐 `androidx.compose.foundation.layout.Row`：
/// 子项自左向右排列，支持 `horizontalArrangement` / `verticalAlignment` 与 `Modifier.weight/align`。
#[allow(non_snake_case)]
#[composable]
pub fn Row<'a>(
    modifier: Modifier,
    horizontalArrangement: HorizontalArrangement,
    verticalAlignment: VerticalAlignment,
    content: impl FnOnce(&mut RowScope<'a>),
) {
    let (dx, dy) = modifier.offsetValue();
    composer.withLayoutOffset(dx, dy, || {
        let mut scope = RowScope::new();
        content(&mut scope);
        let solution = LinearSolution::solve(
            &scope.children,
            LayoutAxis::Horizontal,
            modifier.fixedWidth(),
            horizontalArrangement.to_main_axis(),
            horizontalArrangement.spacing(),
        );
        place_children(
            scope.children,
            &solution,
            LayoutAxis::Horizontal,
            modifier.fixedHeight(),
            verticalAlignment.to_cross(),
        );
    });
}

/// `BoxScope`：对齐 `androidx.compose.foundation.layout.BoxScope`。
pub struct BoxScope<'a> {
    children: Vec<LayoutChild<'a>>,
}

impl<'a> BoxScope<'a> {
    pub fn new() -> Self {
        Self { children: Vec::new() }
    }

    /// 登记一个子项。
    pub fn Item(&mut self, modifier: Modifier, content: impl FnOnce() + 'a) {
        self.children.push(LayoutChild { modifier, content: std::boxed::Box::new(content) });
    }

    /// 对齐 `BoxScope.align(alignment)`。
    pub fn align(&self, alignment: Alignment) -> Modifier {
        let cross = match alignment {
            Alignment::TopStart | Alignment::CenterStart | Alignment::BottomStart => CrossAlignment::Start,
            Alignment::TopCenter | Alignment::Center | Alignment::BottomCenter => CrossAlignment::Center,
            Alignment::TopEnd | Alignment::CenterEnd | Alignment::BottomEnd => CrossAlignment::End,
        };
        Modifier::new().align(cross)
    }
}

/// 对齐 `androidx.compose.foundation.layout.Box`：
/// 子项在同一原点叠放；`contentAlignment` 决定子项相对容器的对齐（需子项声明 `Modifier.size`）。
/// 注：Rust 标准库已有 `std::boxed::Box`，故盒式布局命名为 `LayoutBox`
/// （对齐 KMP `Box` 的接口形态：`modifier` / `contentAlignment` / `BoxScope`）。
#[allow(non_snake_case)]
#[composable]
pub fn LayoutBox<'a>(
    modifier: Modifier,
    contentAlignment: Alignment,
    content: impl FnOnce(&mut BoxScope<'a>),
) {
    let (dx, dy) = modifier.offsetValue();
    composer.withLayoutOffset(dx, dy, || {
        let mut scope = BoxScope::new();
        content(&mut scope);
        let (cw, ch) = (modifier.fixedWidth(), modifier.fixedHeight());
        let default_cross = match contentAlignment {
            Alignment::TopStart | Alignment::CenterStart | Alignment::BottomStart => CrossAlignment::Start,
            Alignment::TopCenter | Alignment::Center | Alignment::BottomCenter => CrossAlignment::Center,
            Alignment::TopEnd | Alignment::CenterEnd | Alignment::BottomEnd => CrossAlignment::End,
        };
        let cross_vertical = match contentAlignment {
            Alignment::TopStart | Alignment::TopCenter | Alignment::TopEnd => CrossAlignment::Start,
            Alignment::CenterStart | Alignment::Center | Alignment::CenterEnd => CrossAlignment::Center,
            Alignment::BottomStart | Alignment::BottomCenter | Alignment::BottomEnd => CrossAlignment::End,
        };
        for child in scope.children {
            let (cx, cy) = (cw, ch);
            let child_w = child.modifier.fixedWidth();
            let child_h = child.modifier.fixedHeight();
            let align_h = child.modifier.alignValue().unwrap_or(default_cross);
            let align_v = cross_vertical;
            let ox = match (cx, child_w, align_h) {
                (Some(cx), Some(cw), CrossAlignment::Center) => ((cx - cw) / 2.0).max(0.0),
                (Some(cx), Some(cw), CrossAlignment::End) => (cx - cw).max(0.0),
                _ => 0.0,
            };
            let oy = match (cy, child_h, align_v) {
                (Some(cy), Some(ch), CrossAlignment::Center) => ((cy - ch) / 2.0).max(0.0),
                (Some(cy), Some(ch), CrossAlignment::End) => (cy - ch).max(0.0),
                _ => 0.0,
            };
            let (mdx, mdy) = child.modifier.offsetValue();
            composer.withLayoutOffset(ox + mdx, oy + mdy, || {
                let _ = (child.content)();
            });
        }
    });
}

/// 对齐 `androidx.compose.foundation.layout.Spacer`：在父线性布局中占位。
/// 当脱离线性布局时仅施加 `Modifier.offset` 而不产生绘制。
#[allow(non_snake_case)]
#[composable]
pub fn Spacer(modifier: Modifier) {
    let (dx, dy) = modifier.offsetValue();
    composer.withLayoutOffset(dx, dy, || {});
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustmp_runtime::runtime::{ComposeContext, DrawCmd};

    fn rect(x: f32, y: f32, w: f32, h: f32) {
        currentComposer().draw(DrawCmd::Rect {
            x, y, width: w, height: h, color: [1.0, 0.0, 0.0, 1.0],
        });
    }

    fn render<F: FnOnce()>(content: F) -> Vec<DrawCmd> {
        let ctx = ComposeContext::new();
        let window = ctx.createWindow();
        ctx.recompose(window, |_| content());
        ctx.takeDrawCommands(window).iter()
            .map(|c| c.as_ref().clone()).collect()
    }

    fn rect_pos(cmd: &DrawCmd) -> (f32, f32) {
        match cmd {
            DrawCmd::Rect { x, y, .. } => (*x, *y),
            other => panic!("expected Rect, got {other:?}"),
        }
    }

    #[test]
    fn column_top_and_spaced_by() {
        let cmds = render(|| {
            Column(
                Modifier::new().offset(10.0, 20.0),
                VerticalArrangement::spacedBy(5.0),
                HorizontalAlignment::Start,
                |scope| {
                    scope.Item(Modifier::new().size(100.0, 40.0), || rect(0.0, 0.0, 100.0, 40.0));
                    scope.Item(Modifier::new().size(100.0, 30.0), || rect(0.0, 0.0, 100.0, 30.0));
                },
            );
        });
        assert_eq!(cmds.len(), 2);
        assert_eq!(rect_pos(&cmds[0]), (10.0, 20.0));
        assert_eq!(rect_pos(&cmds[1]), (10.0, 65.0)); // 20 + 40 + 5
    }

    #[test]
    fn row_weights_fill_remaining_main_axis() {
        let cmds = render(|| {
            Row(
                Modifier::new().size(220.0, 20.0).offset(5.0, 8.0),
                HorizontalArrangement::spacedBy(10.0),
                VerticalAlignment::Top,
                |scope| {
                    scope.Item(Modifier::new().width(20.0), || rect(0.0, 0.0, 20.0, 20.0));
                    scope.Item(scope.weight(1.0), || rect(0.0, 0.0, 45.0, 20.0));
                    scope.Item(scope.weight(3.0), || rect(0.0, 0.0, 135.0, 20.0));
                },
            );
        });
        assert_eq!(rect_pos(&cmds[0]), (5.0, 8.0));
        assert_eq!(rect_pos(&cmds[1]), (35.0, 8.0));  // 5 + 20 + 10
        assert_eq!(rect_pos(&cmds[2]), (90.0, 8.0));  // 35 + 45 + 10
    }

    #[test]
    fn column_horizontal_alignment_and_child_align_override() {
        let cmds = render(|| {
            Column(
                Modifier::new().size(200.0, 100.0),
                VerticalArrangement::Top,
                HorizontalAlignment::CenterHorizontally,
                |scope| {
                    scope.Item(Modifier::new().size(40.0, 20.0), || rect(0.0, 0.0, 40.0, 20.0));
                    scope.Item(
                        scope.align(HorizontalAlignment::End).size(40.0, 20.0),
                        || rect(0.0, 0.0, 40.0, 20.0),
                    );
                },
            );
        });
        assert_eq!(rect_pos(&cmds[0]), (80.0, 0.0));  // (200-40)/2
        assert_eq!(rect_pos(&cmds[1]), (160.0, 20.0)); // 200-40
    }

    #[test]
    fn row_space_between_and_vertical_alignment() {
        let cmds = render(|| {
            Row(
                Modifier::new().size(100.0, 60.0),
                HorizontalArrangement::SpaceBetween,
                VerticalAlignment::CenterVertically,
                |scope| {
                    scope.Item(Modifier::new().size(10.0, 20.0), || rect(0.0, 0.0, 10.0, 20.0));
                    scope.Item(Modifier::new().size(10.0, 20.0), || rect(0.0, 0.0, 10.0, 20.0));
                },
            );
        });
        assert_eq!(rect_pos(&cmds[0]), (0.0, 20.0));  // (60-20)/2
        assert_eq!(rect_pos(&cmds[1]), (90.0, 20.0)); // 100-10
    }

    #[test]
    fn column_and_row_nest() {
        let cmds = render(|| {
            Column(Modifier::new().offset(1.0, 2.0), VerticalArrangement::Top, HorizontalAlignment::Start, |scope| {
                scope.Item(Modifier::new().height(40.0), || {
                    Row(Modifier::new(), HorizontalArrangement::Start, VerticalAlignment::Top, |rs| {
                        rs.Item(Modifier::new().width(30.0), || rect(0.0, 0.0, 30.0, 10.0));
                        rs.Item(Modifier::new().width(20.0), || rect(0.0, 0.0, 20.0, 10.0));
                    });
                });
                scope.Item(Modifier::new().height(10.0), || rect(0.0, 0.0, 100.0, 10.0));
            });
        });
        assert_eq!(rect_pos(&cmds[0]), (1.0, 2.0));
        assert_eq!(rect_pos(&cmds[1]), (31.0, 2.0));
        assert_eq!(rect_pos(&cmds[2]), (1.0, 42.0));
    }

    #[test]
    fn width_only_spacer_does_not_shift_center_vertically_children() {
        // 回归：地址栏里 width-only 占位曾被当成高度 0 居中，导致内层搜索框整体下移 20px。
        let cmds = render(|| {
            Row(
                Modifier::new().size(400.0, 40.0),
                HorizontalArrangement::Start,
                VerticalAlignment::CenterVertically,
                |scope| {
                    scope.Item(Modifier::new().width(138.0), || {});
                    scope.Item(Modifier::new().width(236.0), || {
                        Row(
                            Modifier::new().size(236.0, 40.0),
                            HorizontalArrangement::End,
                            VerticalAlignment::CenterVertically,
                            |scope| {
                                scope.Item(Modifier::new().size(220.0, 28.0), || {
                                    rect(0.0, 0.0, 220.0, 28.0);
                                });
                                scope.Item(Modifier::new().width(16.0), || {});
                            },
                        );
                    });
                },
            );
        });
        assert_eq!(cmds.len(), 1);
        assert_eq!(rect_pos(&cmds[0]), (138.0, 6.0)); // (40-28)/2，而非多出 (40-0)/2
    }

    #[test]
    fn box_content_alignment_and_nested_offset() {
        let cmds = render(|| {
            LayoutBox(Modifier::new().size(100.0, 60.0), Alignment::Center, |scope| {
                scope.Item(Modifier::new().size(20.0, 20.0), || rect(0.0, 0.0, 20.0, 20.0));
            });
        });
        assert_eq!(rect_pos(&cmds[0]), (40.0, 20.0)); // ((100-20)/2, (60-20)/2)
    }

    #[test]
    fn column_offset_also_shifts_hit_regions() {
        let ctx = ComposeContext::new();
        let window = ctx.createWindow();
        ctx.recompose(window, |_| {
            Column(Modifier::new().offset(10.0, 20.0), VerticalArrangement::Top, HorizontalAlignment::Start, |scope| {
                scope.Item(Modifier::new().size(50.0, 30.0), || {
                    currentComposer().registerHit(0.0, 0.0, 50.0, 30.0, || {});
                });
            });
        });
        use rustmp_runtime::runtime::interaction as hit;
        assert!(hit::containsHit(window, 20.0, 30.0)); // [10,60)×[20,50)
        assert!(!hit::containsHit(window, 5.0, 10.0));
    }
}
