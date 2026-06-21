//! Material3 滚动条控件：对齐 `androidx.compose.material3.Scrollbar` 的同步近似。
//!
//! 滚动条的 UI 显示与交互状态全部内聚在传入的 [`ScrollState`] 中
//! （由 `rememberScrollState()` 持有，跨重组存活）；控件只读取
//! `ScrollIndicatorState` 绘制轨道 / 滑块，并用 `EventModifier` 自登记
//! 拖拽 / 轨道跳段交互。story 不再用 thread_local 在组合期与事件期之间传几何。

use rustmp_foundation::{ScrollIndicatorState, ScrollState};
use rustmp_runtime::prelude::{Color, composable, currentComposer, PointerInputEvent, PointerPhase};
use rustmp_ui::EventModifier;

use crate::theme::{ColorScheme, currentColorScheme};

/// 滚动条方向。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollbarOrientation {
    Vertical,
    Horizontal,
}

/// 由 `ScrollIndicatorState` 计算滑块几何（轨道内比例位置 / 尺寸）。
///
/// 对齐 KMP `Scrollbar.kt` 的 thumb 计算：滑块长度正比于 viewport/content，
/// 位置正比于 scrollOffset / (content - viewport)。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThumbGeometry {
    /// 轨道起点（纵向为 y，横向为 x，绝对坐标）。
    pub trackStart: f32,
    /// 轨道长度（纵向为 h，横向为 w）。
    pub trackLength: f32,
    /// 滑块起点（绝对坐标）。
    pub thumbStart: f32,
    /// 滑块长度。
    pub thumbLength: f32,
}

/// 计算滑块几何（纯函数）。`indicator.fraction()` 为滚动进度 0..1。
pub fn thumbGeometry(
    indicator: &ScrollIndicatorState,
    trackStart: f32,
    trackLength: f32,
) -> ThumbGeometry {
    let range = (indicator.contentSize - indicator.viewportSize).max(0.0);
    let viewport = indicator.viewportSize.max(0.0);
    let thumbLength = if range <= 0.0 || viewport <= 0.0 {
        trackLength
    } else {
        ((viewport / (viewport + range)) * trackLength).max(12.0).min(trackLength)
    };
    let travel = (trackLength - thumbLength).max(0.0);
    let thumbStart = trackStart + indicator.fraction() * travel;
    ThumbGeometry { trackStart, trackLength, thumbStart, thumbLength }
}

/// 按下位置分类：命中滑块保持原位，命中上下轨道则使滑块中心对齐点击处。
enum ScrollbarPress {
    Thumb,
    Track(f32),
}

/// 通用纵向滚动条按下判定（主轴绝对坐标）。`thumbOffset` 为滑块相对 `trackStart` 的偏移。
/// 超出轨道上下边界返回 `None`；滑块附近含 ±2px 容差。
fn scrollbarPressAt(
    y: f32,
    trackStart: f32,
    trackLength: f32,
    thumbLength: f32,
    thumbOffset: f32,
) -> Option<ScrollbarPress> {
    if y < trackStart - 2.0 || y > trackStart + trackLength + 2.0 {
        return None;
    }
    let travel = (trackLength - thumbLength).max(0.0);
    let offset = thumbOffset.clamp(0.0, travel);
    let thumbStart = trackStart + offset;
    if y >= thumbStart - 2.0 && y <= thumbStart + thumbLength + 2.0 {
        Some(ScrollbarPress::Thumb)
    } else {
        Some(ScrollbarPress::Track(
            (y - trackStart - thumbLength / 2.0).clamp(0.0, travel),
        ))
    }
}

/// 由指针 y 计算按下后的滑块起点偏移（相对 `trackStart`，夹在 `[0, travel]`）。
/// 供 `Scrollbar` 控件与宿主自绘滚动条共用，避免两套命中/跳段语义漂移。
pub fn scrollbarThumbOffsetAt(
    y: f32,
    trackStart: f32,
    trackLength: f32,
    thumbLength: f32,
    thumbOffset: f32,
) -> Option<f32> {
    let travel = (trackLength - thumbLength).max(0.0);
    match scrollbarPressAt(y, trackStart, trackLength, thumbLength, thumbOffset)? {
        ScrollbarPress::Thumb => Some(thumbOffset.clamp(0.0, travel)),
        ScrollbarPress::Track(next) => Some(next),
    }
}

