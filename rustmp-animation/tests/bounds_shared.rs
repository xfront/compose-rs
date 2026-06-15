//! 尺寸 / 边界动画与共享过渡验证：`animateContentSize` / `BoundsAnimation` /
//! `animateBounds` / `animateRectAsState` / `SharedTransitionScope`。
//!
//! 这些入口都在组合期登记跨帧状态（`remember` / `DisposableEffect`），因此统一走
//! `ComposeContext::recompose` + 固定调用点进入；帧推进用 [`rustmp_animation::driver::animationFrame`]
//! 的 [`tick`] 助手，对齐「调用方按帧推进」的帧驱动模型。
//!
//! 帧计数约定：首帧只确定动画的起始时间（playTime == 0），因此连续 `n` 帧后的播放时间
//! 恰为 `(n - 1) * 100ms`；所有规格都取 `tween(500, 0, LinearEasing)`，断言可按比例精确算出。

#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rustmp_animation::prelude::*;
use rustmp_runtime::prelude::{
    composable, rustmp_call, ComposeContext, Composer, MutableState, WindowId,
};

const MS: i64 = 1_000_000;
/// 首个帧时间戳，避开 0（`UNSPECIFIED_TIME` 的语义边界）。
const FRAME_START: i64 = 1_000_000_000;
/// 逐帧步长。
const STEP: i64 = 100 * MS;

/// 测试内独立的帧时钟游标，替代跨测试共享的 thread_local。
struct TestFrameClock {
    value: Cell<i64>,
}

impl TestFrameClock {
    fn new() -> Self {
        Self { value: Cell::new(FRAME_START) }
    }

    fn tick(&self, count: usize) {
        for _ in 0..count {
            let value = self.value.get();
            self.value.set(value + STEP);
            animationFrame(value);
        }
    }
}

/// 组合窗口夹具：析构时销毁窗口，顺带清掉本线程在册的帧回调。
struct Harness {
    context: ComposeContext,
    window: WindowId,
    clock: TestFrameClock,
}

impl Harness {
    fn new() -> Self {
        setDurationScale(1.0);
        let context = ComposeContext::new();
        let window = context.createWindow();
        Self { context, window, clock: TestFrameClock::new() }
    }

    fn state<T: 'static>(&self, value: T) -> MutableState<T> {
        self.context.createState(value)
    }

    fn run(&self, content: impl FnOnce(&mut Composer)) {
        self.context.recompose(self.window, content);
    }

    /// 连续推进 `count` 帧；首帧只确定动画的起始时间，故播放时间为 `(count - 1) * STEP`。
    fn tick(&self, count: usize) {
        self.clock.tick(count);
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        self.context.destroyWindow(self.window);
    }
}

/// 矩形逐分量比较（动画值是浮点，不能用 `==`）。
fn assert_rect(label: &str, actual: Rect, expected: Rect) {
    let tolerance = 1e-3;
    for (name, got, want) in [
        ("left", actual.left, expected.left),
        ("top", actual.top, expected.top),
        ("right", actual.right, expected.right),
        ("bottom", actual.bottom, expected.bottom),
    ] {
        assert!(
            (got - want).abs() <= tolerance,
            "{label}.{name} 期望 {want}，实际 {got}（rect {actual:?}）"
        );
    }
}

/// 500ms 线性规格，便于按比例精确断言。
fn linearBounds() -> BoundsTransform {
    BoundsTransform::new(|_, _| tween::<Rect>(500, 0, LINEAR_EASING))
}

/// 带规格与默认渲染建议的站点选项。
fn options() -> SharedElementOptions {
    SharedElementOptions {
        boundsTransform: Some(linearBounds()),
        ..SharedElementOptions::default()
    }
}

// ---------------------------------------------------------- animateContentSize

type SizeOut = Rc<RefCell<Option<AnimateContentSize>>>;
type SizeLog = Rc<RefCell<Vec<(IntSize, IntSize)>>>;

