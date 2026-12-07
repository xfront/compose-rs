//! 真正的虚拟列表 — `LazyColumn` / `LazyRow` / `LazyGrid`。
//!
//! 与 `ListView`（全量组合 + 视口平移）不同，本控件**只组合可见区间内的 item**：
//! 组合期根据滚动偏移算出 `[first, last]`，用 `emit_keyed_scope(index)` 发射这些项，
//! 前后各放一个 `Spacer` 占位（`first * item_extent` / `(count - last) * item_extent`），
//! 使滚动容器总尺寸恒为 `count * item_extent`，滚动条比例与_offset 钳制照常工作。
//!
//! 约束：item 高度/宽度**固定**为 `item_extent`（对齐 Flutter `item_extent` 构造器）。
//! 引擎不能在 measure 期组合（RUNTIME RefCell 重入），故暂不支持可变高度 item 的
//! 按需组合；需要可变高度时请用 `ListView`（全量组合）。
//!
//! 选中语义：与 `List`/`ListView` 一致——传入 `MutableState<usize>`，点击整行
//! （含 padding/留白）即选中，选中行以 M3 `secondary_container` 高亮。
//!
//! 状态身份：每个可见 item 经 `emit_keyed_scope(index)` 发射，滚动离开再回来时
//! item 内部 `remember` 会重建（keyed 语义：视口外即 dispose），与 Jetpack Compose
//! `LazyColumn` 的「离开视口释放」一致。
//!
//! 滚动容器身份、几何与「矩形命中 / 焦点滚入视口」由 [`LazyListHandle`] 统一负责，
//! 调用方（含 raw 输入层）只持有句柄，不需要自己保存 `NodeRef` 或行高。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use compose::foundation::Color;
use compose::layout::{
    Alignment, Arrangement, CrossAxisAlignment, Modifier, NodeRef, Policy, Spacer, add_node,
    invalidate_draw_node, node_abs_rect, scroll_by, scroll_metrics, with_content_scope,
};
use compose::material::theme_colors;
use compose::runtime::{
    MutableState, add_frame_driver, disposable_effect, emit_keyed_scope, mutable_state_of, remember,
    remove_frame_driver, with_runtime,
};

use super::advanced::{HorizontalScroll, VerticalScroll};

/// 视口外额外组合的 item 数（减少快速滚动时的空白闪烁）。
const OVERSCAN: usize = 2;

// ══════════════════════════ 活跃列表句柄 ══════════════════════════

/// 虚拟列表的只读句柄：把「滚动容器节点 + 单元格尺寸 + 列数」封装在控件内部。
/// raw 输入层用它做框选命中 / 焦点滚动，无需自己管理 `NodeRef` 或 extent。
#[derive(Clone)]
pub struct LazyListHandle {
    node: NodeRef,
    extent: f32,
    columns: usize,
}

compose::node_data! {
    /// 虚拟列表把自身句柄挂在滚动容器节点上；隐藏标签页里的列表尺寸为 0，不会被选中。
    ACTIVE_LAZY: LazyListHandle;
}

/// 当前可见虚拟列表的句柄；没有可见列表（或标签页被隐藏）时返回 `None`。
pub fn active_lazy() -> Option<LazyListHandle> {
    let h = with_runtime(|rt| {
        rt.all_nodes().fold(None, |acc: Option<LazyListHandle>, n| {
            n.data(&ACTIVE_LAZY)
                .map(|g| g.clone())
                .or(acc)
        })
    })?;
    let (_, _, w, height) = node_abs_rect(h.node.clone());
    (w > 0.0 && height > 0.0).then_some(h)
}

impl LazyListHandle {
    fn register(self) {
        self.node.put_data(&ACTIVE_LAZY, self.clone());
    }

    /// 列表可视矩形（窗口逻辑坐标）。
    pub fn rect(&self) -> (f32, f32, f32, f32) {
        node_abs_rect(self.node.clone())
    }

    /// 滚动度量 `(offset, content_size, viewport)`。
    pub fn metrics(&self) -> Option<(f32, f32, f32)> {
        scroll_metrics(self.node.clone())
    }

