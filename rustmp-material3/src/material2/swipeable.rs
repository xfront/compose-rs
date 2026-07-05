//! M3 完全没有的 `SwipeableState` / `Modifier.swipeable` 家族（KMP `Swipeable.kt`）。
//!
//! 本工程没有 `Modifier.Node` 协程拖拽，按既有约定用「状态句柄 + 组合期 `EventModifier`
//! 自登记 pointerInput」同步近似：anchor 集合、offset、currentValue 均在运行时 `MutableState`
//! 容器内，读写按依赖标脏；抬手时按位置阈值 + 速度预测吸附到目标 anchor。

use std::cell::RefCell;
use std::rc::Rc;

use rustmp_runtime::prelude::*;
use rustmp_ui::{DragOrientation, EventModifier};

/// `ThresholdConfig.computeThreshold(from, to)`：返回越过阈值时的绝对位置。
pub trait ThresholdConfig {
    fn computeThreshold(&self, from: f32, to: f32) -> f32;
}

/// `FixedThreshold(offset)`：从 `from` 出发固定像素偏移。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FixedThreshold(pub f32);

impl ThresholdConfig for FixedThreshold {
    fn computeThreshold(&self, from: f32, to: f32) -> f32 {
        from + self.0 * (to - from).signum()
    }
}

/// `FractionalThreshold(fraction)`：`from`、`to` 之间的线性插值点。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FractionalThreshold(pub f32);

impl ThresholdConfig for FractionalThreshold {
    fn computeThreshold(&self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.0.clamp(0.0, 1.0)
    }
}

/// `ResistanceConfig`：越过边界后的橡皮筋阻力。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResistanceConfig {
    pub basis: f32,
    pub factorAtMin: f32,
    pub factorAtMax: f32,
}

impl ResistanceConfig {
    pub fn new(basis: f32, factorAtMin: f32, factorAtMax: f32) -> Self {
        Self { basis, factorAtMin, factorAtMax }
    }

    /// 对齐 `computeResistance`：带符号的 `basis / factor * sin(progress * PI / 2)`。
    pub fn computeResistance(&self, overflow: f32) -> f32 {
        if self.basis <= 0.0 || overflow == 0.0 {
            return 0.0;
        }
        let factor = if overflow < 0.0 { self.factorAtMin.max(0.001) } else { self.factorAtMax.max(0.001) };
        let progress = (overflow.abs() / self.basis).min(1.0);
        (self.basis / factor) * (progress * std::f32::consts::FRAC_PI_2).sin() * overflow.signum()
    }
}

/// 对齐 `SwipeableDefaults`。
pub struct SwipeableDefaults;

impl SwipeableDefaults {
    pub const VELOCITY_THRESHOLD: f32 = 125.0;
    pub const STIFF_RESISTANCE_FACTOR: f32 = 20.0;
    pub const STANDARD_RESISTANCE_FACTOR: f32 = 10.0;
    pub const FIXED_THRESHOLD: f32 = 56.0;

    /// 锚点不足两个时无阻力（对齐 `resistanceConfig(anchors)`）。
    pub fn resistanceConfig(anchors: &[f32]) -> Option<ResistanceConfig> {
        Self::resistanceConfigWith(anchors, Self::STANDARD_RESISTANCE_FACTOR, Self::STANDARD_RESISTANCE_FACTOR)
    }

    pub fn resistanceConfigWith(anchors: &[f32], factorAtMin: f32, factorAtMax: f32) -> Option<ResistanceConfig> {
        if anchors.len() < 2 {
            return None;
        }
        let min = anchors.iter().copied().fold(f32::INFINITY, f32::min);
        let max = anchors.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        Some(ResistanceConfig::new((max - min).max(1.0), factorAtMin, factorAtMax))
    }
}

/// 对齐 `SwipeableState<T>`：`currentValue` / `offset` / `anchors` / `progress` 的状态持有者。
#[derive(Clone)]
pub struct SwipeableState<T: Clone + PartialEq + 'static> {
    offset: MutableState<f32>,
    current: MutableState<T>,
    anchors: MutableState<Vec<(f32, T)>>,
}