/// 通用纵向滚动条拖动/点击会话：按下时由 [`scrollbarHit`] 创建，
/// 指针移动时 `scrollAt(y)` 换算为滚动位置（行/项，由 `range` 表达）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollbarDrag {
    /// 按下时的主轴坐标（锚点）。
    pub startY: f32,
    /// 按下后落地的滚动位置（命中滑块即当前值，命中轨道为跳段目标）。
    pub startScroll: usize,
    pub trackH: f32,
    pub thumbH: f32,
    pub range: usize,
}

impl ScrollbarDrag {
    /// 指针移动到 `y` 时对应的滚动位置，夹在 `[0, range]`。
    pub fn scrollAt(&self, y: f32) -> usize {
        let travel = (self.trackH - self.thumbH).max(1.0);
        let delta = (y - self.startY) / travel * self.range as f32;
        (self.startScroll as i32 + delta.round() as i32)
            .clamp(0, self.range as i32) as usize
    }
}

/// 通用纵向滚动条命中：命中滑块保持当前滚动，命中上下轨道使滑块中心对齐点击处，
/// 返回的会话可立即应用 `scrollAt(y)` 并继续拖动。超出轨道范围返回 `None`。
pub fn scrollbarHit(
    y: f32,
    trackY: f32,
    trackH: f32,
    thumbH: f32,
    range: usize,
    scroll: usize,
) -> Option<ScrollbarDrag> {
    let travel = (trackH - thumbH).max(0.0);
    let current = if range == 0 {
        0.0
    } else {
        scroll.min(range) as f32 / range as f32 * travel
    };
    let target = match scrollbarPressAt(y, trackY, trackH, thumbH, current)? {
        ScrollbarPress::Thumb => scroll.min(range),
        ScrollbarPress::Track(next) => {
            if travel <= 0.0 {
                0
            } else {
                (next / travel * range as f32)
                    .round()
                    .clamp(0.0, range as f32) as usize
            }
        }
    };
    Some(ScrollbarDrag {
        startY: y,
        startScroll: target,
        trackH,
        thumbH,
        range,
    })
}

/// Win11 细滚动条的视觉参数：静止时 4px 淡色细条，悬停/拖动时加粗到 8px 并加深滑块，
/// 右缘固定不动（加粗向左扩展），因此命中区右边界稳定。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThinScrollbarVisual {
    pub x: f32,
    pub width: f32,
    pub trackY: f32,
    pub trackH: f32,
    pub thumbY: f32,
    pub thumbH: f32,
    pub trackColor: Color,
    pub thumbColor: Color,
}

/// 计算细滚动条视觉（宿主自绘滚动条复用）。`barRight` 为轨道右缘 x，`active` 表示悬停或拖动中。
pub fn thinScrollbarVisual(
    barRight: f32,
    trackY: f32,
    trackH: f32,
    thumbH: f32,
    range: usize,
    scroll: usize,
    active: bool,
    c: &ColorScheme,
) -> ThinScrollbarVisual {
    let width = if active { 8.0 } else { 4.0 };
    let travel = (trackH - thumbH).max(0.0);
    let thumbY = if range == 0 {
        trackY
    } else {
        trackY + scroll.min(range) as f32 / range as f32 * travel
    };
    ThinScrollbarVisual {
        x: barRight - width,
        width,
        trackY,
        trackH,
        thumbY,
        thumbH,
        trackColor: c.surfaceVariant,
        thumbColor: if active { c.onSurfaceVariant } else { c.outline },
    }
}

