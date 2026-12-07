//! 手势 — 对齐 Jetpack Compose `pointer_input` / `PointerInputScope` / 手势检测器。
//!
//! Compose 的 `Modifier.pointer_input(key) { detect_tap_gestures { ... } }` 把指针事件流
//! 暴露给挂在该节点上的协程作用域，检测器用 `await_pointer_event` 消费事件。
//! 本工程无 `Arc`/`unsafe`，故采用同步状态机：节点上挂一个 `PointerInputHandler`
//! （`FnMut(PointerEvent)`），由分发入口把 Down/Move/Up/Cancel 喂给沿祖先链注册的处理器；
//! 注册表 / 捕获 / 按压起点均存于当前 `RuntimeData`，不再跨窗口共享线程全局。
//!
//! 提供的检测器：
//! - [`detect_tap_gestures`]：tap / double_tap / long_press（带 tap slop 与超时）
//! - [`detect_drag_gestures`]：drag start / move / end（相对按下点偏移，带 touch slop）
//!
//! 时间由 `now_nanos()` 注入（测试可确定性驱动），与 Compose 的 `MonotonicFrameClock` 对应。

use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

/// 指针事件类型（对齐 Compose `PointerEventType`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerEventType {
    Press,
    Move,
    Release,
    Cancel,
}

/// 统一指针事件（对齐 Compose `PointerEvent`）。
#[derive(Clone, Copy, Debug)]
pub struct PointerEvent {
    pub kind: PointerEventType,
    /// 屏幕全局坐标。
    pub x: f32,
    pub y: f32,
    /// 相对按下点的偏移（Press 时为 0）。
    pub dx: f32,
    pub dy: f32,
    /// 单调时间戳（纳秒）。
    pub time_ns: u64,
}

impl PointerEvent {
    pub fn press(x: f32, y: f32) -> Self {
        Self { kind: PointerEventType::Press, x, y, dx: 0.0, dy: 0.0, time_ns: now_nanos() }
    }
    pub fn move_to(x: f32, y: f32, start_x: f32, start_y: f32) -> Self {
        Self { kind: PointerEventType::Move, x, y, dx: x - start_x, dy: y - start_y, time_ns: now_nanos() }
    }
    pub fn release(x: f32, y: f32, start_x: f32, start_y: f32) -> Self {
        Self { kind: PointerEventType::Release, x, y, dx: x - start_x, dy: y - start_y, time_ns: now_nanos() }
    }
}

pub fn now_nanos() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

/// 速度（Compose `Velocity`，单位 px/s）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Velocity {
    pub x: f32,
    pub y: f32,
}

impl Velocity {
    pub const Zero: Velocity = Velocity { x: 0.0, y: 0.0 };

    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug)]
struct VelocitySample {
    x: f32,
    y: f32,
    time_ns: u64,
}

/// 速度追踪器（对齐 Compose `VelocityTracker`）。
///
/// 用默认 100ms 滑动窗口做最小二乘线性拟合，避免相邻采样间隔抖动导致速度尖峰。
/// 只依赖 `PointerEvent` 已携带的单调时间戳，无需帧时钟注入。
#[derive(Clone, Debug)]
pub struct VelocityTracker {
    samples: Vec<VelocitySample>,
    window_ns: u64,
}

impl Default for VelocityTracker {
    fn default() -> Self {
        Self::with_window(100_000_000)
    }
}

impl VelocityTracker {
    /// 自定义滑动窗口（纳秒）。
    pub fn with_window(window_ns: u64) -> Self {
        Self {
            samples: Vec::new(),
            window_ns,
        }
    }

    pub fn new() -> Self {
        Self::default()
    }

    /// 对齐 `add_position`：参数是绝对坐标。
    pub fn add_position(&mut self, x: f32, y: f32, time_ns: u64) {
        if let Some(last) = self.samples.last() {
            if time_ns < last.time_ns {
                self.samples.clear();
            }
        }
        let cutoff = time_ns.saturating_sub(self.window_ns);
        self.samples.retain(|s| s.time_ns >= cutoff);
        self.samples.push(VelocitySample { x, y, time_ns });
    }

