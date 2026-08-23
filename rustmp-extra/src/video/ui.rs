//! 视频控件的指针会话：宿主创建并持有，[`Clone`] 共享内部状态（对齐 `DockState` 的指针会话）。
//!
//! 承载视频控件全部交互职责——命中区域路由、悬停反馈、控制条显隐状态：
//!
//! * 组合期：控件组合函数调用 `beginFrame` → 渲染并 `pushRegion` → `commitFrame`
//!   重建命中表（事件回调读的是上一趟结果）；
//! * 事件期：宿主把窗口指针事件转发进 `pointerDown` / `pointerMove` / `pointerUp`，
//!   或在只有进入/离开语义的场景直接调 `hover`；`hitTest` 供宿主查询。

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rustmp_foundation::{PointerButton, PointerEvent, PointerRegion, PointerRouter};
use rustmp_runtime::prelude::{mutableStateOf, MutableState};

use super::controller::VideoPlayerController;

// ── region 编码：id = kind << 32 | payload（对齐 DockState 的 rg 辅助）──

pub(crate) const RG_PROGRESS: u64 = 1; // 进度条：按比例 seek
pub(crate) const RG_BUTTON: u64 = 2; // 控制按钮：payload = 动作码
pub(crate) const RG_STAGE: u64 = 3; // 播放器舞台：悬停显形 / 移出收起

pub(crate) const NOT_HOVERED: u64 = u64::MAX;

#[inline]
pub(crate) fn rg(kind: u64, payload: u64) -> u64 {
    (kind << 32) | (payload & 0xFFFF_FFFF)
}
#[inline]
pub(crate) fn rg_kind(region: u64) -> u64 {
    region >> 32
}
#[inline]
pub(crate) fn rg_payload(region: u64) -> u64 {
    region & 0xFFFF_FFFF
}

// 按钮动作码（payload）。
pub(crate) const BTN_TOGGLE: u64 = 0;
pub(crate) const BTN_REWIND: u64 = 1;
pub(crate) const BTN_BACK5: u64 = 2;
pub(crate) const BTN_FORWARD5: u64 = 3;
pub(crate) const BTN_END: u64 = 4;
pub(crate) const BTN_MUTE: u64 = 5;
pub(crate) const BTN_VOL_DOWN: u64 = 6;
pub(crate) const BTN_VOL_UP: u64 = 7;

/// 悬停反馈（写入触发控制条重组）：当前悬停按钮的动作码。
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct VideoUiHot {
    pub button: u64,
}
impl Default for VideoUiHot {
    fn default() -> Self {
        Self { button: NOT_HOVERED }
    }
}

/// `VideoUi` 会话的内部共享状态（`Rc` + `RefCell`；组合期写几何，事件期读）。
struct VideoUiInner {
    /// 指针路由器（按下 / 悬停 / 单击状态机）。
    router: RefCell<PointerRouter>,
    /// 本趟组合累加的区域表（`beginFrame` 清空、`pushRegion` 追加、`commitFrame` 提交）。
    pending: RefCell<Vec<PointerRegion>>,
    /// 悬停按钮响应式状态（首次组合时创建 `MutableState`）。
    hot: RefCell<Option<MutableState<VideoUiHot>>>,
    /// 控制条收起状态（自动隐藏；首次组合时创建）。
    collapsed: RefCell<Option<MutableState<bool>>>,
    /// 显形序号：每次进入显形态 +1，auto-hide 计时据此重启。
    stage_seq: Cell<u64>,
    /// 上一趟的显形态（`syncShowSeq` 的翻转检测）。
    prev_show: Cell<bool>,
    /// 控制条是否自动隐藏（组合期由 `VideoPlayerWidget` 写入）。
    auto_hide: Cell<bool>,
    /// 进度条矩形（比例 seek 反算；组合期写，事件期读）。
    progress_rect: Cell<(f32, f32, f32, f32)>,
    /// 上一次 pointerMove 坐标（坐标发生实际变化才刷新 auto-hide 计时）。
    last_pos: Cell<Option<(f32, f32)>>,
    /// 关联的播放控制器（事件回调直接驱动）。
    controller: VideoPlayerController,
}

/// 视频 UI 会话：宿主创建并持有，[`Clone`] 共享内部状态。
///
/// 用法（对齐 `DockState` 的指针会话）：
///
/// * 组合期：每帧调用 [`VideoPlayer`](super::widgets::VideoPlayer) 或
///   [`VideoPlayerWidget`](super::widgets::VideoPlayerWidget)（组合函数）渲染并重建命中表；
/// * 事件期：把窗口指针事件转发进 `pointerDown` / `pointerMove` / `pointerUp` /
///   `hover`；`cancelPointer` 在窗口失焦时复位。
#[derive(Clone)]
pub struct VideoUi {
    inner: Rc<VideoUiInner>,
}