/// Material3 滚动条：绘制轨道 + 滑块，并用 `EventModifier.pointerInput` 自登记
/// 「滑块拖拽 / 轨道点击跳段」交互，直接写回 `ScrollState`。
///
/// `viewport` 为可滚动视口矩形 `(x, y, width, height)`；`barWidth` 为滚动条厚度；
/// 控件吸附到视口尾部（纵向右侧 / 横向底部）。
#[composable]
pub fn Scrollbar(
    state: ScrollState,
    viewport: (f32, f32, f32, f32),
    barWidth: f32,
    orientation: ScrollbarOrientation,
) {
    let (vx, vy, vw, vh) = viewport;
    let indicator = state.scrollIndicatorState();
    let range = (indicator.contentSize - indicator.viewportSize).max(0.0);
    if range <= 0.0 {
        return;
    }
    let scheme = currentColorScheme();
    let composer = currentComposer();

    // 几何随 ScrollState hoist：事件期命中 / 滚轮域判断直接读状态，无需 story thread_local。
    state.setGeometry(Some(rustmp_foundation::ScrollbarGeometry {
        viewX: vx,
        viewY: vy,
        viewW: vw,
        viewH: vh,
        barWidth,
    }));

    let geom = match orientation {
        ScrollbarOrientation::Vertical => thumbGeometry(&indicator, vy, vh),
        ScrollbarOrientation::Horizontal => thumbGeometry(&indicator, vx, vw),
    };

    // 绘制轨道 + 滑块（吸附视口尾部）。
    match orientation {
        ScrollbarOrientation::Vertical => {
            let trackX = vx + vw - barWidth;
            composer.draw(rustmp_runtime::prelude::DrawCmd::RRect {
                x: trackX,
                y: geom.trackStart,
                width: barWidth,
                height: geom.trackLength,
                radius: barWidth / 2.0,
                color: scheme.surfaceContainerHighest,
            });
            composer.draw(rustmp_runtime::prelude::DrawCmd::RRect {
                x: trackX + 1.0,
                y: geom.thumbStart,
                width: (barWidth - 2.0).max(1.0),
                height: geom.thumbLength,
                radius: (barWidth - 2.0).max(1.0) / 2.0,
                color: scheme.primary,
            });
        }
        ScrollbarOrientation::Horizontal => {
            let trackY = vy + vh - barWidth;
            composer.draw(rustmp_runtime::prelude::DrawCmd::RRect {
                x: geom.trackStart,
                y: trackY,
                width: geom.trackLength,
                height: barWidth,
                radius: barWidth / 2.0,
                color: scheme.surfaceContainerHighest,
            });
            composer.draw(rustmp_runtime::prelude::DrawCmd::RRect {
                x: geom.thumbStart,
                y: trackY + 1.0,
                width: geom.thumbLength,
                height: (barWidth - 2.0).max(1.0),
                radius: (barWidth - 2.0).max(1.0) / 2.0,
                color: scheme.primary,
            });
        }
    }

    // 自登记交互：滑块拖拽 + 轨道跳段。回调闭包是 Fn（非 FnMut），
    // 故可变拖拽状态用 RefCell 承载，随闭包移动、按控件实例隔离（无全局）。
    let drag = std::rc::Rc::new(std::cell::RefCell::new(ScrollbarPointerState::new(
        state, orientation, geom, barWidth, vx, vy,
    )));
    let pointer = EventModifier::pointerInput(0, move |event: &PointerInputEvent| {
        drag.borrow_mut().handle(event)
    });
    // 滚轮区覆盖整个视口（而非仅滚动条），回调写回 ScrollState（向下滚 → offset 增）。
    let wheel = EventModifier::scrollable(true, move |delta_y| {
        state.dispatchRawDelta(delta_y);
    });
    let (hx, hy, hw, hh) = match orientation {
        ScrollbarOrientation::Vertical => (vx + vw - barWidth, vy, barWidth, vh),
        ScrollbarOrientation::Horizontal => (vx, vy + vh - barWidth, vw, barWidth),
    };
    pointer.applyTo(&composer, hx, hy, hw, hh);
    wheel.applyTo(&composer, vx, vy, vw, vh);
}

