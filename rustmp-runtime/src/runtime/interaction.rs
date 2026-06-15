//! 控件自登记交互：让控件内部声明「命中矩形 → 行为闭包」与「键盘 → 行为闭包」，
//! 事件层只需做通用路由（命中 + 分发），不再为每个控件维护 `Click` 枚举与 dispatch 分支。
//!
//! 对齐 Compose 的 `Modifier.pointerInput` / `focus` 语义：控件在组合期把自身的可交互
//! 区域和动作登记进运行时，事件期按窗口命中并调用闭包。闭包捕获 `MutableState`（Copy），
//! 直接 `set` 即可标脏读者并触发重组，无需经过宿主 `ComposeContext::setState` 中转。
//!
//! 状态挂在运行时扩展槽（与 `RUNTIME` 同生命周期，但无新增 thread_local），按 `WindowId`
//! 隔离；每帧 `beginWindow` 清空后由重组重新登记，语义与 `draw_commands` 完全对称。

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::runtime::extension;
use crate::runtime::WindowId;

/// 平台无关的按键语义：desktop 事件层把 winit 逻辑键归一到此枚举，控件只关心语义。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InteractionKey {
    /// 单个可打印字符（已归一大小写前的原始字符）。
    Character(char),
    /// 输入法提交的一段文本（中文等 IME 组合输出）。
    Commit(String),
    /// 输入法组合中的预编辑文本（尚未提交，光标位置由控件临时显示）。
    Preedit(String),
    /// 输入法组合结束 / 取消，控件应清除预编辑显示。
    ImeDisabled,
    Backspace,
    Delete,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    /// Home / End：光标跳到行首 / 行尾。
    Home,
    End,
    /// Shift + 方向 / Home / End：扩展选择区。
    SelectLeft,
    SelectRight,
    SelectUp,
    SelectDown,
    SelectHome,
    SelectEnd,
    /// Ctrl/⌘ 组合键（desktop 层按修饰键归一，控件只认语义）。
    Copy,
    Cut,
    Paste,
    SelectAll,
    Escape,
    Enter,
    Tab,
    /// 其它按键（不参与语义匹配，仅占位）。
    Other,
}

impl InteractionKey {
    /// 是否为 ASCII 数字字符。
    pub fn isAsciiDigit(&self) -> bool {
        matches!(self, InteractionKey::Character(c) if c.is_ascii_digit())
    }

    /// 取字符值（非 Character 返回 None）。
    pub fn asChar(&self) -> Option<char> {
        match self {
            InteractionKey::Character(c) => Some(*c),
            _ => None,
        }
    }
}

/// 一个可点击矩形及其行为。后登记者命中优先（浮层覆盖底层），与旧 `hitClick` 一致。
#[derive(Clone)]
pub struct HitRegion {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    action: Rc<dyn Fn()>,
}

impl HitRegion {
    pub fn new(
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        action: impl Fn() + 'static,
    ) -> Self {
        Self { x, y, width, height, action: Rc::new(action) }
    }

    /// 矩形是否包含点（闭区间，与旧 `hitClick` 一致）。
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }

    fn invoke(&self) {
        (self.action)();
    }
}

/// 一个键盘处理器：返回 true 表示消费该按键（阻止继续分发给其它处理器 / 全局快捷键）。
#[derive(Clone)]
pub struct KeyHandler {
    action: Rc<dyn Fn(&InteractionKey) -> bool>,
}

impl KeyHandler {
    pub fn new(action: impl Fn(&InteractionKey) -> bool + 'static) -> Self {
        Self { action: Rc::new(action) }
    }

    fn invoke(&self, key: &InteractionKey) -> bool {
        (self.action)(key)
    }
}

/// 指针交互的生命周期阶段。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerPhase {
    /// 左键按下：命中后开始捕获拖动。
    Down,
    /// 指针移动：拖动中，指针可能已移出原矩形。
    Move,
    /// 左键抬起：结束拖动。
    Up,
    /// 交互取消（失焦 / Escape）：释放捕获。
    Cancel,
}

/// 指针事件：携带当前坐标与拖动起点，供控件回调计算值。
#[derive(Clone, Copy, Debug)]
pub struct PointerInputEvent {
    pub phase: PointerPhase,
    pub x: f32,
    pub y: f32,
    /// 拖动起点的 x（`Down` 时的指针位置）。
    pub startX: f32,
    /// 拖动起点的 y。
    pub startY: f32,
}

