//! KMP 风格 `Modifier` 事件处理链：把点击 / 指针 / 键盘 / 拖拽 / 悬停 / 滚动
//! 统一表达为可 `then` 组合的 `EventModifier`，在组合期 `applyTo` 到目标矩形，
//! 由 runtime 的控件自登记交互表（`registerHit` / `registerPointer` / `registerKey`）
//! 在事件期命中并回调。
//!
//! 对齐 Jetpack Compose `Modifier.clickable` / `pointerInput` / `onKeyEvent` /
//! `draggable` / `hoverable` / `scrollable` 的形态与顺序语义；按本工程约束做同步近似：
//! 不引入协程 / `AwaitPointerEventScope`，`pointerInput` 用 `Fn(&PointerInputEvent)->bool`
//! 状态机，`draggable` 用 touchSlop + 捕获，`hoverable` 用进入 / 离开边沿检测。
//! 所有回调闭包捕获 `MutableState`（Copy）直接 `set` 即可触发定向重组。

use std::cell::RefCell;
use std::rc::Rc;

use rustmp_runtime::prelude::{
    composable, Composer, DrawCmd, InteractionKey, PointerInputEvent, PointerPhase,
};

/// 拖拽方向（对齐 `Orientation.Horizontal/Vertical`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragOrientation {
    Horizontal,
    Vertical,
}

/// 一次拖拽的语义参数（按 `PointerInputEvent` 的绝对坐标换算）。
#[derive(Clone, Debug)]
pub struct DragUpdate {
    /// 相对按下点的累计位移。
    pub deltaX: f32,
    pub deltaY: f32,
    /// 本帧相对上一帧的位移。
    pub changeX: f32,
    pub changeY: f32,
}

/// `EventModifier` 的元素。每个元素持有一个或多个回调闭包，故元素本身不可 `Copy`，
/// 与 foundation 的纯数据 `ModifierElement` 分离（布局 / 绘制仍走 foundation 链）。
#[derive(Clone)]
pub enum EventModifierElement {
    /// `Modifier.clickable(enabled, onClick)`：命中且抬起时触发点击。
    Clickable { enabled: bool, onClick: Rc<dyn Fn()> },
    /// `Modifier.combinedClickable`：单击 / 双击 / 长按，依时间阈值互斥。
    CombinedClickable {
        enabled: bool,
        onClick: Rc<dyn Fn()>,
        onDoubleClick: Option<Rc<dyn Fn()>>,
        onLongClick: Option<Rc<dyn Fn()>>,
    },
    /// `Modifier.pointerInput`：底层指针状态机；返回 true 消费并捕获拖动。
    PointerInput { key: u64, handler: Rc<dyn Fn(&PointerInputEvent) -> bool> },
    /// `Modifier.draggable`：超过 touchSlop 后按方向回调位移。
    Draggable {
        enabled: bool,
        orientation: DragOrientation,
        onDrag: Rc<dyn Fn(DragUpdate)>,
    },
    /// `Modifier.hoverable`：指针进入 / 离开矩形边沿回调。
    Hoverable {
        enabled: bool,
        onEnter: Rc<dyn Fn()>,
        onExit: Rc<dyn Fn()>,
    },
    /// `Modifier.scrollable`：把纵向指针位移归一为滚动增量（像素）。
    Scrollable {
        enabled: bool,
        onScroll: Rc<dyn Fn(f32)>,
    },
    /// `Modifier.onKeyEvent`：键盘语义键处理器，返回 true 表示消费。
    OnKeyEvent { handler: Rc<dyn Fn(&InteractionKey) -> bool> },
}

impl EventModifierElement {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Clickable { .. } => "Clickable",
            Self::CombinedClickable { .. } => "CombinedClickable",
            Self::PointerInput { .. } => "PointerInput",
            Self::Draggable { .. } => "Draggable",
            Self::Hoverable { .. } => "Hoverable",
            Self::Scrollable { .. } => "Scrollable",
            Self::OnKeyEvent { .. } => "OnKeyEvent",
        }
    }
}