#[composable]
fn SizeProbe(
    natural: MutableState<IntSize>,
    enabled: MutableState<bool>,
    out: SizeOut,
    finished: SizeLog,
) {
    let size = composer.read(natural);
    if !composer.read(enabled) {
        return;
    }
    let listener: SizeFinishedListener = {
        let finished = finished.clone();
        Rc::new(move |start, end| finished.borrow_mut().push((start, end)))
    };
    let handle = animateContentSizeWith(
        size,
        tween::<IntSize>(500, 0, LINEAR_EASING),
        Alignment::Center,
        Some(listener),
    );
    *out.borrow_mut() = Some(handle);
}

fn call_size_probe(
    content: MutableState<IntSize>,
    enabled: MutableState<bool>,
    out: SizeOut,
    finished: SizeLog,
) {
    rustmp_call!(SizeProbe, content, enabled, out, finished);
}

#[test]
fn animate_content_size_ramps_and_listens_once() {
    let harness = Harness::new();
    let content = harness.state(IntSize::new(40, 20));
    let enabled = harness.state(true);
    let out: SizeOut = Rc::new(RefCell::new(None));
    let finished: SizeLog = Rc::new(RefCell::new(Vec::new()));

    harness.run(|_| call_size_probe(content, enabled, out.clone(), finished.clone()));
    let handle = out.borrow().clone().expect("handle");
    assert_eq!(handle.size(), IntSize::new(40, 20));
    assert_eq!(handle.offset(), IntOffset::new(0, 0), "尺寸相等时无偏移");
    assert!(!handle.isRunning());
    assert!(handle.isIdle());
    assert_eq!(handle.startSize(), Some(IntSize::new(40, 20)));
    assert!(finished.borrow().is_empty());

    // 内容自然尺寸变小：容器从上一轮尺寸起步，本帧还没推进。
    harness.context.setState(content, IntSize::new(30, 12));
    harness.run(|_| call_size_probe(content, enabled, out.clone(), finished.clone()));
    assert!(handle.isRunning());
    assert_eq!(handle.size(), IntSize::new(40, 20));
    assert_eq!(handle.startSize(), Some(IntSize::new(40, 20)));
    // 容器 40x20 摆放 30x12 的内容：居中留白 (5, 4)。
    assert_eq!(handle.offset(), IntOffset::new(5, 4));

    // 播放时间 200ms：线性走到 (36, 16.8)，`IntSize` 转换器四舍五入。
    harness.tick(3);
    harness.run(|_| call_size_probe(content, enabled, out.clone(), finished.clone()));
    assert_eq!(handle.size(), IntSize::new(36, 17));
    assert_eq!(handle.offset(), IntOffset::new(3, 3));

    // 播放时间抵达 500ms：动画结束，容器等于自然尺寸，监听只回一次。
    harness.tick(3);
    harness.run(|_| call_size_probe(content, enabled, out.clone(), finished.clone()));
    assert!(!handle.isRunning());
    assert!(handle.isIdle());
    assert_eq!(handle.size(), IntSize::new(30, 12));
    assert_eq!(handle.offset(), IntOffset::new(0, 0));
    assert_eq!(
        finished.borrow().as_slice(),
        &[(IntSize::new(40, 20), IntSize::new(30, 12))]
    );

    // 尺寸不变时重复组合不再重启动画。
    harness.run(|_| call_size_probe(content, enabled, out.clone(), finished.clone()));
    assert!(!handle.isRunning());
    assert_eq!(finished.borrow().len(), 1);
}

#[test]
fn animate_content_size_stops_when_leaving_composition() {
    let harness = Harness::new();
    let content = harness.state(IntSize::new(40, 20));
    let enabled = harness.state(true);
    let out: SizeOut = Rc::new(RefCell::new(None));
    let finished: SizeLog = Rc::new(RefCell::new(Vec::new()));

    harness.run(|_| call_size_probe(content, enabled, out.clone(), finished.clone()));
    let handle = out.borrow().clone().expect("handle");

    harness.context.setState(content, IntSize::new(10, 10));
    harness.run(|_| call_size_probe(content, enabled, out.clone(), finished.clone()));
    harness.tick(2);
    harness.run(|_| call_size_probe(content, enabled, out.clone(), finished.clone()));
    assert!(handle.isRunning(), "中途应在动画里");

    // 关掉开关：`animateContentSizeWith` 不再登记，`DisposableEffect` 触发 stop()。
    harness.context.setState(enabled, false);
    harness.run(|_| call_size_probe(content, enabled, out.clone(), finished.clone()));
    assert!(!handle.isRunning());
    assert!(handle.isIdle());
    assert_eq!(handle.startSize(), None, "stop 会丢掉本轮动画数据");

    // 停在被切断的值上，不会继续往目标走。
    let stalled = handle.size();
    harness.tick(4);
    assert_eq!(handle.size(), stalled);
    assert!(finished.borrow().is_empty(), "被打断不应触发 Finished 监听");
}