/// 一个可拖动区域及其回调。回调返回 true 表示消费该事件并捕获后续拖动。
#[derive(Clone)]
pub struct PointerRegion {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// 纯悬停观察区：不参与 `Down` 捕获（避免抢走同矩形可点击区的点击），
    /// 只在 `dispatchHover` 的悬停移动里接收 `Move`。
    hoverOnly: bool,
    action: Rc<dyn Fn(&PointerInputEvent) -> bool>,
}

impl PointerRegion {
    pub fn new(
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        action: impl Fn(&PointerInputEvent) -> bool + 'static,
    ) -> Self {
        Self { x, y, width, height, hoverOnly: false, action: Rc::new(action) }
    }

    /// 悬停观察区：不参与 `Down` 捕获，只在指针移动（未捕获）时接收 `Move`。
    pub fn newHover(
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        action: impl Fn(&PointerInputEvent) -> bool + 'static,
    ) -> Self {
        Self { x, y, width, height, hoverOnly: true, action: Rc::new(action) }
    }

    /// 矩形是否包含点（闭区间，与 `HitRegion` 一致）。
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }

    fn invoke(&self, event: &PointerInputEvent) -> bool {
        (self.action)(event)
    }
}

/// 跨帧保留的拖动捕获：持有命中区域的回调副本与起点。
#[derive(Clone)]
struct DragCapture {
    region: PointerRegion,
    startX: f32,
    startY: f32,
}

/// 一个滚轮响应区及其回调。回调参数纵向像素增量（向下为正），返回 true 表示消费。
#[derive(Clone)]
pub struct WheelRegion {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    action: Rc<dyn Fn(f32) -> bool>,
}

impl WheelRegion {
    pub fn new(
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        action: impl Fn(f32) -> bool + 'static,
    ) -> Self {
        Self { x, y, width, height, action: Rc::new(action) }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.width && py >= self.y && py <= self.y + self.height
    }

    fn invoke(&self, delta_y: f32) -> bool {
        (self.action)(delta_y)
    }
}

/// 每个窗口的交互登记表。
#[derive(Default)]
struct WindowInteractions {
    hits: Vec<HitRegion>,
    keys: Vec<KeyHandler>,
    pointers: Vec<PointerRegion>,
    wheels: Vec<WheelRegion>,
    /// 正在进行的拖动捕获：不随每帧 `beginWindow` 清空。
    drag: Option<DragCapture>,
}

impl WindowInteractions {
    /// 新帧只清空当帧登记的命中 / 键盘 / 指针 / 滚轮区，保留跨事件的拖动捕获。
    fn beginFrame(&mut self) {
        self.hits.clear();
        self.keys.clear();
        self.pointers.clear();
        self.wheels.clear();
    }
}

/// 全局交互注册表（挂在运行时扩展槽，按窗口隔离）。
#[derive(Default)]
pub struct InteractionRegistry {
    windows: HashMap<WindowId, WindowInteractions>,
}

fn registry() -> Rc<RefCell<InteractionRegistry>> {
    extension::<InteractionRegistry>()
}

/// 开始新的一帧：清空该窗口上一帧登记的命中 / 键盘 / 指针区（与 draw_commands 对称）。
/// 跨事件的拖动捕获被保留，否则按下与移动分属两帧会丢失拖动。
pub fn beginWindow(window: WindowId) {
    registry()
        .borrow_mut()
        .windows
        .entry(window)
        .or_default()
        .beginFrame();
}

type RegistryHandle = Rc<RefCell<InteractionRegistry>>;

pub(crate) fn pushHitIn(registry: &RegistryHandle, window: WindowId, region: HitRegion) {
    registry.borrow_mut().windows.entry(window).or_default().hits.push(region);
}

pub(crate) fn pushKeyIn(registry: &RegistryHandle, window: WindowId, handler: KeyHandler) {
    registry.borrow_mut().windows.entry(window).or_default().keys.push(handler);
}

pub(crate) fn pushPointerIn(registry: &RegistryHandle, window: WindowId, region: PointerRegion) {
    registry.borrow_mut().windows.entry(window).or_default().pointers.push(region);
}

pub(crate) fn pushWheelIn(registry: &RegistryHandle, window: WindowId, region: WheelRegion) {
    registry.borrow_mut().windows.entry(window).or_default().wheels.push(region);
}

/// 把命中区追加到窗口登记表（供重放路径复用）。
pub(crate) fn pushHit(window: WindowId, region: HitRegion) {
    pushHitIn(&registry(), window, region);
}