impl<T: Clone + PartialEq + 'static> SwipeableState<T> {
    /// `MutableState` 必须在 `ComposeContext::new()` 之后创建；组合内请用 [`rememberSwipeableState`]。
    pub fn new(initialValue: T, initialOffset: f32) -> Self {
        Self {
            offset: mutableStateOf(initialOffset),
            current: mutableStateOf(initialValue),
            anchors: mutableStateOf(Vec::new()),
        }
    }

    /// 组合期读取 offset（登记依赖）。
    pub fn offset(&self) -> f32 {
        self.offset.get()
    }

    /// 事件期读取 offset（不登记依赖）。
    pub fn peekOffset(&self) -> f32 {
        self.offset.peek()
    }

    /// 等值写入跳过，避免组合期回填几何造成自持重组。
    pub fn setOffset(&self, value: f32) {
        self.offset.setIfChanged(value);
    }

    pub fn currentValue(&self) -> T {
        self.current.get()
    }

    pub fn peekCurrentValue(&self) -> T {
        self.current.peek()
    }

    pub fn anchors(&self) -> Vec<(f32, T)> {
        self.anchors.get()
    }

    pub fn setAnchors(&self, anchors: Vec<(f32, T)>) {
        self.anchors.setIfChanged(anchors);
    }

    /// 对齐 `targetValue`：离当前 offset 最近的 anchor。
    pub fn targetValue(&self) -> T {
        let anchors = self.anchors.peek();
        let offset = self.offset.peek();
        nearestAnchor(&anchors, offset).map(|(_, v)| v.clone()).unwrap_or_else(|| self.current.peek())
    }

    pub fn minBound(&self) -> f32 {
        self.anchors.peek().iter().map(|(o, _)| *o).fold(f32::INFINITY, f32::min)
    }

    pub fn maxBound(&self) -> f32 {
        self.anchors.peek().iter().map(|(o, _)| *o).fold(f32::NEG_INFINITY, f32::max)
    }

    /// 越界量（[`SwipeableState::overflow`] 的近似）。
    pub fn overflow(&self) -> f32 {
        let offset = self.offset.peek();
        let anchors = self.anchors.peek();
        if anchors.is_empty() {
            return 0.0;
        }
        let min = self.minBound();
        let max = self.maxBound();
        if offset < min { offset - min } else if offset > max { offset - max } else { 0.0 }
    }

    pub fn anchorOffset(&self, value: &T) -> Option<f32> {
        self.anchors.peek().iter().find(|(_, v)| v == value).map(|(o, _)| *o)
    }

    /// 对齐 `performDrag(delta)`：应用边界与阻力，返回实际消费的位移。
    pub fn performDrag(&self, delta: f32) -> f32 {
        self.performDragWith(delta, SwipeableDefaults::resistanceConfig(
            &self.anchors.peek().iter().map(|(o, _)| *o).collect::<Vec<_>>(),
        ))
    }

    pub fn performDragWith(&self, delta: f32, resistance: Option<ResistanceConfig>) -> f32 {
        let anchors = self.anchors.peek();
        if anchors.is_empty() {
            self.offset.setIfChanged(self.offset.peek() + delta);
            return delta;
        }
        let min = self.minBound();
        let max = self.maxBound();
        let raw = self.offset.peek() + delta;
        let clamped = raw.clamp(min, max);
        let overflow = raw - clamped;
        let resisted = resistance.map(|r| r.computeResistance(overflow)).unwrap_or(0.0);
        let next = clamped + resisted;
        let consumed = next - self.offset.peek();
        self.offset.setIfChanged(next);
        consumed
    }

    /// 对齐 `progress(from, to)`：从 anchor `from` 向 anchor `to` 的 0..1 进度。
    pub fn progress(&self, from: &T, to: &T) -> f32 {
        let Some(fromOffset) = self.anchorOffset(from) else { return 0.0 };
        let Some(toOffset) = self.anchorOffset(to) else { return 0.0 };
        let span = toOffset - fromOffset;
        if span.abs() < f32::EPSILON {
            return 0.0;
        }
        ((self.offset() - fromOffset) / span).clamp(0.0, 1.0)
    }

    /// 同步吸附到指定 anchor（对齐 `animateTo` 的终态，动画由帧驱动层另行施加）。
    pub fn animateTo(&self, value: T) {
        if let Some(offset) = self.anchorOffset(&value) {
            self.offset.setIfChanged(offset);
        }
        if self.current.peek() != value {
            self.current.set(value);
        }
    }

    /// 抬手结算：位置阈值 + 速度共同决定目标 anchor（对齐 `computeTarget`）。
    pub fn settle(&self, velocity: f32, threshold: &dyn ThresholdConfig) {
        let anchors = self.anchors.peek();
        if anchors.is_empty() {
            return;
        }
        let offset = self.offset.peek();
        let from = self.current.peek();
        let fromOffset = self.anchorOffset(&from).unwrap_or_else(|| nearestAnchor(&anchors, offset).map(|(o, _)| *o).unwrap_or(offset));
        let fling = velocity.abs() > SwipeableDefaults::VELOCITY_THRESHOLD;
        let direction = if fling {
            velocity.signum()
        } else {
            (offset - fromOffset).signum()
        };
        if direction == 0.0 {
            self.animateTo(from);
            return;
        }
        let mut candidates: Vec<(f32, T)> = anchors
            .iter()
            .filter(|(o, _)| (*o - fromOffset) * direction > 0.0)
            .cloned()
            .collect();
        candidates.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let next = if direction > 0.0 { candidates.first() } else { candidates.last() };
        let Some((toOffset, toValue)) = next.cloned() else {
            self.animateTo(from);
            return;
        };
        let thresholdOffset = threshold.computeThreshold(fromOffset, toOffset);
        let passed = if direction > 0.0 { offset >= thresholdOffset } else { offset <= thresholdOffset };
        if fling || passed {
            self.animateTo(toValue);
        } else {
            self.animateTo(from);
        }
    }

    /// 组合期登记一块「可 swipeable」矩形；等价于 KMP `Modifier.swipeable(...)`。
    pub fn applySwipeable(
        &self,
        composer: &Composer,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        orientation: DragOrientation,
        enabled: bool,
        resistance: Option<ResistanceConfig>,
        threshold: Rc<dyn ThresholdConfig>,
    ) {
        if !enabled {
            return;
        }
        let state = self.clone();
        let origin = Rc::new(RefCell::new(0.0_f32));
        let last = Rc::new(RefCell::new((0.0_f32, 0.0_f32)));
        let axis = move |event: &PointerInputEvent, start: bool| match orientation {
            DragOrientation::Horizontal => if start { event.startX } else { event.x },
            DragOrientation::Vertical => if start { event.startY } else { event.y },
        };
        let handler = move |event: &PointerInputEvent| -> bool {
            match event.phase {
                PointerPhase::Down => {
                    *origin.borrow_mut() = state.peekOffset();
                    *last.borrow_mut() = (axis(event, false), 0.0);
                    true
                }
                PointerPhase::Move => {
                    let delta = axis(event, false) - axis(event, true);
                    let (previous, _) = *last.borrow();
                    *last.borrow_mut() = (axis(event, false), axis(event, false) - previous);
                    state.performDragWith(*origin.borrow() + delta - state.peekOffset(), resistance);
                    true
                }
                PointerPhase::Up => {
                    let (_, velocity) = *last.borrow();
                    state.settle(velocity, threshold.as_ref());
                    true
                }
                PointerPhase::Cancel => {
                    state.settle(0.0, threshold.as_ref());
                    false
                }
            }
        };
        EventModifier::pointerInput(0, handler).applyTo(composer, x, y, width, height);
    }
}