impl VideoUi {
    /// 创建视频 UI 会话（组合外安全：不创建 `MutableState`）。
    pub fn new(controller: VideoPlayerController) -> Self {
        VideoUi {
            inner: Rc::new(VideoUiInner {
                router: RefCell::new(PointerRouter::new()),
                pending: RefCell::new(Vec::new()),
                hot: RefCell::new(None),
                collapsed: RefCell::new(None),
                stage_seq: Cell::new(0),
                prev_show: Cell::new(true),
                auto_hide: Cell::new(false),
                progress_rect: Cell::new((0.0, 0.0, 0.0, 0.0)),
                last_pos: Cell::new(None),
                controller,
            }),
        }
    }

    /// 关联的播放控制器句柄。
    pub fn controller(&self) -> VideoPlayerController {
        self.inner.controller.clone()
    }

    /// 组合层读句柄（控制条经 `composer.read` 登记依赖随帧重组）。
    pub(crate) fn valueState(&self) -> MutableState<super::controller::VideoPlayerValue> {
        self.inner.controller.valueState()
    }

    // ── 组合期：区域表三段式 ──

    /// 清空本趟区域累加表（顶层组合函数开头调用）。
    pub(crate) fn beginFrame(&self) {
        self.inner.pending.borrow_mut().clear();
    }

    /// 追加一个命中区域（控件渲染时调用）。
    pub(crate) fn pushRegion(&self, region: PointerRegion) {
        self.inner.pending.borrow_mut().push(region);
    }

    /// 提交本趟区域表（顶层组合函数末尾调用；事件回调读的是本趟结果）。
    pub(crate) fn commitFrame(&self) {
        let regions = std::mem::take(&mut *self.inner.pending.borrow_mut());
        self.inner.router.borrow_mut().setRegions(regions);
    }

    /// 首次组合时创建响应式状态（必须在组合上下文内调用）。
    pub(crate) fn ensureStates(&self) {
        let mut hot = self.inner.hot.borrow_mut();
        if hot.is_none() {
            *hot = Some(mutableStateOf(VideoUiHot::default()));
        }
        let mut collapsed = self.inner.collapsed.borrow_mut();
        if collapsed.is_none() {
            *collapsed = Some(mutableStateOf(false));
        }
    }

    /// 组合期写入 auto-hide 语义（`VideoPlayerWidget` 每趟声明）。
    pub(crate) fn setAutoHide(&self, v: bool) {
        self.inner.auto_hide.set(v);
    }

    /// 组合期记录进度条矩形（比例 seek 反算用）。
    pub(crate) fn setProgressRect(&self, rect: (f32, f32, f32, f32)) {
        self.inner.progress_rect.set(rect);
    }

    /// 读控制条收起状态（未组合时为默认值：显形）。
    pub(crate) fn collapsed(&self) -> bool {
        self.inner
            .collapsed
            .borrow()
            .as_ref()
            .map(|s| s.peek())
            .unwrap_or(false)
    }

    /// 写控制条收起状态（触发重组；未组合前为空操作）。
    pub(crate) fn setCollapsed(&self, v: bool) {
        if let Some(s) = self.inner.collapsed.borrow().as_ref() {
            if s.peek() != v {
                s.set(v);
            }
        }
    }

    /// 读当前悬停按钮（未组合时无）。
    pub(crate) fn hotButton(&self) -> u64 {
        self.inner
            .hot
            .borrow()
            .as_ref()
            .map(|s| s.peek().button)
            .unwrap_or(NOT_HOVERED)
    }

    /// 写悬停按钮（触发控制条重组）。
    fn setHotButton(&self, button: u64) {
        if let Some(s) = self.inner.hot.borrow().as_ref() {
            if s.peek().button != button {
                s.set(VideoUiHot { button });
            }
        }
    }

    /// 显形态翻转记账：进入显形态时序号 +1（auto-hide 计时据此重启）。返回当前序号。
    pub(crate) fn syncShowSeq(&self, show: bool) -> u64 {
        if show != self.inner.prev_show.get() {
            self.inner.prev_show.set(show);
            if show {
                let seq = self.inner.stage_seq.get().wrapping_add(1);
                self.inner.stage_seq.set(seq);
            }
        }
        self.inner.stage_seq.get()
    }

    fn bumpStageSeq(&self) {
        let seq = self.inner.stage_seq.get().wrapping_add(1);
        self.inner.stage_seq.set(seq);
        self.setCollapsed(false);
    }

    // ── 事件入口（宿主把 WindowEvent 转发进来）──

    /// 按下（左键记录按住状态；右键无视频语义）。
    pub fn pointerDown(&self, button: PointerButton, x: f32, y: f32) {
        let events = self.inner.router.borrow_mut().pointerDown(button, x, y);
        self.dispatch(&events);
    }