/// 对齐 Jetpack Compose 的统一 `Modifier`：布局链 + 事件链组合成一个值链。
///
/// 控件公开签名接收 `Modifier`，在控件内部调用 `applyTo` 落地事件，
/// 调用方用 `Modifier::new().click { ... }` 声明交互，而不是在外部手写命中表。
#[derive(Clone, Default)]
pub struct Modifier {
    layout: rustmp_foundation::Modifier,
    events: EventModifier,
}

impl Modifier {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn then(mut self, other: Self) -> Self {
        self.layout = self.layout.then(other.layout);
        self.events = self.events.then(other.events);
        self
    }

    pub fn isEmpty(&self) -> bool {
        self.layout.isEmpty() && self.events.isEmpty()
    }

    pub fn layout(&self) -> &rustmp_foundation::Modifier {
        &self.layout
    }

    pub fn events(&self) -> &EventModifier {
        &self.events
    }

    /// `Modifier.click { ... }`：启用态点击。
    pub fn click(self, onClick: impl Fn() + 'static) -> Self {
        let events = self.events.then(EventModifier::click(onClick));
        Self { layout: self.layout, events }
    }

    pub fn clickable(self, enabled: bool, onClick: impl Fn() + 'static) -> Self {
        let events = self.events.then(EventModifier::clickable(enabled, onClick));
        Self { layout: self.layout, events }
    }

    pub fn pointerInput(
        self,
        key: u64,
        handler: impl Fn(&PointerInputEvent) -> bool + 'static,
    ) -> Self {
        let events = self.events.then(EventModifier::pointerInput(key, handler));
        Self { layout: self.layout, events }
    }

    pub fn draggable(
        self,
        enabled: bool,
        orientation: DragOrientation,
        onDrag: impl Fn(DragUpdate) + 'static,
    ) -> Self {
        let events = self.events.then(EventModifier::draggable(enabled, orientation, onDrag));
        Self { layout: self.layout, events }
    }

    pub fn hoverable(self, enabled: bool, onEnter: impl Fn() + 'static, onExit: impl Fn() + 'static) -> Self {
        let events = self.events.then(EventModifier::hoverable(enabled, onEnter, onExit));
        Self { layout: self.layout, events }
    }

    pub fn scrollable(self, enabled: bool, onScroll: impl Fn(f32) + 'static) -> Self {
        let events = self.events.then(EventModifier::scrollable(enabled, onScroll));
        Self { layout: self.layout, events }
    }

    pub fn onKeyEvent(self, handler: impl Fn(&InteractionKey) -> bool + 'static) -> Self {
        let events = self.events.then(EventModifier::onKeyEvent(handler));
        Self { layout: self.layout, events }
    }

    /// `Modifier.offset(x, y)`：把内容原点平移 `(x, y)`，对齐 Jetpack Compose。
    pub fn offset(self, x: f32, y: f32) -> Self {
        Self { layout: self.layout.offset(x, y), events: self.events }
    }

    /// `Modifier.size(width, height)`：固定布局尺寸。
    pub fn size(self, width: f32, height: f32) -> Self {
        Self { layout: self.layout.then(rustmp_foundation::size(width, height)), events: self.events }
    }

    /// `Modifier.width(width)`：固定宽度，不约束高度。
    pub fn width(self, width: f32) -> Self {
        Self { layout: self.layout.then(rustmp_foundation::width(width)), events: self.events }
    }

    /// `Modifier.height(height)`：固定高度，不约束宽度。
    pub fn height(self, height: f32) -> Self {
        Self { layout: self.layout.then(rustmp_foundation::height(height)), events: self.events }
    }

    /// `Modifier.fillMaxSize()`：填满可用空间。
    pub fn fillMaxSize(self) -> Self {
        Self { layout: self.layout.then(rustmp_foundation::fillMaxSize(1.0)), events: self.events }
    }

    /// `Modifier.padding(all)`：四边内边距。
    pub fn padding(self, all: f32) -> Self {
        Self { layout: self.layout.then(rustmp_foundation::paddingAll(all)), events: self.events }
    }