// ------------------------------------------------------- BoundsAnimation 直用

#[test]
fn bounds_animation_reacts_only_to_whole_pixel_targets() {
    let handle = BoundsAnimation::new(Some(linearBounds()), "bounds");
    let clock = TestFrameClock::new();
    assert!(handle.currentBounds().is_none(), "未上报前没有当前边界");
    assert!(handle.targetBounds().is_none());
    assert!(handle.isIdle());

    handle.updateTargetOffset(Offset::new(0.0, 0.0));
    handle.updateTargetSize(Size::new(100.0, 50.0));
    let first = handle.animate();
    assert_rect("首轮", first, Rect::new(0.0, 0.0, 100.0, 50.0));
    assert!(handle.isIdle(), "首轮没有 current，直接采用上报值");
    assert!(handle.bounds().is_none(), "空闲时不覆盖渲染层");

    // 亚像素变化：取整后相同，不触发动画（对齐 Kotlin 的 round 比较）。
    handle.updateTargetSize(Size::new(100.4, 50.2));
    handle.animate();
    assert!(handle.isIdle());
    assert!(!handle.isRunning());

    handle.updateTargetSize(Size::new(60.0, 30.0));
    let started = handle.animate();
    assert_rect("起步", started, Rect::new(0.0, 0.0, 100.0, 50.0));
    assert!(handle.isRunning());
    assert!(!handle.isIdle());
    assert_rect(
        "目标",
        handle.targetBounds().expect("target"),
        Rect::new(0.0, 0.0, 60.0, 30.0),
    );
    assert!(handle.bounds().is_some());

    // 播放时间 200ms：100x50 → 60x30 线性走到 84x42。
    clock.tick(3);
    assert_rect("200ms", handle.value(), Rect::new(0.0, 0.0, 84.0, 42.0));

    // 播放时间抵达 500ms：落点并回到 idle。
    clock.tick(3);
    assert_rect("500ms", handle.value(), Rect::new(0.0, 0.0, 60.0, 30.0));
    assert!(handle.isIdle());
    assert!(handle.bounds().is_none());
}

#[test]
fn animate_bounds_approaches_the_reported_offset() {
    let handle = BoundsAnimation::new(Some(linearBounds()), "offsets");
    let clock = TestFrameClock::new();
    handle.updateTargetSize(Size::new(40.0, 40.0));
    handle.animateAt(Offset::new(0.0, 0.0));

    // 只改位置：尺寸取整未变，但位置变了，同样要启动动画。
    handle.updateTargetSize(Size::new(40.0, 40.0));
    let moved = handle.animateAt(Offset::new(20.0, 0.0));
    assert_rect("起步", moved, Rect::new(0.0, 0.0, 40.0, 40.0));
    assert!(handle.isRunning());

    clock.tick(3);
    assert_rect("200ms", handle.value(), Rect::new(8.0, 0.0, 48.0, 40.0));
    clock.tick(3);
    assert_rect("500ms", handle.value(), Rect::new(20.0, 0.0, 60.0, 40.0));
    // `updateCurrentBounds` 让渲染层的实际边界回到动画基准。
    handle.updateCurrentBounds(Offset::new(20.0, 0.0), Size::new(40.0, 40.0));
    assert_rect(
        "当前",
        handle.currentBounds().expect("current"),
        Rect::new(20.0, 0.0, 60.0, 40.0),
    );
    assert!(handle.isIdle());
}

// -------------------------------------------------------- animateBounds 组合期

type BoundsOut = Rc<RefCell<Option<BoundsAnimation>>>;