fn nearestAnchor<T: Clone>(anchors: &[(f32, T)], offset: f32) -> Option<&(f32, T)> {
    anchors.iter().min_by(|a, b| {
        (a.0 - offset).abs().partial_cmp(&(b.0 - offset).abs()).unwrap_or(std::cmp::Ordering::Equal)
    })
}

/// 组合内记住一个 `SwipeableState`（对齐 `rememberSwipeableState`）。
pub fn rememberSwipeableState<T: Clone + PartialEq + 'static>(initialValue: T) -> SwipeableState<T> {
    remember(move || SwipeableState::new(initialValue.clone(), 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_match_kmp_formulas() {
        assert_eq!(FixedThreshold(56.0).computeThreshold(0.0, 200.0), 56.0);
        assert_eq!(FixedThreshold(56.0).computeThreshold(200.0, 0.0), 144.0);
        assert_eq!(FractionalThreshold(0.5).computeThreshold(0.0, 200.0), 100.0);
    }

    #[test]
    fn resistance_is_signed_and_bounded() {
        let config = ResistanceConfig::new(100.0, 10.0, 10.0);
        let positive = config.computeResistance(100.0);
        assert!(positive > 0.0 && positive <= 10.0);
        assert_eq!(config.computeResistance(-100.0), -positive);
        assert_eq!(config.computeResistance(0.0), 0.0);
        assert!(SwipeableDefaults::resistanceConfig(&[0.0]).is_none());
        assert!(SwipeableDefaults::resistanceConfig(&[0.0, 100.0]).is_some());
    }

    #[test]
    fn swipeable_state_drag_settle_and_progress() {
        let context = rustmp_runtime::runtime::ComposeContext::new();
        let _ = context.createWindow();
        let state = SwipeableState::new(0_i32, 0.0);
        state.setAnchors(vec![(0.0, 0), (200.0, 1)]);
        assert_eq!(state.progress(&0, &1), 0.0);
        state.performDrag(120.0);
        assert_eq!(state.peekOffset(), 120.0);
        assert_eq!(state.progress(&0, &1), 0.6);
        state.settle(0.0, &FixedThreshold(56.0));
        assert_eq!(state.peekCurrentValue(), 1);
        assert_eq!(state.peekOffset(), 200.0);
        state.performDrag(-10.0);
        state.settle(0.0, &FixedThreshold(56.0));
        assert_eq!(state.peekCurrentValue(), 1, "未越过阈值应吸附回原 anchor");
        assert_eq!(state.peekOffset(), 200.0);
    }

    #[test]
    fn fling_overrides_positional_threshold() {
        let context = rustmp_runtime::runtime::ComposeContext::new();
        let _ = context.createWindow();
        let state = SwipeableState::new(0_i32, 0.0);
        state.setAnchors(vec![(0.0, 0), (200.0, 1)]);
        state.performDrag(10.0);
        state.settle(400.0, &FixedThreshold(56.0));
        assert_eq!(state.peekCurrentValue(), 1);
    }
}