    /// `ColumnScope.weight` / `RowScope.weight`：弹性权重，按剩余主轴空间比例分配。
    pub fn weight(self, weight: f32) -> Self {
        Self { layout: self.layout.weight(weight), events: self.events }
    }

    /// `ColumnScope.align` / `RowScope.align`：交叉轴对齐。
    pub fn align(self, alignment: rustmp_foundation::CrossAlignment) -> Self {
        Self { layout: self.layout.align(alignment), events: self.events }
    }

    /// `Modifier.weight` 的权重值（0 表示固定尺寸）。
    pub fn weightValue(&self) -> f32 {
        self.layout.weightValue()
    }

    /// `Modifier.align` 的交叉轴对齐。
    pub fn alignValue(&self) -> Option<rustmp_foundation::CrossAlignment> {
        self.layout.alignValue()
    }

    /// `Modifier.offset` + `Modifier.padding` 累积的原点偏移。
    pub fn offsetValue(&self) -> (f32, f32) {
        self.layout.offsetValue()
    }

    /// `Modifier.size`/`Modifier.width` 声明的固定宽度（未声明返回 None）。
    pub fn fixedWidth(&self) -> Option<f32> {
        self.layout.foldIn(None, |acc, element| match *element {
            rustmp_foundation::ModifierElement::Size { width: Some(width), .. } => Some(width),
            _ => acc,
        })
    }

    /// `Modifier.size`/`Modifier.height` 声明的固定高度（未声明返回 None）。
    pub fn fixedHeight(&self) -> Option<f32> {
        self.layout.foldIn(None, |acc, element| match *element {
            rustmp_foundation::ModifierElement::Size { height: Some(height), .. } => Some(height),
            _ => acc,
        })
    }

    /// 解析布局链：padding/size/background/border 统一交给 foundation::resolveModifier。
    pub fn resolve(&self, width: f32, height: f32) -> rustmp_foundation::ResolvedModifier {
        let constraints = rustmp_foundation::Constraints::new(
            0,
            width.ceil() as i32,
            0,
            height.ceil() as i32,
        );
        rustmp_foundation::resolveModifier(&self.layout, constraints, width, height, 1.0)
    }

    /// 在控件坐标内发射布局装饰命令（背景 / 边框等），并平移到控件左上角。
    pub fn drawLayout(
        &self,
        composer: &Composer,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) {
        for command in self.resolve(width, height).commands {
            match command {
                DrawCmd::Rect { x: rx, y: ry, width: rw, height: rh, color } => {
                    composer.draw(DrawCmd::Rect {
                        x: x + rx,
                        y: y + ry,
                        width: rw,
                        height: rh,
                        color,
                    });
                }
                DrawCmd::RRect { x: rx, y: ry, width: rw, height: rh, radius, color } => {
                    composer.draw(DrawCmd::RRect {
                        x: x + rx,
                        y: y + ry,
                        width: rw,
                        height: rh,
                        radius,
                        color,
                    });
                }
                DrawCmd::Path { mut points, closed, fill, stroke, strokeWidth } => {
                    for point in &mut points {
                        point.0 += x;
                        point.1 += y;
                    }
                    composer.draw(DrawCmd::Path { points, closed, fill, stroke, strokeWidth });
                }
                other => composer.draw(other),
            }
        }
    }

    /// 控件内部统一落地入口。
    pub fn applyTo(&self, composer: &Composer, x: f32, y: f32, width: f32, height: f32) -> usize {
        self.events.applyTo(composer, x, y, width, height)
    }
}

impl From<rustmp_foundation::Modifier> for Modifier {
    fn from(layout: rustmp_foundation::Modifier) -> Self {
        Self { layout, events: EventModifier::new() }
    }
}

impl std::fmt::Debug for Modifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Modifier")
            .field("layout", &self.layout)
            .field("events", &self.events.names())
            .finish()
    }
}

/// `Composer` 的 Modifier 布局扩展：把 `Modifier.offset/padding` 转成布局偏移，
/// 发射 `background/border` 装饰命令，并在同一偏移下执行子闭包。
/// 绘制命令与 `register*` 命中区因此自动与 Modifier 同位。
pub trait ComposerModifierExt {
    fn withModifier<R>(
        &self,
        modifier: &Modifier,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        content: impl FnOnce() -> R,
    ) -> R;
}