#[composable]
fn BoundsProbe(size: MutableState<f32>, out: BoundsOut) {
    let value = composer.read(size);
    let handle = animateBounds(Some(linearBounds()), "card");
    handle.updateTargetOffset(Offset::new(0.0, 0.0));
    handle.updateTargetSize(Size::new(value, value * 0.5));
    handle.animate();
    *out.borrow_mut() = Some(handle);
}

fn call_bounds(size: MutableState<f32>, out: BoundsOut) {
    rustmp_call!(BoundsProbe, size, out);
}

#[test]
fn animate_bounds_keeps_one_handle_per_call_site() {
    let harness = Harness::new();
    let size = harness.state(100.0_f32);
    let out: BoundsOut = Rc::new(RefCell::new(None));

    harness.run(|_| call_bounds(size, out.clone()));
    let handle = out.borrow().clone().expect("handle");
    let token = handle.token();
    assert!(handle.isIdle());

    harness.context.setState(size, 60.0);
    harness.run(|_| call_bounds(size, out.clone()));
    let again = out.borrow().clone().expect("handle");
    assert_eq!(again.token(), token, "同一调用点应复用同一个句柄");
    assert!(again.isRunning());

    harness.tick(3);
    assert_rect("200ms", again.value(), Rect::new(0.0, 0.0, 84.0, 42.0));
    harness.tick(3);
    assert_rect("500ms", again.value(), Rect::new(0.0, 0.0, 60.0, 30.0));
    assert!(again.isIdle());

    // 本轮完全不进入组合：`DisposableEffect` 触发，动画被停掉。
    harness.context.setState(size, 90.0);
    harness.run(|_| {});
    assert!(!again.isRunning());
}

// ------------------------------------------------------- animateRectAsState

type RectOut = Rc<RefCell<Option<AnimateAsState<Rect>>>>;
type RectLog = Rc<RefCell<Vec<Rect>>>;

#[composable]
fn RectStateProbe(target: MutableState<Rect>, out: RectOut, finished: RectLog) {
    let value = composer.read(target);
    let listener: FinishedListener<Rect> = {
        let finished = finished.clone();
        Rc::new(move |value| finished.borrow_mut().push(value))
    };
    let state = animateRectAsStateWith(
        value,
        tween::<Rect>(500, 0, LINEAR_EASING),
        "rect",
        Some(listener),
    );
    *out.borrow_mut() = Some(state);
}

fn call_rect_state(target: MutableState<Rect>, out: RectOut, finished: RectLog) {
    rustmp_call!(RectStateProbe, target, out, finished);
}

#[test]
fn animate_rect_as_state_ramps_every_component() {
    let harness = Harness::new();
    let target = harness.state(Rect::new(0.0, 0.0, 20.0, 10.0));
    let out: RectOut = Rc::new(RefCell::new(None));
    let finished: RectLog = Rc::new(RefCell::new(Vec::new()));

    harness.run(|_| call_rect_state(target, out.clone(), finished.clone()));
    let state = out.borrow().clone().expect("state");
    assert_rect("初始", state.value(), Rect::new(0.0, 0.0, 20.0, 10.0));
    assert!(!state.isRunning());

    harness.context.setState(target, Rect::new(40.0, 20.0, 100.0, 60.0));
    harness.run(|_| call_rect_state(target, out.clone(), finished.clone()));
    assert!(state.isRunning());
    assert_rect("起步", state.value(), Rect::new(0.0, 0.0, 20.0, 10.0));

    // 播放时间 200ms：四边各按 0.4 插值。
    harness.tick(3);
    assert_rect("200ms", state.value(), Rect::new(16.0, 8.0, 52.0, 30.0));

    harness.tick(3);
    assert_rect(
        "500ms",
        state.value(),
        Rect::new(40.0, 20.0, 100.0, 60.0),
    );
    assert!(!state.isRunning());
    assert_eq!(finished.borrow().len(), 1);
    assert_rect("回执", finished.borrow()[0], Rect::new(40.0, 20.0, 100.0, 60.0));
}

// -------------------------------------------------------- SharedTransition