    /// 请求重绘（框选矩形变化时）。
    pub fn invalidate(&self) {
        invalidate_draw_node(self.node.clone());
    }

    /// 当前单元格尺寸 `(宽, 高)`；列表视图列数为 1，即整行宽。
    fn cell_size(&self) -> (f32, f32) {
        let (_, _, w, _) = node_abs_rect(self.node.clone());
        let cols = self.columns.max(1);
        (w / cols as f32, self.extent)
    }

    /// 返回与矩形相交的 item 索引（只遍历视口内的行/格）。
    pub fn items_in_rect(&self, rect: (f32, f32, f32, f32), count: usize) -> Vec<usize> {
        let Some((off, _, _)) = self.metrics() else { return Vec::new() };
        let (lx, ly, _, lh) = self.rect();
        let (cw, ch) = self.cell_size();
        let cols = self.columns.max(1);
        let rows = count.div_ceil(cols);
        let hit = |x0: f32, y0: f32, x1: f32, y1: f32| {
            rect.0 < x1 && x0 < rect.2 && rect.1 < y1 && y0 < rect.3
        };
        let first = (off / ch).floor().max(0.0) as usize;
        let last = ((off + lh) / ch).ceil() as usize + 1;
        let mut out = Vec::new();
        for r in first..rows.min(last) {
            for c in 0..cols {
                let i = r * cols + c;
                if i >= count {
                    break;
                }
                let x0 = lx + c as f32 * cw;
                let y0 = ly + r as f32 * ch - off;
                if hit(x0, y0, x0 + cw, y0 + ch) {
                    out.push(i);
                }
            }
        }
        out
    }

    /// 把索引所在行滚进视口，返回是否真的执行了滚动。
    pub fn scroll_index_into_view(&self, index: usize) -> bool {
        let Some((off, content, view)) = self.metrics() else { return false };
        if view <= 0.0 || content <= 0.0 {
            return false;
        }
        let cols = self.columns.max(1);
        let top = (index / cols) as f32 * self.extent;
        let h = self.extent;
        if top < off {
            scroll_by(self.node.clone(), top - off - h * 0.5);
            true
        } else if top + h > off + view {
            scroll_by(self.node.clone(), top + h - off - view + h * 0.5);
            true
        } else {
            false
        }
    }
}

// ══════════════════════════ LazyColumn / LazyRow ══════════════════════════

/// 纵向虚拟列表。只组合可见项，item 高度固定 `item_extent`。
///
/// - `count`：item 总数（可非常大，如 100000）。
/// - `selected`：选中项索引；点击整行即 `set(index)`，选中行以 M3 `secondary_container` 高亮。
/// - `item_extent`：每项固定高度（含 padding）；占位与滚动条据此计算。
/// - `item`：按索引组合单个 item 内容，经 keyed scope 隔离状态。
#[compose::composable]
pub fn LazyColumn(
    modifier: Modifier,
    count: usize,
    selected: MutableState<usize>,
    item_extent: f32,
    item: impl Fn(usize) + 'static,
) -> NodeRef {
    lazy_list(true, modifier, count, 1, selected, item_extent, item, true)
}

/// 横向虚拟列表。只组合可见项，item 宽度固定 `item_extent`，选中语义同 [`LazyColumn`]。
#[compose::composable]
pub fn LazyRow(
    modifier: Modifier,
    count: usize,
    selected: MutableState<usize>,
    item_extent: f32,
    item: impl Fn(usize) + 'static,
) -> NodeRef {
    lazy_list(false, modifier, count, 1, selected, item_extent, item, true)
}