/// 滚动条拖拽状态机（控件内部状态，无全局 / thread_local）。
struct ScrollbarPointerState {
    state: ScrollState,
    orientation: ScrollbarOrientation,
    geom: ThumbGeometry,
    barWidth: f32,
    /// 轨道垂直方向的绝对起点（纵向为视口 x，横向为视口 y）。
    crossStart: f32,
    /// 抓取点相对滑块起点的偏移；Some 表示正在拖滑块。
    grabOffset: Option<f32>,
}

impl ScrollbarPointerState {
    fn new(
        state: ScrollState,
        orientation: ScrollbarOrientation,
        geom: ThumbGeometry,
        barWidth: f32,
        vx: f32,
        vy: f32,
    ) -> Self {
        let crossStart = match orientation {
            ScrollbarOrientation::Vertical => vx,
            ScrollbarOrientation::Horizontal => vy,
        };
        Self { state, orientation, geom, barWidth, crossStart, grabOffset: None }
    }

    fn axis(&self, event: &PointerInputEvent) -> f32 {
        match self.orientation {
            ScrollbarOrientation::Vertical => event.y,
            ScrollbarOrientation::Horizontal => event.x,
        }
    }

    fn cross(&self, event: &PointerInputEvent) -> f32 {
        match self.orientation {
            ScrollbarOrientation::Vertical => event.x,
            ScrollbarOrientation::Horizontal => event.y,
        }
    }

    fn handle(&mut self, event: &PointerInputEvent) -> bool {
        match event.phase {
            PointerPhase::Down => {
                let axis = self.axis(event);
                let cross = self.cross(event);
                let on_bar = match self.orientation {
                    ScrollbarOrientation::Vertical => {
                        cross >= self.crossStart + self.geom.trackLength - self.barWidth
                    }
                    ScrollbarOrientation::Horizontal => {
                        cross >= self.crossStart + self.geom.trackLength - self.barWidth
                    }
                };
                if !on_bar {
                    return false;
                }
                let current = self.geom.thumbStart - self.geom.trackStart;
                let Some(next) = scrollbarThumbOffsetAt(
                    axis,
                    self.geom.trackStart,
                    self.geom.trackLength,
                    self.geom.thumbLength,
                    current,
                ) else {
                    return false;
                };
                self.jumpTo(self.geom.trackStart + next);
                // 命中轨道后滑块中心对齐指针，按住拖动时沿用该抓取偏移。
                self.grabOffset = Some(if (next - current).abs() < 1.0 {
                    axis - self.geom.thumbStart
                } else {
                    self.geom.thumbLength / 2.0
                });
                true
            }
            PointerPhase::Move => {
                let Some(grab) = self.grabOffset else {
                    return false;
                };
                self.jumpTo(self.axis(event) - grab);
                true
            }
            PointerPhase::Up | PointerPhase::Cancel => {
                self.grabOffset = None;
                true
            }
        }
    }