impl ComposerModifierExt for Composer {
    fn withModifier<R>(
        &self,
        modifier: &Modifier,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        content: impl FnOnce() -> R,
    ) -> R {
        let (dx, dy) = modifier.offsetValue();
        self.withLayoutOffset(dx, dy, || {
            modifier.drawLayout(self, x, y, width, height);
            content()
        })
    }
}

/// 对齐 `androidx.compose.ui.Modifier` 的事件侧链；`then` 保持登记顺序。
#[derive(Clone, Default)]
pub struct EventModifier {
    elements: Vec<EventModifierElement>,
}

impl EventModifier {
    pub fn new() -> Self {
        Self::default()
    }

    /// 对齐 `Modifier.then`：事件按链序登记（后登记者命中优先，与 runtime 逆序命中共存时以链序为准）。
    pub fn then(mut self, other: Self) -> Self {
        self.elements.extend(other.elements);
        self
    }

    pub fn thenIf(self, condition: bool, other: impl FnOnce() -> Self) -> Self {
        if condition { self.then(other()) } else { self }
    }

    pub fn isEmpty(&self) -> bool {
        self.elements.is_empty()
    }

    pub fn elements(&self) -> &[EventModifierElement] {
        &self.elements
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.elements.iter().map(|element| element.name()).collect()
    }

    /// `Modifier.clickable(enabled, onClick)`。
    pub fn clickable(enabled: bool, onClick: impl Fn() + 'static) -> Self {
        Self { elements: vec![EventModifierElement::Clickable { enabled, onClick: Rc::new(onClick) }] }
    }

    /// `Modifier.click(onClick)`：启用态的 clickable 简写。
    pub fn click(onClick: impl Fn() + 'static) -> Self {
        Self::clickable(true, onClick)
    }

    /// `Modifier.combinedClickable`：单击 / 双击 / 长按。
    pub fn combinedClickable(
        enabled: bool,
        onClick: impl Fn() + 'static,
        onDoubleClick: Option<impl Fn() + 'static>,
        onLongClick: Option<impl Fn() + 'static>,
    ) -> Self {
        Self {
            elements: vec![EventModifierElement::CombinedClickable {
                enabled,
                onClick: Rc::new(onClick),
                onDoubleClick: onDoubleClick.map(|f| Rc::new(f) as Rc<dyn Fn()>),
                onLongClick: onLongClick.map(|f| Rc::new(f) as Rc<dyn Fn()>),
            }],
        }
    }

    /// `Modifier.pointerInput(key) { ... }` 的同步近似。
    pub fn pointerInput(
        key: u64,
        handler: impl Fn(&PointerInputEvent) -> bool + 'static,
    ) -> Self {
        Self { elements: vec![EventModifierElement::PointerInput { key, handler: Rc::new(handler) }] }
    }

    /// `Modifier.draggable`：超过 `touchSlop` 后按方向回调。
    pub fn draggable(
        enabled: bool,
        orientation: DragOrientation,
        onDrag: impl Fn(DragUpdate) + 'static,
    ) -> Self {
        Self {
            elements: vec![EventModifierElement::Draggable {
                enabled,
                orientation,
                onDrag: Rc::new(onDrag),
            }],
        }
    }

    /// `Modifier.hoverable(onEnter, onExit)`。
    pub fn hoverable(
        enabled: bool,
        onEnter: impl Fn() + 'static,
        onExit: impl Fn() + 'static,
    ) -> Self {
        Self {
            elements: vec![EventModifierElement::Hoverable {
                enabled,
                onEnter: Rc::new(onEnter),
                onExit: Rc::new(onExit),
            }],
        }
    }

    /// `Modifier.scrollable`：纵向指针位移归一为滚动像素。
    pub fn scrollable(enabled: bool, onScroll: impl Fn(f32) + 'static) -> Self {
        Self {
            elements: vec![EventModifierElement::Scrollable { enabled, onScroll: Rc::new(onScroll) }],
        }
    }