fn lazy_list(
    vertical: bool,
    modifier: Modifier,
    count: usize,
    columns: usize,
    selected: MutableState<usize>,
    item_extent: f32,
    item: impl Fn(usize) + 'static,
    row_highlight: bool,
) -> NodeRef {
    let extent = item_extent.max(1.0);
    // item_extent 会在重组之间改变（列表 ↔ 网格视图切换）：帧驱动被 remember 固定、只建
    // 一次，若按值捕获 extent 就会永远用旧值算 first / 视口行数，导致切换视图后占位高度
    // 用新 extent、起始行用旧 extent 计算，顶部出现空白带。用共享 cell 每轮刷新供驱动读取。
    let extent_cell = remember(|| Rc::new(Cell::new(extent)));
    extent_cell.set(extent);
    let first_state = remember(|| mutable_state_of(0usize));
    // 视口内 item 行数：可观察状态。首帧组合期读到节点高度为 0，只能兜底组合少量行；
    // 帧驱动测出真实高度后回填本状态，触发重组补足行数。
    let vp_state = remember(|| mutable_state_of(0usize));
    let id_cell = remember(|| Rc::new(RefCell::new(None::<NodeRef>)));
    // content 会被重组反复调用（Fn），item 是一次性移入的闭包；用 Rc 共享以克隆。
    let item: Rc<dyn Fn(usize)> = Rc::new(item);
    let id_cell_for_content = id_cell.clone();

    let content = move || {
        let first = first_state.get();
        let start = first.saturating_sub(OVERSCAN);
        // viewport 项数：优先用帧驱动回填的可观察值（测得真实尺寸后即可靠）；
        // 尚未回填时组合期直接读一次节点尺寸兜底；节点还没建好则给保守初值。
        let viewport_items = {
            let from_state = vp_state.get();
            if from_state > 0 {
                from_state
            } else if let Some(id) = id_cell_for_content.borrow().clone() {
                with_runtime(|rt| {
                    let __n_h = id.clone();
                    let n = __n_h.borrow();
                    let vp = if vertical { n.height } else { n.width };
                    (vp / extent).ceil() as usize
                })
            } else {
                8 // 首帧节点尚未落位，先组合一批兜底
            }
        };
        let visible = viewport_items.max(1) + OVERSCAN * 2;
        let end = (start + visible).min(count);

        // 前置占位：维持总高度，保证滚动条 / offset 钳制正确。
        if start > 0 {
            spacer_before(start, extent, vertical);
        }
        // 只组合可见区间内的 item，每个用 keyed scope 隔离状态。
        let sel_now = selected.get();
        for i in start..end {
            let item_c = item.clone();
            let sel_c = selected;
            emit_keyed_scope(i as u64, move || {
                let inner = item_c.clone();
                let colors = theme_colors();
                // 整行节点：M3 选中高亮 + on_click 设选中（点击 padding/留白亦归属本行）。
                // 网格不由整行铺底：一行有多格，选中语义属于单元格；整行高亮会在
                // 最后一行「凑不满列数」的空位上露出一块没有内容的底色。
                let base = if vertical {
                    Modifier::new().fill_max_width().height(extent)
                } else {
                    Modifier::new().fill_max_height().width(extent)
                };
                let row_bg = if row_highlight && i == sel_now {
                    colors.secondary_container
                } else {
                    compose::foundation::Color::TRANSPARENT
                };
                let row = add_node(
                    compose::layout::Policy::Box(if vertical {
                        compose::layout::Alignment::TopStart
                    } else {
                        compose::layout::Alignment::CenterStart
                    }),
                    base.background(row_bg, 0.0),
                );
                with_runtime(|rt| {
                    row.clone().borrow_mut().on_click = Some(Box::new(move || sel_c.set(i)));
                });
                with_content_scope(row, move || inner(i));
            });
        }
        if end < count {
            spacer_after(count - end, extent, vertical);
        }
    };

    let id = if vertical {
        VerticalScroll(modifier, Arrangement::Start, CrossAxisAlignment::Stretch, content)
    } else {
        HorizontalScroll(modifier, Arrangement::Start, CrossAxisAlignment::Center, content)
    };
    *id_cell.borrow_mut() = Some(id.clone());

    // 帧驱动：从真实滚动节点同步 offset → 计算 first，仅在变化时 set（相同值 state 会跳过重组）。
    let first_c = first_state;
    let vp_c = vp_state;
    let id_c = id_cell.clone();
    let extent_c = extent_cell.clone();
    let register_id = id_cell.clone();
    let drv = remember(|| {
        add_frame_driver(move || {
            let Some(id) = id_c.borrow().clone() else { return };
            // 每帧读最新 extent：视图切换改变 item_extent 后，first / 视口行数随之更新。
            let extent = extent_c.get();
            let (offset, vp) = with_runtime(|rt| {
                let __n_h = id.clone();
                let n = __n_h.borrow();
                let off = n.scroll.as_ref().map(|s| s.offset).unwrap_or(0.0);
                let size = if vertical { n.height } else { n.width };
                (off, size)
            });
            let first = (offset / extent) as usize;
            first_c.set(first);
            // 回填真实视口行数：0→真实 的跳变触发 content 重组，补足首帧漏组合的行；
            // 相同值 set 会跳过重组，故测好后不再抖动。
            let vp_items = (vp / extent).ceil() as usize;
            if vp_items > 0 {
                vp_c.set(vp_items);
            }
            // 注册当前可见列表：隐藏标签页 rect 为 0，不会抢占。
            if let Some(node) = register_id.borrow().clone() {
                let (_, _, w, h) = node_abs_rect(node.clone());
                if w > 0.0 && h > 0.0 {
                    LazyListHandle { node, extent, columns }.register();
                }
            }
        })
    });
    disposable_effect(0).on_dispose(move || remove_frame_driver(drv));

    id
}