/// 把键盘处理器追加到窗口登记表（供重放路径复用）。
pub(crate) fn pushKey(window: WindowId, handler: KeyHandler) {
    pushKeyIn(&registry(), window, handler);
}

/// 把指针区追加到窗口登记表（供重放路径复用）。
pub(crate) fn pushPointer(window: WindowId, region: PointerRegion) {
    pushPointerIn(&registry(), window, region);
}

/// 把滚轮区追加到窗口登记表（供重放路径复用）。
pub(crate) fn pushWheel(window: WindowId, region: WheelRegion) {
    pushWheelIn(&registry(), window, region);
}

/// 控件在组合期登记一个可点击矩形。
pub fn registerHit(window: WindowId, region: HitRegion) {
    pushHit(window, region);
}

/// 控件在组合期登记一个键盘处理器（后登记者优先，与命中一致）。
pub fn registerKey(window: WindowId, handler: KeyHandler) {
    pushKey(window, handler);
}

/// 控件在组合期登记一个可拖动区域。
pub fn registerPointer(window: WindowId, region: PointerRegion) {
    pushPointer(window, region);
}

/// 控件在组合期登记一个滚轮响应区。
pub fn registerWheel(window: WindowId, region: WheelRegion) {
    pushWheel(window, region);
}

/// 滚轮分发：逆序命中指针所在的滚轮区，第一个返回 true 的回调消费该事件。
/// 返回本事件是否被控件消费。`deltaY` 为纵向像素增量（向下为正）。
pub fn dispatchWheel(window: WindowId, px: f32, py: f32, deltaY: f32) -> bool {
    let regions = registry()
        .borrow()
        .windows
        .get(&window)
        .map(|w| w.wheels.clone())
        .unwrap_or_default();
    for region in regions.iter().rev() {
        if region.contains(px, py) && region.invoke(deltaY) {
            return true;
        }
    }
    false
}

/// 派发指针事件。
///
/// * `Down`：逆序命中指针区（跳过纯悬停区），调用其回调；回调返回 true 时捕获该区域，
///   后续 `Move` 即使指针移出原矩形也持续回调（对齐 Compose 的 pointerInput 捕获语义）。
/// * `Move` / `Up` / `Cancel`：只回调当前捕获；`Up` / `Cancel` 后释放捕获。
///
/// 返回本事件是否被控件消费。`Down` 未命中 / 未捕获时返回 false，宿主可回退到外壳逻辑。
pub fn dispatchPointer(window: WindowId, phase: PointerPhase, x: f32, y: f32) -> bool {
    enum Pending {
        Down(PointerRegion),
        Captured(DragCapture, PointerInputEvent),
        None,
    }

    // 先读出要调用的回调（clone 避免持 borrow 调用用户代码），调用后再更新捕获状态。
    let pending = {
        let registry = registry();
        let borrowed = registry.borrow();
        let Some(state) = borrowed.windows.get(&window) else {
            return false;
        };
        match phase {
            PointerPhase::Down => state
                .pointers
                .iter()
                .rev()
                .find(|region| region.contains(x, y) && !region.hoverOnly)
                .cloned()
                .map(Pending::Down)
                .unwrap_or(Pending::None),
            PointerPhase::Move | PointerPhase::Up | PointerPhase::Cancel => state
                .drag
                .as_ref()
                .map(|capture| {
                    let event = PointerInputEvent {
                        phase,
                        x,
                        y,
                        startX: capture.startX,
                        startY: capture.startY,
                    };
                    Pending::Captured(capture.clone(), event)
                })
                .unwrap_or(Pending::None),
        }
    };

    match pending {
        Pending::Down(region) => {
            let event = PointerInputEvent { phase, x, y, startX: x, startY: y };
            let consumed = region.invoke(&event);
            if consumed {
                if let Some(state) = registry().borrow_mut().windows.get_mut(&window) {
                    state.drag = Some(DragCapture { region, startX: x, startY: y });
                }
            }
            consumed
        }
        Pending::Captured(capture, event) => {
            let consumed = capture.region.invoke(&event);
            if matches!(phase, PointerPhase::Up | PointerPhase::Cancel) {
                if let Some(state) = registry().borrow_mut().windows.get_mut(&window) {
                    state.drag = None;
                }
            }
            consumed
        }
        Pending::None => false,
    }
}