    /// `Modifier.onKeyEvent`：键盘处理器，返回 true 表示消费。
    pub fn onKeyEvent(handler: impl Fn(&InteractionKey) -> bool + 'static) -> Self {
        Self { elements: vec![EventModifierElement::OnKeyEvent { handler: Rc::new(handler) }] }
    }

    /// 把事件链登记到组合期 Composer 的指定矩形。返回登记的元素数（enabled 的项）。
    /// 必须在 `#[composable]` 函数体内调用（依赖 `currentComposer` 上下文）。
    pub fn applyTo(&self, composer: &Composer, x: f32, y: f32, width: f32, height: f32) -> usize {
        let mut applied = 0;
        for element in &self.elements {
            match element {
                EventModifierElement::Clickable { enabled, onClick } => {
                    if *enabled {
                        let action = onClick.clone();
                        composer.registerHit(x, y, width, height, move || action());
                        applied += 1;
                    }
                }
                EventModifierElement::CombinedClickable { enabled, onClick, onDoubleClick, onLongClick } => {
                    if *enabled {
                        applied += applyCombined(
                            composer, x, y, width, height,
                            onClick.clone(), onDoubleClick.clone(), onLongClick.clone(),
                        );
                    }
                }
                EventModifierElement::PointerInput { key: _, handler } => {
                    let action = handler.clone();
                    composer.registerPointer(x, y, width, height, move |event| action(event));
                    applied += 1;
                }
                EventModifierElement::Draggable { enabled, orientation, onDrag } => {
                    if *enabled {
                        applied += applyDraggable(
                            composer, x, y, width, height, *orientation, onDrag.clone(),
                        );
                    }
                }
                EventModifierElement::Hoverable { enabled, onEnter, onExit } => {
                    if *enabled {
                        applied += applyHoverable(
                            composer, x, y, width, height, onEnter.clone(), onExit.clone(),
                        );
                    }
                }
                EventModifierElement::Scrollable { enabled, onScroll } => {
                    if *enabled {
                        let action = onScroll.clone();
                        composer.registerWheel(x, y, width, height, move |delta_y| {
                            action(delta_y);
                            true
                        });
                        applied += 1;
                    }
                }
                EventModifierElement::OnKeyEvent { handler } => {
                    let action = handler.clone();
                    composer.registerKey(move |key| action(key));
                    applied += 1;
                }
            }
        }
        applied
    }
}

/// `combinedClickable` 的同步状态机：按下记住时间与起点；抬起时按间隔与位移判定
/// 双击 / 单击；长按由一个轻量定时阈值在 Move/Cancel 前结算（无协程，靠帧事件驱动）。
fn applyCombined(
    composer: &Composer,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    onClick: Rc<dyn Fn()>,
    onDoubleClick: Option<Rc<dyn Fn()>>,
    onLongClick: Option<Rc<dyn Fn()>>,
) -> usize {
    const DOUBLE_TAP_MS: u128 = 300;
    const LONG_PRESS_MS: u128 = 500;
    const TAP_SLOP: f32 = 8.0;

    let state = Rc::new(RefCell::new(CombinedState {
        downAt: 0,
        downX: 0.0,
        downY: 0.0,
        lastTapAt: 0,
        longFired: false,
    }));
    let s = state.clone();
    let click = onClick.clone();
    let double = onDoubleClick.clone();
    let long = onLongClick.clone();
    composer.registerPointer(x, y, width, height, move |event| {
        let now = nowMillis();
        let mut st = s.borrow_mut();
        match event.phase {
            PointerPhase::Down => {
                st.downAt = now;
                st.downX = event.x;
                st.downY = event.y;
                st.longFired = false;
                true
            }
            PointerPhase::Move => {
                let moved = (event.x - st.downX).hypot(event.y - st.downY) > TAP_SLOP;
                if moved && !st.longFired {
                    // 移动超过 slop：取消长按资格，但仍消费后续（gesture 依 touchSlop 处理）。
                    st.longFired = true;
                }
                true
            }
            PointerPhase::Up => {
                let held = now.saturating_sub(st.downAt);
                let moved = (event.x - st.downX).hypot(event.y - st.downY) > TAP_SLOP;
                if !moved && !st.longFired && held >= LONG_PRESS_MS {
                    if let Some(f) = &long {
                        f();
                        st.longFired = true;
                    }
                } else if !moved && held < LONG_PRESS_MS {
                    let since_last = now.saturating_sub(st.lastTapAt);
                    if since_last <= DOUBLE_TAP_MS {
                        if let Some(f) = &double {
                            st.lastTapAt = 0;
                            f();
                            return true;
                        }
                    }
                    st.lastTapAt = now;
                    click();
                }
                true
            }
            PointerPhase::Cancel => {
                st.longFired = true;
                true
            }
        }
    });
    1
}