    /// 移动（悬停 / 单击判定的统一入口）。
    ///
    /// 坐标发生实际变化即重启 auto-hide 计时（对齐视频播放器惯例：鼠标持续
    /// 移动期间控制条不隐藏，静止 [`STAGE_HIDE_DELAY_SECS`](super::widgets)
    /// 秒后收起——即使停在控制条上）。
    pub fn pointerMove(&self, x: f32, y: f32) {
        let moved = match self.inner.last_pos.get() {
            Some((lx, ly)) => (lx - x).abs() > f32::EPSILON || (ly - y).abs() > f32::EPSILON,
            None => true,
        };
        if moved {
            self.inner.last_pos.set(Some((x, y)));
        }
        // 计时重启要在事件分发**之前**：避免「本轮移出画面收起」又被移动显形。
        let events = self.inner.router.borrow_mut().pointerMove(x, y);
        if moved && self.inner.auto_hide.get() {
            self.bumpStageSeq();
        }
        self.dispatch(&events);
    }

    /// 抬起（单击）。
    pub fn pointerUp(&self, button: PointerButton, x: f32, y: f32) {
        let events = self.inner.router.borrow_mut().pointerUp(button, x, y);
        self.dispatch(&events);
    }

    /// 显式悬停入口：宿主只有进入/离开语义时使用（进入显形并重置计时，
    /// 移出时若开启 auto-hide 立刻收起）。
    pub fn hover(&self, entered: bool) {
        if entered {
            self.bumpStageSeq();
        } else if self.inner.auto_hide.get() {
            self.setCollapsed(true);
        }
    }

    /// 命中测试（供宿主查询；z 序最大者优先）。
    pub fn hitTest(&self, x: f32, y: f32) -> Option<u64> {
        self.inner.router.borrow().hitTest(x, y)
    }

    /// 强制复位（窗口失焦 / 状态重置）：清掉按住与悬停。
    pub fn cancelPointer(&self) {
        let events = self.inner.router.borrow_mut().cancelAll();
        self.dispatch(&events);
        self.setHotButton(NOT_HOVERED);
    }

    // ── 内部：事件分发 ──

    fn dispatch(&self, events: &[PointerEvent]) {
        let mut stage_left = false;
        let mut any_enter = false;
        for ev in events {
            match *ev {
                PointerEvent::HoverEnter { region } => {
                    any_enter = true;
                    self.onHover(region, true);
                }
                PointerEvent::HoverExit { region } => {
                    if rg_kind(region) == RG_STAGE {
                        stage_left = true;
                    }
                    self.onHover(region, false);
                }
                PointerEvent::Click { region, x, .. } => self.onClick(region, x),
                _ => {}
            }
        }
        // 本轮真的移出画面（没有任何区域进入）才立刻收起；「画面 → 按钮/进度条」
        // 的序列不算移出，只重启计时。
        if stage_left && !any_enter && self.inner.auto_hide.get() {
            self.setCollapsed(true);
        }
    }

    fn onHover(&self, region: u64, entered: bool) {
        match rg_kind(region) {
            RG_BUTTON => {
                self.setHotButton(if entered { rg_payload(region) } else { NOT_HOVERED });
                // 移入按钮：悬停反馈 + 重启计时（从画面移入不算移出）。
                if entered {
                    self.bumpStageSeq();
                }
            }
            RG_PROGRESS => {
                // 移入进度条同样重启计时。
                if entered {
                    self.bumpStageSeq();
                }
            }
            RG_STAGE => {
                // 进入画面显形；移出的收起决策由 dispatch 汇总，避免
                // 「画面 → 按钮」序列里 Exit(stage) 与 Enter(button) 同轮时误收起。
                if entered {
                    self.bumpStageSeq();
                }
            }
            _ => {}
        }
    }

    fn onClick(&self, region: u64, x: f32) {
        // 任何点击都算一次交互：重启 auto-hide 计时。
        self.bumpStageSeq();
        match rg_kind(region) {
            // 点画面（舞台区域兜底命中）：切换播放/暂停（对齐参考 on_tap）。
            RG_STAGE => self.inner.controller.togglePlay(),
            // 进度条：按点击比例 seek。
            RG_PROGRESS => {
                let (px, _, pw, _) = self.inner.progress_rect.get();
                let duration = self.inner.controller.durationUs();
                if duration > 0 && pw > 0.0 {
                    let ratio = (((x - px) / pw).clamp(0.0, 1.0)) as f64;
                    let target = (duration as f64 * ratio).round() as i64;
                    self.inner.controller.seekTo(target);
                }
            }
            RG_BUTTON => {
                let action = rg_payload(region);
                let c = &self.inner.controller;
                let v = c.value();
                match action {
                    BTN_TOGGLE => c.togglePlay(),
                    BTN_REWIND => c.seekTo(0),
                    BTN_BACK5 => c.seekTo(c.positionUs() - 5_000_000),
                    BTN_FORWARD5 => c.seekTo(c.positionUs() + 5_000_000),
                    BTN_END => c.seekTo(c.durationUs()),
                    BTN_MUTE => {
                        let target = if v.volume > 0.0 { 0.0 } else { 1.0 };
                        c.setVolume(target);
                    }
                    BTN_VOL_DOWN => c.setVolume((v.volume - 0.1).max(0.0)),
                    BTN_VOL_UP => c.setVolume((v.volume + 0.1).min(1.0)),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