    /// 对齐 `add_position_offset`：参数是相对位移，也被当作坐标参与拟合（斜率相同）。
    pub fn add_position_offset(&mut self, dx: f32, dy: f32, time_ns: u64) {
        self.add_position(dx, dy, time_ns);
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn reset(&mut self) {
        self.samples.clear();
    }

    /// 计算窗口内平均速度（px/s）。不足两个不同时刻的采样时返回零。
    pub fn calculate_velocity(&self) -> Velocity {
        let n = self.samples.len();
        if n < 2 {
            return Velocity::Zero;
        }
        let t0 = self.samples[0].time_ns as f64;
        let mut sum_t = 0.0_f64;
        let mut sum_tt = 0.0_f64;
        let mut sum_x = 0.0_f64;
        let mut sum_y = 0.0_f64;
        let mut sum_tx = 0.0_f64;
        let mut sum_ty = 0.0_f64;
        for s in &self.samples {
            let t = (s.time_ns as f64 - t0) / 1_000_000_000.0;
            sum_t += t;
            sum_tt += t * t;
            sum_x += s.x as f64;
            sum_y += s.y as f64;
            sum_tx += t * s.x as f64;
            sum_ty += t * s.y as f64;
        }
        let count = n as f64;
        let denom = count * sum_tt - sum_t * sum_t;
        if denom <= 1e-9 {
            return Velocity::Zero;
        }
        Velocity {
            x: ((count * sum_tx - sum_t * sum_x) / denom) as f32,
            y: ((count * sum_ty - sum_t * sum_y) / denom) as f32,
        }
    }
}

/// 节点上的指针输入处理器（由 `Modifier.pointer_input` 注册）。
pub type PointerInputHandler = Box<dyn FnMut(PointerEvent)>;

/// pointer_input 的运行时状态：随 RuntimeData 存活，关窗/重建运行时一并释放，
/// 不再是跨窗口共享的线程全局。
pub(crate) struct GestureState {
    /// 各节点的 pointer_input 处理器（按稳定身份 NodeKey 索引）。
    pub(crate) handlers: Vec<(NodeKey, PointerInputHandler)>,
    /// 仍处于活动状态的 handler；take-put 执行期间注销不能被恢复操作复活。
    pub(crate) active: HashSet<NodeKey>,
    /// 当前指针捕获：Press 后固定目标，Move/Release/Cancel 不再按抬起位置重新路由。
    pub(crate) capture: Option<PointerCapture>,
    /// 每个检测器实例的按压起点（按稳定身份）。
    pub(crate) starts: Vec<(NodeKey, f32, f32)>,
}

impl Default for GestureState {
    fn default() -> Self {
        Self {
            handlers: Vec::new(),
            active: HashSet::new(),
            capture: None,
            starts: Vec::new(),
        }
    }
}

pub(crate) struct PointerCapture {
    pub(crate) key: NodeKey,
    pub(crate) node: crate::layout::NodeRef,
    pub(crate) start_x: f32,
    pub(crate) start_y: f32,
}

use crate::layout::NodeKey;

#[inline]
fn key_of(node: crate::layout::NodeRef) -> NodeKey {
    crate::layout::node_key_of(node)
}

/// 捕获期间若发生重组，按稳定身份找回当前节点（旧 NodeRef 已失效）。
#[inline]
fn live_node(key: NodeKey, fallback: crate::layout::NodeRef) -> crate::layout::NodeRef {
    crate::runtime::with_rt(|rt| crate::layout::resolve_node_key(rt, key)).unwrap_or(fallback)
}

/// 在节点上注册 pointer_input 处理器（组合期调用；同节点重复注册覆盖）。
pub fn register(node: crate::layout::NodeRef, handler: PointerInputHandler) {
    let key = key_of(node);
    crate::runtime::with_rt(|rt| {
        if let Some(slot) = rt.gesture.handlers.iter_mut().find(|(k, _)| *k == key) {
            slot.1 = handler;
        } else {
            rt.gesture.handlers.push((key, handler));
        }
        rt.gesture.active.insert(key);
    });
}

/// 移除节点上的处理器（作用域销毁时可调用）。
pub fn unregister(node: crate::layout::NodeRef) {
    unregister_key(key_of(node));
}

/// 按**稳定身份**移除处理器（跨重组持有 key 的调用方用这个）。
pub fn unregister_key(key: NodeKey) {
    crate::runtime::with_rt(|rt| {
        rt.gesture.active.remove(&key);
        rt.gesture.handlers.retain(|(k, _)| *k != key);
        if rt.gesture.capture.as_ref().is_some_and(|c| c.key == key) {
            rt.gesture.capture = None;
        }
        rt.gesture.starts.retain(|(k, _, _)| *k != key);
    });
}

/// 是否有节点注册了 pointer_input（供分发入口快速判断）。
pub fn has_handlers() -> bool {
    crate::runtime::with_rt(|rt| !rt.gesture.handlers.is_empty())
}

/// 指定节点是否注册了 pointer_input 处理器（命中测试判定"该点是否有本地手势节点"）。
pub fn node_has_handler(node: crate::layout::NodeRef) -> bool {
    let key = key_of(node);
    crate::runtime::with_rt(|rt| rt.gesture.handlers.iter().any(|(k, _)| *k == key))
}

/// 向指定节点派发一个事件（take-put 防重入）。
pub fn dispatch_to(node: crate::layout::NodeRef, event: PointerEvent) {
    dispatch_key(key_of(node), event);
}

/// 按稳定身份派发（捕获期间重组后仍路由到同一逻辑控件）。
fn dispatch_key(key: NodeKey, event: PointerEvent) {
    let mut handler = crate::runtime::with_rt(|rt| {
        let index = rt.gesture.handlers.iter().position(|(k, _)| *k == key)?;
        Some(rt.gesture.handlers.remove(index).1)
    });
    if let Some(h) = handler.as_mut() {
        h(event);
    }
    if let Some(handler) = handler {
        let restore = crate::runtime::with_rt(|rt| {
            rt.gesture.active.contains(&key)
                && !rt.gesture.handlers.iter().any(|(k, _)| *k == key)
        });
        if restore {
            crate::runtime::with_rt(|rt| rt.gesture.handlers.push((key, handler)));
        }
    }
}

/// 记录/读取按压起点（检测器内部用）。
pub(crate) fn set_start(node: crate::layout::NodeRef, x: f32, y: f32) {
    let key = key_of(node);
    crate::runtime::with_rt(|rt| {
        if let Some(slot) = rt.gesture.starts.iter_mut().find(|(k, _, _)| *k == key) {
            slot.1 = x;
            slot.2 = y;
        } else {
            rt.gesture.starts.push((key, x, y));
        }
    });
}
pub(crate) fn take_start(node: crate::layout::NodeRef) -> Option<(f32, f32)> {
    let key = key_of(node);
    crate::runtime::with_rt(|rt| {
        rt.gesture.starts.iter().position(|(k, _, _)| *k == key).map(|i| {
            let (_, x, y) = rt.gesture.starts.remove(i);
            (x, y)
        })
    })
}

///  tap 手势回调集合（对齐 Compose `detect_tap_gestures` 的参数）。
pub struct TapGestureConfig<OnTap, OnDouble, OnLong> {
    pub on_tap: OnTap,
    pub on_double_tap: OnDouble,
    pub on_long_press: OnLong,
    /// 判定为 tap 的最大位移（Compose `touch_slop`）。
    pub slop: f32,
    /// 长按判定时间（毫秒）。
    pub long_press_ms: u64,
    /// 双击判定间隔（毫秒）。
    pub double_tap_ms: u64,
}

/// 构造默认 tap 配置（slop=8px, long_press=500ms, double_tap=300ms）。
pub fn tap_config<OnTap, OnDouble, OnLong>(
    on_tap: OnTap,
    on_double_tap: OnDouble,
    on_long_press: OnLong,
) -> TapGestureConfig<OnTap, OnDouble, OnLong>
where
    OnTap: Fn(f32, f32) + 'static,
    OnDouble: Fn(f32, f32) + 'static,
    OnLong: Fn(f32, f32) + 'static,
{
    TapGestureConfig {
        on_tap,
        on_double_tap,
        on_long_press,
        slop: 8.0,
        long_press_ms: 500,
        double_tap_ms: 300,
    }
}

/// 生成一个 tap 手势处理器（返回闭包，供 `Modifier.pointer_input` 注册）。
pub fn detect_tap_gestures<OnTap, OnDouble, OnLong>(
    config: TapGestureConfig<OnTap, OnDouble, OnLong>,
) -> impl FnMut(PointerEvent)
where
    OnTap: Fn(f32, f32) + 'static,
    OnDouble: Fn(f32, f32) + 'static,
    OnLong: Fn(f32, f32) + 'static,
{
    let TapGestureConfig { on_tap, on_double_tap, on_long_press, slop, long_press_ms, double_tap_ms } = config;
    let mut down: Option<(f32, f32, u64)> = None;
    let mut last_tap_ns = 0u64;
    move |e: PointerEvent| match e.kind {
        PointerEventType::Press => {
            down = Some((e.x, e.y, e.time_ns));
        }
        PointerEventType::Release => {
            if let Some((sx, sy, t0)) = down.take() {
                let moved = (e.x - sx).hypot(e.y - sy);
                if moved > slop {
                    return; // 移动超阈值不算 tap
                }
                let now = e.time_ns.max(t0);
                if now.saturating_sub(t0) >= long_press_ms * 1_000_000 {
                    on_long_press(e.x, e.y);
                } else if last_tap_ns != 0 && now.saturating_sub(last_tap_ns) <= double_tap_ms * 1_000_000 {
                    on_double_tap(e.x, e.y);
                    last_tap_ns = 0;
                } else {
                    on_tap(e.x, e.y);
                    last_tap_ns = now;
                }
            }
        }
        PointerEventType::Cancel => down = None,
        PointerEventType::Move => {}
    }
}

/// drag 手势回调配置（对齐 Compose `detect_drag_gestures`）。
pub struct DragGestureConfig<OnStart, OnDrag, OnEnd> {
    pub on_drag_start: OnStart,
    pub on_drag: OnDrag,
    pub on_drag_end: OnEnd,
    pub slop: f32,
}

pub fn drag_config<OnStart, OnDrag, OnEnd>(
    on_start: OnStart,
    on_drag: OnDrag,
    on_end: OnEnd,
) -> DragGestureConfig<OnStart, OnDrag, OnEnd>
where
    OnStart: Fn() + 'static,
    OnDrag: Fn(f32, f32) + 'static,
    OnEnd: Fn() + 'static,
{
    DragGestureConfig { on_drag_start: on_start, on_drag, on_drag_end: on_end, slop: 8.0 }
}

/// 生成 drag 手势处理器。
pub fn detect_drag_gestures<OnStart, OnDrag, OnEnd>(
    config: DragGestureConfig<OnStart, OnDrag, OnEnd>,
) -> impl FnMut(PointerEvent)
where
    OnStart: Fn() + 'static,
    OnDrag: Fn(f32, f32) + 'static,
    OnEnd: Fn() + 'static,
{
    let DragGestureConfig { on_drag_start, on_drag, on_drag_end, slop } = config;
    let mut down: Option<(f32, f32)> = None;
    let mut dragging = false;
    move |e: PointerEvent| match e.kind {
        PointerEventType::Press => {
            down = Some((e.x, e.y));
            dragging = false;
        }
        PointerEventType::Move => {
            if let Some((sx, sy)) = down {
                let dx = e.x - sx;
                let dy = e.y - sy;
                if !dragging && dx.hypot(dy) >= slop {
                    dragging = true;
                    on_drag_start();
                }
                if dragging {
                    on_drag(dx, dy);
                }
            }
        }
        PointerEventType::Release | PointerEventType::Cancel => {
            if dragging {
                on_drag_end();
            }
            down = None;
            dragging = false;
        }
    }
}

/// 带末速度的 drag 配置（对齐 Compose `detect_drag_gestures` 的 `on_drag_end(velocity)`）。
pub struct VelocityDragGestureConfig<OnStart, OnDrag, OnEnd> {
    pub on_drag_start: OnStart,
    pub on_drag: OnDrag,
    pub on_drag_end: OnEnd,
    pub slop: f32,
}

pub fn velocity_drag_config<OnStart, OnDrag, OnEnd>(
    on_start: OnStart,
    on_drag: OnDrag,
    on_end: OnEnd,
) -> VelocityDragGestureConfig<OnStart, OnDrag, OnEnd>
where
    OnStart: Fn() + 'static,
    OnDrag: Fn(f32, f32) + 'static,
    OnEnd: Fn(Velocity) + 'static,
{
    VelocityDragGestureConfig {
        on_drag_start: on_start,
        on_drag,
        on_drag_end: on_end,
        slop: 8.0,
    }
}

/// 生成带末速度结算的 drag 手势处理器；末速度可直接喂给 `Animatable::animate_decay`。
pub fn detect_drag_gestures_with_velocity<OnStart, OnDrag, OnEnd>(
    config: VelocityDragGestureConfig<OnStart, OnDrag, OnEnd>,
) -> impl FnMut(PointerEvent)
where
    OnStart: Fn() + 'static,
    OnDrag: Fn(f32, f32) + 'static,
    OnEnd: Fn(Velocity) + 'static,
{
    let VelocityDragGestureConfig { on_drag_start, on_drag, on_drag_end, slop } = config;
    let mut down: Option<(f32, f32)> = None;
    let mut dragging = false;
    let mut tracker = VelocityTracker::new();
    move |e: PointerEvent| match e.kind {
        PointerEventType::Press => {
            down = Some((e.x, e.y));
            dragging = false;
            tracker.reset();
            tracker.add_position(e.x, e.y, e.time_ns);
        }
        PointerEventType::Move => {
            tracker.add_position(e.x, e.y, e.time_ns);
            if let Some((sx, sy)) = down {
                let dx = e.x - sx;
                let dy = e.y - sy;
                if !dragging && dx.hypot(dy) >= slop {
                    dragging = true;
                    on_drag_start();
                }
                if dragging {
                    on_drag(dx, dy);
                }
            }
        }
        PointerEventType::Release | PointerEventType::Cancel => {
            if dragging {
                tracker.add_position(e.x, e.y, e.time_ns);
                on_drag_end(tracker.calculate_velocity());
            }
            down = None;
            dragging = false;
            tracker.reset();
        }
    }
}

/// `Modifier.pointer_input(key) { ... }` 对齐入口（组合函数形式）。
///
/// 创建一个带 pointer_input 的容器节点：handler 由 `factory` 生成（每次组合重建），
/// `content` 在该节点内组合。指针事件经 `dispatch_pointer_*` 派发到此节点的处理器。
pub fn PointerInput(
    modifier: crate::layout::Modifier,
    content: impl Fn() + 'static,
    handler: impl FnMut(PointerEvent) + 'static,
) -> crate::layout::NodeRef {
    let id = crate::layout::add_node(
        crate::layout::Policy::Box(crate::layout::Alignment::TopStart),
        modifier,
    );
    register(id.clone(), Box::new(handler));
    crate::layout::with_content_scope(id.clone(), content);
    id.clone()
}

fn nearest_handler(target: crate::layout::NodeRef) -> Option<crate::layout::NodeRef> {
    let mut cur = Some(target);
    while let Some(id) = cur {
        if node_has_handler(id.clone()) {
            return Some(id);
        }
        cur = crate::runtime::with_rt(|rt| rt.node(id.clone()).parent_ref().map(|p| p.id()));
    }
    None
}

/// Press 时捕获最近 handler；后续移动与抬起固定路由到该节点。
pub fn dispatch_pointer_press(
    target: crate::layout::NodeRef,
    gx: f32,
    gy: f32,
) -> bool {
    dispatch_pointer_cancel();
    let Some(node) = nearest_handler(target) else {
        return false;
    };
    crate::runtime::with_rt(|rt| {
        rt.gesture.capture = Some(PointerCapture {
            key: key_of(node.clone()),
            node: node.clone(),
            start_x: gx,
            start_y: gy,
        });
    });
    dispatch_to(node.clone(), PointerEvent::press(gx, gy));
    true
}

/// 派发 Move 事件；存在按压捕获时不再按当前 hit target 改投。
pub fn dispatch_pointer_move(target: crate::layout::NodeRef, gx: f32, gy: f32) -> bool {
    let captured = crate::runtime::with_rt(|rt| {
        rt.gesture.capture.as_ref().map(|c| (c.key, c.node.clone(), c.start_x, c.start_y))
    });
    let Some((key, node, sx, sy)) = captured
        .map(|(key, node, sx, sy)| (key, live_node(key, node), sx, sy))
        .or_else(|| {
            nearest_handler(target).map(|node| (key_of(node.clone()), node.clone(), gx, gy))
        })
    else {
        return false;
    };
    dispatch_key(key, PointerEvent::move_to(gx, gy, sx, sy));
    true
}

/// 派发 Release 事件并结束捕获。
pub fn dispatch_pointer_release(
    target: crate::layout::NodeRef,
    gx: f32,
    gy: f32,
) -> bool {
    let captured = crate::runtime::with_rt(|rt| rt.gesture.capture.take())
        .map(|c| (c.key, c.node, c.start_x, c.start_y));
    let Some((key, _node, sx, sy)) = captured
        .map(|(key, node, sx, sy)| (key, live_node(key, node), sx, sy))
        .or_else(|| {
            nearest_handler(target).map(|node| (key_of(node.clone()), node.clone(), gx, gy))
        })
    else {
        return false;
    };
    dispatch_key(key, PointerEvent::release(gx, gy, sx, sy));
    true
}

/// 取消当前 pointer_input 捕获（窗口失焦 / 指针离开 / 新 Press）。
pub fn dispatch_pointer_cancel() -> bool {
    let captured = crate::runtime::with_rt(|rt| rt.gesture.capture.take());
    let Some(captured) = captured else {
        return false;
    };
    dispatch_key(
        captured.key,
        PointerEvent {
            kind: PointerEventType::Cancel,
            x: captured.start_x,
            y: captured.start_y,
            dx: 0.0,
            dy: 0.0,
            time_ns: now_nanos(),
        },
    );
    true
}

/// 向节点树派发指针事件（沿 target 祖先链找最近的 pointer_input 处理器）。
/// 返回是否命中处理器。
pub fn dispatch_pointer_event(
    target: crate::layout::NodeRef,
    event: PointerEvent,
) -> bool {
    let Some(node) = nearest_handler(target) else {
        return false;
    };
    dispatch_key(key_of(node), event);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    fn event(kind: PointerEventType, x: f32, y: f32, t: u64) -> PointerEvent {
        PointerEvent { kind, x, y, dx: 0.0, dy: 0.0, time_ns: t }
    }

    #[test]
    fn tap_detector_fires_on_release() {
        let hits = Rc::new(Cell::new(0));
        let h = hits.clone();
        let mut d = detect_tap_gestures(tap_config(
            move |_, _| h.set(h.get() + 1),
            |_, _| {},
            |_, _| {},
        ));
        d(event(PointerEventType::Press, 10.0, 10.0, 0));
        d(event(PointerEventType::Release, 10.0, 10.0, 100_000_000));
        assert_eq!(hits.get(), 1);
    }

    #[test]
    fn tap_detector_ignores_dragged_release() {
        let hits = Rc::new(Cell::new(0));
        let h = hits.clone();
        let mut d = detect_tap_gestures(tap_config(
            move |_, _| h.set(h.get() + 1),
            |_, _| {},
            |_, _| {},
        ));
        d(event(PointerEventType::Press, 10.0, 10.0, 0));
        d(event(PointerEventType::Release, 30.0, 10.0, 100_000_000)); // 移动 20px > slop
        assert_eq!(hits.get(), 0);
    }

    #[test]
    fn drag_detector_respects_slop() {
        let starts = Rc::new(Cell::new(0));
        let moves = Rc::new(Cell::new(0));
        let (s, m) = (starts.clone(), moves.clone());
        let mut d = detect_drag_gestures(drag_config(
            move || s.set(s.get() + 1),
            move |_, _| m.set(m.get() + 1),
            || {},
        ));
        d(event(PointerEventType::Press, 10.0, 10.0, 0));
        d(event(PointerEventType::Move, 14.0, 10.0, 10_000_000)); // 4px < slop
        assert_eq!(starts.get(), 0);
        d(event(PointerEventType::Move, 20.0, 10.0, 20_000_000)); // 10px >= slop
        assert_eq!(starts.get(), 1);
        assert_eq!(moves.get(), 1);
    }

    #[test]
    fn long_press_and_double_tap() {
        let long = Rc::new(Cell::new(0));
        let dbl = Rc::new(Cell::new(0));
        let (l, db) = (long.clone(), dbl.clone());
        let mut d = detect_tap_gestures(tap_config(
            |_, _| {},
            move |_, _| db.set(db.get() + 1),
            move |_, _| l.set(l.get() + 1),
        ));
        // 长按
        d(event(PointerEventType::Press, 5.0, 5.0, 0));
        d(event(PointerEventType::Release, 5.0, 5.0, 600_000_000));
        assert_eq!(long.get(), 1);
        // 双击（两次短按，间隔 100ms）
        d(event(PointerEventType::Press, 5.0, 5.0, 1_000_000_000));
        d(event(PointerEventType::Release, 5.0, 5.0, 1_050_000_000));
        d(event(PointerEventType::Press, 5.0, 5.0, 1_150_000_000));
        d(event(PointerEventType::Release, 5.0, 5.0, 1_200_000_000));
        assert_eq!(dbl.get(), 1);
    }
}