struct CombinedState {
    downAt: u128,
    downX: f32,
    downY: f32,
    lastTapAt: u128,
    longFired: bool,
}

/// `draggable` 的同步状态机：Down 记起点；Move 超过 touchSlop 后按方向发 `DragUpdate`；
/// Up/Cancel 释放。返回 true 消费以便 desktop 捕获后续指针。
fn applyDraggable(
    composer: &Composer,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    orientation: DragOrientation,
    onDrag: Rc<dyn Fn(DragUpdate)>,
) -> usize {
    const TOUCH_SLOP: f32 = 4.0;
    let active = Rc::new(RefCell::new(false));
    let last = Rc::new(RefCell::new((0.0_f32, 0.0_f32)));
    let start = Rc::new(RefCell::new((0.0_f32, 0.0_f32)));
    let a = active.clone();
    let l = last.clone();
    let s = start.clone();
    composer.registerPointer(x, y, width, height, move |event| {
        match event.phase {
            PointerPhase::Down => {
                *a.borrow_mut() = true;
                *s.borrow_mut() = (event.x, event.y);
                *l.borrow_mut() = (event.x, event.y);
                true
            }
            PointerPhase::Move => {
                if !*a.borrow() {
                    return false;
                }
                let (sx, sy) = *s.borrow();
                let (lx, ly) = *l.borrow();
                let (dx, dy) = match orientation {
                    DragOrientation::Horizontal => (event.x - sx, 0.0),
                    DragOrientation::Vertical => (0.0, event.y - sy),
                };
                if dx.abs() + dy.abs() < TOUCH_SLOP && !*active.borrow() {
                    return true;
                }
                *l.borrow_mut() = (event.x, event.y);
                onDrag(DragUpdate {
                    deltaX: dx,
                    deltaY: dy,
                    changeX: event.x - lx,
                    changeY: event.y - ly,
                });
                true
            }
            PointerPhase::Up | PointerPhase::Cancel => {
                *a.borrow_mut() = false;
                true
            }
        }
    });
    1
}

/// `hoverable` 的同步状态机：用悬停移动的 Move / Up / Cancel 边沿推断进入 / 离开。
///
/// 注册为纯悬停观察区（`registerHover`）：不参与 `Down` 捕获，因此不会抢走同矩形
/// 可点击区的点击；宿主在 `CursorMoved` 且无拖动捕获时经 `dispatchHover` 派发移动。
/// 悬停区每帧随交互表重建，`inside` 状态在帧内跨事件保留、跨帧复位（同步近似）。
fn applyHoverable(
    composer: &Composer,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    onEnter: Rc<dyn Fn()>,
    onExit: Rc<dyn Fn()>,
) -> usize {
    let inside = Rc::new(RefCell::new(false));
    let flag = inside.clone();
    let enter = onEnter.clone();
    let exit = onExit.clone();
    composer.registerHover(x, y, width, height, move |event| {
        let mut is_in = flag.borrow_mut();
        match event.phase {
            PointerPhase::Down | PointerPhase::Move => {
                if !*is_in {
                    *is_in = true;
                    enter();
                }
                true
            }
            PointerPhase::Up | PointerPhase::Cancel => {
                if *is_in {
                    *is_in = false;
                    exit();
                }
                false
            }
        }
    });
    1
}