#[derive(Clone)]
struct SharedHandles {
    scope: SharedTransitionScope,
    state: SharedContentState,
    /// 进场站点；`visible` 为假时根本不进入组合。
    entering: Option<SharedElementHandle>,
    /// 离场站点，始终在册。
    leaving: SharedElementHandle,
}

type SharedOut = Rc<RefCell<Option<SharedHandles>>>;

const INITIAL: Rect = Rect { left: 0.0, top: 0.0, right: 20.0, bottom: 10.0 };
const TARGET: Rect = Rect { left: 40.0, top: 20.0, right: 100.0, bottom: 60.0 };

#[composable]
fn SharedProbe(shown: MutableState<bool>, epoch: MutableState<i32>, out: SharedOut) {
    let visible = composer.read(shown);
    // epoch：需要「状态不变也要重跑」的用例手动 bump。
    let _ = composer.read(epoch);
    let scope = sharedTransitionScopeOf("shared");
    let state = scope.rememberSharedContentState(sharedContentKeyOf("card"), None);
    let leaving =
        scope.sharedElementWithCallerManagedVisibility(&state, false, INITIAL, &options());
    let entering = visible
        .then(|| scope.sharedElementWithCallerManagedVisibility(&state, true, TARGET, &options()));
    *out.borrow_mut() = Some(SharedHandles { scope, state, entering, leaving });
}

fn call_shared(visible: MutableState<bool>, epoch: MutableState<i32>, out: SharedOut) {
    rustmp_call!(SharedProbe, visible, epoch, out);
}

#[test]
fn shared_element_morphs_between_two_sites() {
    let harness = Harness::new();
    let visible = harness.state(false);
    let epoch = harness.state(0_i32);
    let out: SharedOut = Rc::new(RefCell::new(None));

    // 只有离场站点：匹配不成立，不动画。
    harness.run(|_| call_shared(visible, epoch, out.clone()));
    let handles = out.borrow().clone().expect("handles");
    assert!(handles.entering.is_none(), "不可见时没有进场站点");
    assert!(!handles.state.isMatchFound());
    assert!(!handles.state.isAnimating());
    assert!(!handles.leaving.isMorphing());
    assert!(!handles.scope.isTransitionActive());
    assert_eq!(handles.state.targetBounds(), None);
    assert_eq!(handles.state.initialBounds(), Some(INITIAL));

    // 进场站点出现：两侧齐备，morph 从离场边界起步。
    harness.context.setState(visible, true);
    harness.run(|_| call_shared(visible, epoch, out.clone()));
    let handles = out.borrow().clone().expect("handles");
    let entering = handles.entering.clone().expect("entering site");
    assert!(handles.state.isMatchFound());
    assert!(handles.state.isAnimating());
    assert!(handles.scope.isTransitionActive());
    assert!(entering.isMorphing());
    assert!(entering.renderInOverlay, "morph 期间应走 overlay");
    assert_ne!(entering.site, handles.leaving.site, "两个站点各有标识");
    assert_eq!(handles.state.targetBounds(), Some(TARGET));
    assert_rect("起步", entering.bounds.expect("bounds"), INITIAL);
    let scale = entering.scale().expect("scale");
    assert!((scale.width - INITIAL.width()).abs() < 1e-3);
    assert!((scale.height - INITIAL.height()).abs() < 1e-3);

    // 播放时间 200ms：四边各按 0.4 插值。
    harness.tick(3);
    assert_rect(
        "200ms",
        handles.state.bounds().expect("bounds"),
        Rect::new(16.0, 8.0, 52.0, 30.0),
    );
    // 重组不会打断在跑的 morph（scope / state 跨重组复用）。
    harness.context.setState(epoch, 1);
    harness.run(|_| call_shared(visible, epoch, out.clone()));
    let after = out.borrow().clone().expect("handles");
    assert_eq!(after.state, handles.state, "共享状态应复用");
    assert!(after.state.isAnimating());

    // 播放时间抵达 500ms：morph 结束，站点交回自然边界。
    harness.tick(3);
    assert!(!after.state.isAnimating());
    assert!(after.state.bounds().is_none());
    assert!(!after.scope.isTransitionActive());
}