/// 是否正在进行拖动捕获（宿主据此在移动事件里优先让控件消费）。
pub fn hasPointerCapture(window: WindowId) -> bool {
    registry()
        .borrow()
        .windows
        .get(&window)
        .map(|state| state.drag.is_some())
        .unwrap_or(false)
}

/// 悬停派发：把未捕获的指针移动通知给所有命中矩形内的纯悬停区。
///
/// `Modifier.hoverable` 注册的是观察者，不参与 `Down` 捕获（否则会抢走同矩形
/// 可点击区的点击）；宿主在 `CursorMoved` 且无捕获时调用本函数驱动悬停边沿。
/// 返回是否有悬停区接收该移动。
pub fn dispatchHover(window: WindowId, x: f32, y: f32) -> bool {
    let event = PointerInputEvent { phase: PointerPhase::Move, x, y, startX: x, startY: y };
    let regions = registry()
        .borrow()
        .windows
        .get(&window)
        .map(|w| w.pointers.clone())
        .unwrap_or_default();
    let mut delivered = false;
    for region in regions.iter().rev() {
        if region.hoverOnly && region.contains(x, y) {
            region.invoke(&event);
            delivered = true;
        }
    }
    delivered
}

/// 命中测试：逆序扫描，后登记者优先；命中后调用其动作，返回是否命中。
pub fn hitTest(window: WindowId, px: f32, py: f32) -> bool {
    let hit = registry()
        .borrow()
        .windows
        .get(&window)
        .and_then(|w| w.hits.iter().rev().find(|r| r.contains(px, py)).cloned());
    if let Some(region) = hit {
        region.invoke();
        true
    } else {
        false
    }
}

/// 命中测试（只读）：返回该点是否落在任一登记矩形内，不触发动作。
pub fn containsHit(window: WindowId, px: f32, py: f32) -> bool {
    registry()
        .borrow()
        .windows
        .get(&window)
        .map(|w| w.hits.iter().any(|r| r.contains(px, py)))
        .unwrap_or(false)
}