// ══════════════════════════ 组合入口 ══════════════════════════

/// 对齐 compose-rs `Clickable(modifier, onClick, content)`：把事件 Modifier 应用到
/// 指定矩形后执行内容闭包（内容绘制在命中区之上，二者互不干扰）。
///
/// `content` 必须为最后一个参数（宏层约定）。调用点无需手动碰 `currentComposer`，
/// 由本组合函数在组合期完成 `applyTo`。
#[composable]
pub fn Clickable(modifier: Modifier, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    modifier.applyTo(&composer, x, y, width, height);
    content();
}

/// 通用「带 Modifier 的盒子」：对齐 KMP `Box(modifier) { ... }` 的事件挂载形态。
#[composable]
pub fn BoxWithModifier(modifier: Modifier, content: impl FnOnce()) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    modifier.applyTo(&composer, x, y, width, height);
    content();
}

/// 单调毫秒时钟（仅用于 combinedClickable 的时间阈值，无全局状态）。
fn nowMillis() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustmp_runtime::prelude::{mutableStateOf, MutableState};

    #[test]
    fn event_modifier_chains_and_names_preserve_order() {
        let chain = EventModifier::click(|| {})
            .then(EventModifier::onKeyEvent(|_| false))
            .thenIf(true, || EventModifier::scrollable(true, |_| {}));
        assert_eq!(chain.names(), vec!["Clickable", "OnKeyEvent", "Scrollable"]);
        assert!(!chain.isEmpty());
    }

    #[test]
    fn then_if_false_skips_element() {
        let chain = EventModifier::click(|| {}).thenIf(false, || EventModifier::scrollable(true, |_| {}));
        assert_eq!(chain.names(), vec!["Clickable"]);
    }

    #[test]
    fn drag_update_helpers_are_constructible() {
        let update = DragUpdate { deltaX: 3.0, deltaY: 0.0, changeX: 1.0, changeY: 0.0 };
        assert_eq!(update.deltaX, 3.0);
        assert_eq!(update.changeX, 1.0);
    }

    #[test]
    fn clickable_apply_registers_hit_invoked_on_hit() {
        use rustmp_runtime::prelude::{beginInteractionWindow, hitInteraction, WindowId};
        let clicked: MutableState<u32> = mutableStateOf(0);
        let c = clicked;
        let modi = EventModifier::click(move || c.set(c.get() + 1));
        let window = WindowId(77001);
        beginInteractionWindow(window);
        let composer = Composer::forWindow(window);
        let applied = modi.applyTo(&composer, 0.0, 0.0, 10.0, 10.0);
        assert_eq!(applied, 1);
        assert!(hitInteraction(window, 5.0, 5.0));
        assert_eq!(clicked.get(), 1);
    }

    #[test]
    fn disabled_clickable_applies_nothing() {
        use rustmp_runtime::prelude::{beginInteractionWindow, hitInteraction, WindowId};
        let window = WindowId(77002);
        beginInteractionWindow(window);
        let composer = Composer::forWindow(window);
        let applied = EventModifier::clickable(false, || {}).applyTo(&composer, 0.0, 0.0, 10.0, 10.0);
        assert_eq!(applied, 0);
        assert!(!hitInteraction(window, 5.0, 5.0));
    }

    #[test]
    fn clickable_composable_registers_hit_and_runs_content() {
        use rustmp_runtime::prelude::{hitInteraction, rustmp_call, ComposeContext};
        let context = ComposeContext::new();
        let window = context.createWindow();
        let clicked: MutableState<u32> = mutableStateOf(0);
        let content_ran: MutableState<bool> = mutableStateOf(false);
        let c = clicked;
        let r = content_ran;
        context.recompose(window, |_| {
            rustmp_call!(Clickable, Modifier::new().click(move || c.set(c.get() + 1)).then(Modifier::new().offset(0.0, 0.0).size(20.0, 20.0)), move || {
                r.set(true);
            });
        });
        assert!(content_ran.get());
        assert!(hitInteraction(window, 10.0, 10.0));
        assert_eq!(clicked.get(), 1);
    }
}