    /// 把滑块起点映射回滚动偏移并写回 ScrollState。
    fn jumpTo(&self, thumbStart: f32) {
        let travel = (self.geom.trackLength - self.geom.thumbLength).max(0.0);
        let fraction = if travel <= 0.0 {
            0.0
        } else {
            ((thumbStart - self.geom.trackStart) / travel).clamp(0.0, 1.0)
        };
        let target = fraction * self.state.maxValue();
        self.state.scrollTo(target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustmp_runtime::prelude::ComposeContext;

    fn indicator(offset: f32, content: f32, viewport: f32) -> ScrollIndicatorState {
        ScrollIndicatorState { scrollOffset: offset, contentSize: content, viewportSize: viewport }
    }

    #[test]
    fn thumb_geometry_tracks_scroll_fraction() {
        let top = thumbGeometry(&indicator(0.0, 200.0, 100.0), 10.0, 100.0);
        assert_eq!(top.thumbStart, 10.0);
        assert_eq!(top.thumbLength, 50.0);
        let bottom = thumbGeometry(&indicator(100.0, 200.0, 100.0), 10.0, 100.0);
        assert_eq!(bottom.thumbStart, 60.0);
    }

    #[test]
    fn thumb_fills_track_when_no_overflow() {
        let geom = thumbGeometry(&indicator(0.0, 100.0, 100.0), 5.0, 90.0);
        assert_eq!(geom.thumbStart, 5.0);
        assert_eq!(geom.thumbLength, 90.0);
    }

    #[test]
    fn remember_scroll_state_survives_recomposition() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let mut captured: Option<ScrollState> = None;
        context.recompose(window, |_| {
            let s = rememberScrollStateForTest(0.0);
            if let Some(first) = captured {
                assert_eq!(first.value(), s.value());
            } else {
                captured = Some(s);
            }
        });
        context.recompose(window, |_| {
            let s = rememberScrollStateForTest(0.0);
            assert_eq!(captured.unwrap().value(), s.value());
        });
    }

    fn rememberScrollStateForTest(initial: f32) -> ScrollState {
        rustmp_foundation::rememberScrollState(initial)
    }

    #[test]
    fn scrollbar_hit_distinguishes_thumb_and_track() {
        // trackY=100, trackH=300, thumbH=60, range=100, scroll=40 → current=96 → thumbStart=196
        let hit = |y| scrollbarHit(y, 100.0, 300.0, 60.0, 100, 40);
        assert!(hit(90.0).is_none());
        assert!(hit(410.0).is_none());
        let on_thumb = hit(210.0).unwrap();
        assert_eq!(on_thumb.startScroll, 40);
        assert_eq!(on_thumb.scrollAt(210.0), 40);
        // 上方轨道：滑块中心对齐 y=150 → next=20 → target≈8
        let above = hit(150.0).unwrap();
        assert_eq!(above.startScroll, 8);
        assert_eq!(above.scrollAt(150.0), 8);
        // 下方轨道：滑块中心对齐 y=300 → next=170 → target≈71
        let below = hit(300.0).unwrap();
        assert_eq!(below.startScroll, 71);
        assert_eq!(below.scrollAt(300.0), 71);
        // 轨道点击后按住继续拖动
        assert_eq!(below.scrollAt(340.0), 88);
    }

    #[test]
    fn scrollbar_hit_track_clamps_at_ends() {
        assert_eq!(scrollbarHit(100.0, 100.0, 300.0, 60.0, 100, 0).unwrap().startScroll, 0);
        assert_eq!(scrollbarHit(400.0, 100.0, 300.0, 60.0, 100, 100).unwrap().startScroll, 100);
    }

    #[test]
    fn scrollbar_thumb_offset_at_keeps_thumb_position() {
        // current=96, thumb 区间 [196, 256]
        assert_eq!(scrollbarThumbOffsetAt(220.0, 100.0, 300.0, 60.0, 96.0), Some(96.0));
        assert_eq!(scrollbarThumbOffsetAt(130.0, 100.0, 300.0, 60.0, 96.0), Some(0.0));
        assert_eq!(scrollbarThumbOffsetAt(370.0, 100.0, 300.0, 60.0, 96.0), Some(240.0));
        assert_eq!(scrollbarThumbOffsetAt(50.0, 100.0, 300.0, 60.0, 96.0), None);
    }

    #[test]
    fn thin_scrollbar_visual_widens_left_with_fixed_right_edge() {
        let scheme = crate::theme::lightColorScheme();
        let idle = thinScrollbarVisual(200.0, 10.0, 300.0, 60.0, 100, 40, false, &scheme);
        let active = thinScrollbarVisual(200.0, 10.0, 300.0, 60.0, 100, 40, true, &scheme);
        assert_eq!(idle.x + idle.width, 200.0);
        assert_eq!(active.x + active.width, 200.0);
        assert_eq!(idle.width, 4.0);
        assert_eq!(active.width, 8.0);
        assert_eq!(idle.thumbY, 10.0 + 0.4 * 240.0);
        assert_eq!(active.thumbY, idle.thumbY);
        assert_ne!(idle.thumbColor, active.thumbColor);
    }
}