/// 键盘分发：后登记者优先，第一个返回 true 的处理器消费该键；返回是否被消费。
pub fn dispatchKey(window: WindowId, key: &InteractionKey) -> bool {
    let handlers = registry()
        .borrow()
        .windows
        .get(&window)
        .map(|w| w.keys.clone())
        .unwrap_or_default();
    for handler in handlers.iter().rev() {
        if handler.invoke(key) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::mutableStateOf;

    #[test]
    fn hit_test_invokes_latest_registered_action() {
        let window = WindowId(1);
        let state = mutableStateOf(0_u32);
        beginWindow(window);
        let s = state;
        registerHit(window, HitRegion::new(0.0, 0.0, 100.0, 100.0, move || s.set(1)));
        let s = state;
        registerHit(window, HitRegion::new(10.0, 10.0, 20.0, 20.0, move || s.set(2)));
        assert!(hitTest(window, 15.0, 15.0));
        assert_eq!(state.get(), 2, "后登记的矩形命中并覆盖先登记者");
        assert!(hitTest(window, 5.0, 5.0));
        assert_eq!(state.get(), 1);
        assert!(!hitTest(window, 200.0, 200.0));
    }

    #[test]
    fn begin_window_clears_previous_frame() {
        let window = WindowId(2);
        let state = mutableStateOf(0_u32);
        beginWindow(window);
        let s = state;
        registerHit(window, HitRegion::new(0.0, 0.0, 10.0, 10.0, move || s.set(9)));
        beginWindow(window);
        assert!(!containsHit(window, 5.0, 5.0), "新帧清空上帧登记");
    }

    #[test]
    fn skipped_restart_group_replays_interaction() {
        // 被跳过的 restart group 必须重放其交互登记，否则控件组停止重组后点击失效。
        use crate::runtime::{Changed, ComposeContext, currentComposer, enterComposer};
        let context = ComposeContext::new();
        let window = context.createWindow();
        let state = mutableStateOf(0_u32);
        let site = 0x1234_u64;

        // 首轮：执行组内登记命中区。
        context.recompose(window, |_| {
            let c = currentComposer();
            let _guard = enterComposer(c);
            c.startRestartGroup(site, Changed::UNKNOWN);
            c.registerHit(0.0, 0.0, 50.0, 50.0, {
                let s = state;
                move || s.set(1)
            });
            c.endRestartGroup();
        });
        assert_eq!(state.get(), 0);
        assert!(hitTest(window, 10.0, 10.0));
        assert_eq!(state.get(), 1);

        // 次轮：Changed::NONE → 组被跳过，靠重放恢复命中区。
        state.set(0);
        context.recompose(window, |_| {
            let c = currentComposer();
            let _guard = enterComposer(c);
            let restart = c.startRestartGroup(site, Changed::NONE);
            if crate::runtime::restartGroupShouldExecute(&restart) {
                c.registerHit(0.0, 0.0, 50.0, 50.0, move || state.set(99));
            }
            c.endRestartGroup();
        });
        assert!(containsHit(window, 10.0, 10.0), "被跳过组的命中区应由重放恢复");
    }

    #[test]
    fn pointer_drag_captures_and_survives_new_frame() {
        let window = WindowId(7);
        let state = mutableStateOf(0.0_f32);
        beginWindow(window);
        let s = state;
        registerPointer(window, PointerRegion::new(0.0, 0.0, 100.0, 20.0, move |event| {
            if matches!(event.phase, PointerPhase::Down | PointerPhase::Move) {
                s.set(event.x);
            }
            true
        }));

        // Down 命中并捕获；Move 即使越过原矩形右边界仍持续回调（捕获语义）。
        assert!(dispatchPointer(window, PointerPhase::Down, 10.0, 5.0));
        assert_eq!(state.get(), 10.0);
        assert!(hasPointerCapture(window));

        // 新帧重登记（beginWindow 不应清掉捕获）。
        beginWindow(window);
        assert!(hasPointerCapture(window));
        assert!(dispatchPointer(window, PointerPhase::Move, 250.0, 5.0));
        assert_eq!(state.get(), 250.0);

        // Up 释放捕获。
        assert!(dispatchPointer(window, PointerPhase::Up, 250.0, 5.0));
        assert!(!hasPointerCapture(window));
        assert!(!dispatchPointer(window, PointerPhase::Move, 300.0, 5.0));
        assert_eq!(state.get(), 250.0, "捕获释放后移动不再写值");
    }

    #[test]
    fn pointer_down_outside_region_is_not_captured() {
        let window = WindowId(8);
        let state = mutableStateOf(0_u32);
        beginWindow(window);
        let s = state;
        registerPointer(window, PointerRegion::new(0.0, 0.0, 10.0, 10.0, move |_| {
            s.set(s.get() + 1);
            true
        }));
        assert!(!dispatchPointer(window, PointerPhase::Down, 50.0, 50.0));
        assert!(!hasPointerCapture(window));
        assert_eq!(state.get(), 0);
    }

    #[test]
    fn key_dispatch_consumes_in_reverse_order() {
        let window = WindowId(3);
        let state = mutableStateOf('a');
        beginWindow(window);
        let s = state;
        registerKey(window, KeyHandler::new(move |k| {
            if let Some(c) = k.asChar() {
                s.set(c);
                true
            } else {
                false
            }
        }));
        let key = InteractionKey::Character('7');
        assert!(dispatchKey(window, &key));
        assert_eq!(state.get(), '7');
        assert!(!dispatchKey(window, &InteractionKey::Escape));
    }

    #[test]
    fn hover_region_does_not_capture_or_block_click() {
        // hoverable 是纯观察区：Down 不捕获（不抢同矩形可点击区的点击），
        // 移动经 dispatchHover 通知进入边沿。
        let window = WindowId(9);
        let clicked = mutableStateOf(0_u32);
        let entered = mutableStateOf(0_u32);
        beginWindow(window);
        let c = clicked;
        registerHit(window, HitRegion::new(0.0, 0.0, 50.0, 50.0, move || c.set(c.get() + 1)));
        let e = entered;
        registerPointer(window, PointerRegion::newHover(0.0, 0.0, 50.0, 50.0, move |event| {
            if matches!(event.phase, PointerPhase::Move) {
                e.set(e.get() + 1);
            }
            true
        }));
        // Down 跳过悬停区：不消费、不捕获，点击仍由命中测试送达。
        assert!(!dispatchPointer(window, PointerPhase::Down, 10.0, 10.0));
        assert!(!hasPointerCapture(window));
        assert!(hitTest(window, 10.0, 10.0));
        assert_eq!(clicked.get(), 1, "悬停区不得吞掉同矩形的点击");
        // 未捕获的移动派发给悬停区（进入边沿）。
        assert!(dispatchHover(window, 10.0, 10.0));
        assert_eq!(entered.get(), 1);
        // 移出矩形不派发。
        assert!(!dispatchHover(window, 200.0, 200.0));
        assert_eq!(entered.get(), 1);
    }
}