fn spacer_before(n: usize, extent: f32, vertical: bool) {
    let m = if vertical {
        Modifier::new().fill_max_width().height(n as f32 * extent)
    } else {
        Modifier::new().fill_max_height().width(n as f32 * extent)
    };
    Spacer(m);
}

fn spacer_after(n: usize, extent: f32, vertical: bool) {
    spacer_before(n, extent, vertical)
}

// ══════════════════════════ LazyGrid ══════════════════════════

/// 纵向虚拟网格：把 `count` 个单元格按 `columns` 列排布，只组合可见行。
///
/// 与「用 `LazyColumn` 手动把多行打包成一行」相比，列数、单元格几何、滚动条长度
/// 与命中计算都由控件统一管理；调用方只提供单个单元格的内容。
///
/// - `count`：单元格总数。
/// - `columns`：每行单元格数。
/// - `selected`：选中项索引；点击整格即 `set(index)`。
/// - `cell_size`：`(单元格宽, 单元格高)`，高同时作为虚拟行的 extent。
/// - `item`：按索引组合单个单元格内容。
#[compose::composable]
pub fn LazyGrid(
    modifier: Modifier,
    count: usize,
    columns: usize,
    selected: MutableState<usize>,
    cell_size: (f32, f32),
    item: impl Fn(usize) + 'static,
) -> NodeRef {
    let cols = columns.max(1);
    let (cell_w, cell_h) = cell_size;
    let rows = count.div_ceil(cols);
    let item: Rc<dyn Fn(usize)> = Rc::new(item);
    let sel = selected;

    let emit_row = move |r: usize| {
        let base = r * cols;
        let row = add_node(
            Policy::Row {
                arrangement: Arrangement::Start,
                cross: CrossAxisAlignment::Start,
            },
            Modifier::new().fill_max_width().height(cell_h),
        );
        let item = item.clone();
        with_content_scope(row, move || {
            // 每行始终发射 cols 个等权格子；不足的列用无内容占位补齐。
            // 这样满行把剩余宽度摊到列间距，末行剩余格子仍保持同样宽度，
            // 且与 items_in_rect 的「整行/列数」命中计算一致。
            for c in 0..cols {
                let i = base + c;
                let cell = add_node(
                    Policy::Box(Alignment::TopStart),
                    Modifier::new().weight(1.0, true).min_width(cell_w).height(cell_h),
                );
                if i >= count {
                    continue;
                }
                let inner = item.clone();
                let s = sel;
                with_runtime(|rt| {
                    cell.clone().borrow_mut().on_click = Some(Box::new(move || s.set(i)));
                });
                with_content_scope(cell, move || inner(i));
            }
        });
    };

    lazy_list(true, modifier, rows, cols, selected, cell_h, emit_row, false)
}