#[test]
fn shared_element_match_clears_when_the_site_leaves() {
    let harness = Harness::new();
    let visible = harness.state(true);
    let epoch = harness.state(0_i32);
    let out: SharedOut = Rc::new(RefCell::new(None));

    harness.run(|_| call_shared(visible, epoch, out.clone()));
    let handles = out.borrow().clone().expect("handles");
    assert!(handles.state.isMatchFound());
    assert!(handles.state.isAnimating());

    // 进场站点退出组合：本轮 `report` 仍能看到旧站点（effect 在组合末尾才清理）。
    harness.context.setState(visible, false);
    harness.run(|_| call_shared(visible, epoch, out.clone()));
    let second = out.borrow().clone().expect("handles");
    assert!(second.entering.is_none());
    assert!(handles.state.isMatchFound(), "站点在组合结束时才摘掉");

    // 下一轮：只剩离场站点，匹配不再成立；在飞的动画自然跑完。
    harness.context.setState(epoch, 1);
    harness.run(|_| call_shared(visible, epoch, out.clone()));
    assert!(!handles.state.isMatchFound());
    assert!(handles.state.isAnimating(), "缺侧不该打断在飞的 morph");
    assert_eq!(handles.state.targetBounds(), None);

    harness.tick(6);
    assert!(!handles.state.isAnimating());
    assert!(handles.state.bounds().is_none());
}

#[composable]
fn LayoutProbe(enabled: MutableState<bool>, out: SharedOut) {
    if !composer.read(enabled) {
        return;
    }
    SharedTransitionLayout(|scope| {
        let state = scope.rememberSharedContentState(sharedContentKeyOf("hero"), None);
        let leaving =
            scope.sharedElementWithCallerManagedVisibility(&state, false, INITIAL, &options());
        let entering =
            scope.sharedElementWithCallerManagedVisibility(&state, true, TARGET, &options());
        *out.borrow_mut() = Some(SharedHandles {
            scope: scope.clone(),
            state,
            entering: Some(entering),
            leaving,
        });
    });
}

fn call_layout(enabled: MutableState<bool>, out: SharedOut) {
    rustmp_call!(LayoutProbe, enabled, out);
}

#[test]
fn shared_transition_layout_releases_sites_when_it_leaves() {
    let harness = Harness::new();
    let enabled = harness.state(true);
    let out: SharedOut = Rc::new(RefCell::new(None));

    harness.run(|_| call_layout(enabled, out.clone()));
    let handles = out.borrow().clone().expect("handles");
    assert_eq!(handles.scope.states().len(), 1);
    assert!(handles.entering.as_ref().expect("entering").isMorphing());
    assert!(handles.state.isAnimating());

    harness.tick(2);
    assert!(handles.state.isAnimating(), "只推进帧时 morph 继续");

    // 整个 `SharedTransitionLayout` 离开组合：作用域的 effect 触发 dispose()。
    harness.context.setState(enabled, false);
    harness.run(|_| call_layout(enabled, out.clone()));
    assert!(handles.scope.states().is_empty(), "共享状态应被清空");
    assert!(!handles.state.isAnimating(), "dispose 会停下全部 morph");
    assert!(!handles.scope.isTransitionActive());
}

// ------------------------------------------------------------- Alignment 覆盖

#[test]
fn alignment_offsets_place_content_within_the_box() {
    let space = IntSize::new(40, 20);
    let element = IntSize::new(30, 12);
    assert_eq!(Alignment::TopStart.align(space, element, LayoutDirection::Ltr), IntOffset::new(0, 0));
    assert_eq!(Alignment::Center.align(space, element, LayoutDirection::Ltr), IntOffset::new(5, 4));
    assert_eq!(Alignment::BottomEnd.align(space, element, LayoutDirection::Ltr), IntOffset::new(10, 8));
    // Rtl 下 Start / End 水平互换（偏移仍按物理左到右计算），垂直不受影响。
    assert_eq!(
        Alignment::TopStart.align(space, element, LayoutDirection::Rtl),
        IntOffset::new(10, 0)
    );
    assert_eq!(
        Alignment::CenterEnd.align(space, element, LayoutDirection::Rtl),
        IntOffset::new(0, 4)
    );
}
