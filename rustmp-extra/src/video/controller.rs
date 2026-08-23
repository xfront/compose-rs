//! 解码线程与控制器：主线程持有共享句柄，原子命令槽跨线程下发指令，
//! 解码线程独占 [`VideoPlayback`] 状态机。对齐参考 `VideoPlayerController`：
//!
//! - 命令通道 [`WorkerCommands`] 全原子字段（无锁、无 channel）；
//! - 帧结果经 `mailbox`（`Arc<Mutex<Option<VideoFrame>>>`）单向传递，
//!   主线程 [`VideoPlayerController::onFrame`] 取走并送 `image_cache` 上传队列；
//! - 控制器是可 `Clone` 的共享句柄：只有最后一个句柄 Drop 时才结束解码线程。
//!
//! `value` 是 runtime 组合层可见的 [`MutableState`]，因此控制器（及其测试）
//! 必须在 `ComposeContext` 建立之后创建。

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(not(target_arch = "wasm32"))]
use std::thread::JoinHandle;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

use rustmp_animation::driver::requestAnimFrames;
use rustmp_runtime::prelude::{mutableStateOf, MutableState};
use rustmp_runtime::runtime::{dropImage, nextImageId, submitDecoded};

use super::backend::VideoDecoderBackend;
use super::playback::{state_from_index, state_index, PlaybackState, VideoPlayback};
use super::{VideoFrame, VideoInfo, VideoSource};

/// `seek_us` 的哨兵值：表示当前没有待执行的 seek。
const NO_SEEK: i64 = i64::MIN;

/// 主线程 → 解码线程的原子命令槽。解码线程每拍轮询并同步到状态机。
struct WorkerCommands {
    init: AtomicBool,
    playing: AtomicBool,
    stop: AtomicBool,
    seek_us: AtomicI64,
    speed_bits: AtomicU64,
    volume_bits: AtomicU64,
    looping: AtomicBool,
    position_us: AtomicI64,
    state: AtomicU8,
}

/// 主线程侧的当前帧槽位：`image_cache` 注册 id + 帧尺寸（控件层绘制 `DrawCmd::Image`）。
/// rustmp 的渲染是每趟组合重建 `DrawCmd`，无槽位复用，因此没有参考里的 token 字段。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameSlot {
    pub id: u64,
    pub w: u32,
    pub h: u32,
}

/// 缓冲区间（对齐 HTMLMediaElement 的 buffered）；当前工程暂不产出，保留结构位。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DurationRange {
    pub start_us: i64,
    pub end_us: i64,
}

/// 控制器的可观察快照：控件层读它渲染 UI，不直接触碰解码线程。
#[derive(Clone, Debug, PartialEq)]
pub struct VideoPlayerValue {
    pub duration_us: i64,
    pub position_us: i64,
    pub width: u32,
    pub height: u32,
    pub buffered: Vec<DurationRange>,
    pub is_initialized: bool,
    pub is_playing: bool,
    pub is_looping: bool,
    pub is_buffering: bool,
    pub is_completed: bool,
    pub volume: f64,
    pub playback_speed: f64,
    pub rotation_correction: i32,
    pub error_description: Option<String>,
    pub prevents_display_sleep: bool,
}
impl Default for VideoPlayerValue {
    fn default() -> Self {
        Self {
            duration_us: 0,
            position_us: 0,
            width: 0,
            height: 0,
            buffered: Vec::new(),
            is_initialized: false,
            is_playing: false,
            is_looping: false,
            is_buffering: false,
            is_completed: false,
            volume: 1.0,
            playback_speed: 1.0,
            rotation_correction: 0,
            error_description: None,
            prevents_display_sleep: true,
        }
    }
}
impl VideoPlayerValue {
    pub fn hasError(&self) -> bool {
        self.error_description.is_some()
    }
    /// 未初始化或零尺寸时退回 1.0，避免除零与布局抖动。
    pub fn aspectRatio(&self) -> f64 {
        if !self.is_initialized || self.width == 0 || self.height == 0 {
            return 1.0;
        }
        let r = self.width as f64 / self.height as f64;
        if r > 0.0 {
            r
        } else {
            1.0
        }
    }
}

type ValueListener = Rc<dyn Fn(VideoPlayerValue)>;

/// 视频播放控制句柄：跨线程命令下发 + 主线程帧消费 + 组合层可观察 value。
pub struct VideoPlayerController {
    cmds: Arc<WorkerCommands>,
    info: Arc<Mutex<Option<VideoInfo>>>,
    error: Arc<Mutex<Option<String>>>,
    value: MutableState<VideoPlayerValue>,
    frame: Rc<Cell<FrameSlot>>,
    latest: Rc<RefCell<Option<VideoFrame>>>,
    mailbox: Arc<Mutex<Option<VideoFrame>>>,
    #[cfg(not(target_arch = "wasm32"))]
    worker: Rc<RefCell<Option<JoinHandle<()>>>>,
    listeners: Rc<RefCell<Vec<(u64, ValueListener)>>>,
    next_listener: Rc<Cell<u64>>,
    disposed: Rc<Cell<bool>>,
    source: VideoSource,
    session: u64,
}
impl Clone for VideoPlayerController {
    fn clone(&self) -> Self {
        Self {
            cmds: self.cmds.clone(),
            info: self.info.clone(),
            error: self.error.clone(),
            value: self.value,
            frame: self.frame.clone(),
            latest: self.latest.clone(),
            mailbox: self.mailbox.clone(),
            #[cfg(not(target_arch = "wasm32"))]
            worker: self.worker.clone(),
            listeners: self.listeners.clone(),
            next_listener: self.next_listener.clone(),
            disposed: self.disposed.clone(),
            source: self.source.clone(),
            session: self.session,
        }
    }
}
impl VideoPlayerController {
    pub fn new(playback: VideoPlayback) -> Self {
        Self::fromPlayback(playback, VideoSource::default())
    }
    pub fn withBackend(backend: Box<dyn VideoDecoderBackend>) -> Self {
        Self::fromPlayback(VideoPlayback::withBackend(backend), VideoSource::default())
    }
    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    fn fromPlayback(mut playback: VideoPlayback, source: VideoSource) -> Self {
        let cmds = Arc::new(WorkerCommands {
            init: AtomicBool::new(false),
            playing: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            seek_us: AtomicI64::new(NO_SEEK),
            speed_bits: AtomicU64::new(1.0f64.to_bits()),
            volume_bits: AtomicU64::new(1.0f64.to_bits()),
            looping: AtomicBool::new(false),
            position_us: AtomicI64::new(0),
            state: AtomicU8::new(state_index(PlaybackState::Idle)),
        });
        let session = Arc::as_ptr(&cmds) as usize as u64;
        let info = Arc::new(Mutex::new(playback.info()));
        let error = Arc::new(Mutex::new(playback.error()));
        let mailbox = Arc::new(Mutex::new(None::<VideoFrame>));
        #[cfg(not(target_arch = "wasm32"))]
        let worker = {
            let worker_cmds = cmds.clone();
            let worker_info = info.clone();
            let worker_error = error.clone();
            let worker_mailbox = mailbox.clone();
            Some(std::thread::spawn(move || {
                run_decoder_loop(
                    &mut playback,
                    &worker_cmds,
                    &worker_info,
                    &worker_error,
                    &worker_mailbox,
                );
            }))
        };
        #[cfg(target_arch = "wasm32")]
        let _worker: Option<()> = None;
        let c = Self {
            cmds,
            info,
            error,
            value: mutableStateOf(VideoPlayerValue::default()),
            frame: Rc::new(Cell::new(FrameSlot::default())),
            latest: Rc::new(RefCell::new(None)),
            mailbox,
            #[cfg(not(target_arch = "wasm32"))]
            worker: Rc::new(RefCell::new(worker)),
            listeners: Rc::new(RefCell::new(Vec::new())),
            next_listener: Rc::new(Cell::new(1)),
            disposed: Rc::new(Cell::new(false)),
            source,
            session,
        };
        c.syncValue();
        c
    }
    pub fn file(path: impl Into<String>) -> Option<Self> {
        Self::open(VideoSource::file(path))
    }
    pub fn networkUrl(url: impl Into<String>) -> Option<Self> {
        Self::open(VideoSource::network(url))
    }
    pub fn asset(name: impl Into<String>) -> Option<Self> {
        Self::open(VideoSource::asset(name))
    }
    pub fn memory(bytes: Vec<u8>, hint: impl Into<String>) -> Option<Self> {
        Self::open(VideoSource::memory(bytes, hint))
    }
    pub fn open(source: VideoSource) -> Option<Self> {
        Self::openWithError(source).ok()
    }
    /// 打开视频源；失败时返回具体原因（供 UI 回显，避免静默无反应）。
    pub fn openWithError(source: VideoSource) -> Result<Self, String> {
        let mut error = String::new();
        let playback = VideoPlayback::create(&source, &mut error).ok_or_else(|| {
            if error.is_empty() {
                "视频打开失败（无可用解码后端）".to_string()
            } else {
                error
            }
        })?;
        let c = Self::fromPlayback(playback, source);
        c.initialize();
        Ok(c)
    }
    pub fn value(&self) -> VideoPlayerValue {
        self.value.peek()
    }
    /// 组合层读句柄：`composer.read(state)` 登记依赖，驱动画面/控制条随帧重组。
    pub fn valueState(&self) -> MutableState<VideoPlayerValue> {
        self.value
    }
    /// 当前帧槽（`id == 0` 表示尚无帧）。
    pub fn frameSlot(&self) -> FrameSlot {
        self.frame.get()
    }
    pub fn dataSource(&self) -> String {
        self.source.uri.clone()
    }
    pub fn isSameSession(&self, other: &Self) -> bool {
        self.session == other.session
    }
    pub fn isInitialized(&self) -> bool {
        self.value().is_initialized
    }
    pub fn sessionId(&self) -> u64 {
        self.session
    }

    pub fn addListener(&self, cb: impl Fn(VideoPlayerValue) + 'static) -> u64 {
        let id = self.next_listener.get();
        self.next_listener.set(id + 1);
        self.listeners.borrow_mut().push((id, Rc::new(cb)));
        id
    }
    pub fn removeListenerByHandle(&self, id: u64) {
        self.listeners.borrow_mut().retain(|(h, _)| *h != id);
    }
    fn notify(&self, v: VideoPlayerValue) {
        let cbs: Vec<ValueListener> =
            self.listeners.borrow().iter().map(|(_, cb)| cb.clone()).collect();
        for cb in cbs {
            cb(v.clone());
        }
    }
    fn syncValue(&self) {
        let mut v = self.value();
        let old = v.clone();
        let pos = self.cmds.position_us.load(Ordering::SeqCst);
        let state = state_from_index(self.cmds.state.load(Ordering::SeqCst));
        let info = self.info.lock().unwrap().clone();
        v.duration_us = info.as_ref().map(|i| i.duration_us).unwrap_or(0).max(0);
        v.width = info.as_ref().map(|i| i.width).unwrap_or(0);
        v.height = info.as_ref().map(|i| i.height).unwrap_or(0);
        v.rotation_correction = info.as_ref().map(|i| i.rotation).unwrap_or(0);
        v.position_us = pos.clamp(0, v.duration_us.max(0));
        v.is_initialized = matches!(
            state,
            PlaybackState::Initialized | PlaybackState::Playing | PlaybackState::Paused | PlaybackState::Ended
        );
        v.is_playing = state == PlaybackState::Playing && self.cmds.playing.load(Ordering::SeqCst);
        v.is_looping = self.cmds.looping.load(Ordering::SeqCst);
        v.is_completed = state == PlaybackState::Ended;
        v.volume = f64::from_bits(self.cmds.volume_bits.load(Ordering::SeqCst));
        v.playback_speed = f64::from_bits(self.cmds.speed_bits.load(Ordering::SeqCst));
        v.error_description = self.error.lock().unwrap().clone();
        if v != old {
            self.value.set(v.clone());
            self.notify(v);
        }
    }

    /// 主线程帧驱动：取解码线程的最新帧 → 上传队列；返回是否仍在播放。
    ///
    /// 对齐 compose-rs `on_frame()`：播放中只请求下一帧，不注册新帧回调。
    pub fn onFrame(&self) -> bool {
        if self.disposed.get() {
            return false;
        }
        let last = self.mailbox.lock().unwrap().take();
        if let Some(f) = last {
            if f.valid() {
                let id = nextImageId();
                submitDecoded(id, f.rgba.clone(), f.width, f.height);
                let prev = self.frame.get();
                if prev.id != 0 {
                    dropImage(prev.id);
                }
                self.frame.set(FrameSlot { id, w: f.width, h: f.height });
                *self.latest.borrow_mut() = Some(f);
            }
        }
        self.syncValue();
        let playing = self.cmds.playing.load(Ordering::SeqCst);
        if playing {
            requestAnimFrames();
        }
        playing
    }

    pub fn initialize(&self) -> bool {
        if self.disposed.get() {
            return false;
        }
        self.cmds.init.store(true, Ordering::SeqCst);
        self.cmds.state.store(state_index(PlaybackState::Initialized), Ordering::SeqCst);
        self.syncValue();
        true
    }
    pub fn play(&self) {
        if self.disposed.get() {
            return;
        }
        self.cmds.playing.store(true, Ordering::SeqCst);
        self.syncValue();
        requestAnimFrames();
    }
    pub fn pause(&self) {
        if self.disposed.get() {
            return;
        }
        self.cmds.playing.store(false, Ordering::SeqCst);
        self.syncValue();
    }
    pub fn togglePlay(&self) {
        if self.cmds.playing.load(Ordering::SeqCst) {
            self.pause();
        } else {
            self.play();
        }
    }
    pub fn seekTo(&self, us: i64) {
        if self.disposed.get() {
            return;
        }
        let duration = self.durationUs();
        let target = us.max(0).min(duration.max(0));
        // 乐观反馈：位置立刻反映到 value，不等解码线程下一拍（Compose 状态写入语义）。
        self.cmds.position_us.store(target, Ordering::SeqCst);
        self.cmds.seek_us.store(us, Ordering::SeqCst);
        if duration > 0 && target >= duration && !self.cmds.looping.load(Ordering::SeqCst) {
            self.cmds.state.store(state_index(PlaybackState::Ended), Ordering::SeqCst);
            self.cmds.playing.store(false, Ordering::SeqCst);
        }
        self.syncValue();
        requestAnimFrames();
    }
    pub fn setVolume(&self, v: f64) {
        if self.disposed.get() {
            return;
        }
        self.cmds.volume_bits.store(v.clamp(0.0, 1.0).to_bits(), Ordering::SeqCst);
        self.syncValue();
    }
    pub fn setPlaybackSpeed(&self, s: f64) -> bool {
        if self.disposed.get() || !s.is_finite() || s <= 0.0 {
            return false;
        }
        self.cmds.speed_bits.store(s.to_bits(), Ordering::SeqCst);
        self.syncValue();
        true
    }
    pub fn setLooping(&self, v: bool) {
        if self.disposed.get() {
            return;
        }
        self.cmds.looping.store(v, Ordering::SeqCst);
        self.syncValue();
    }
    pub fn setPreventsDisplaySleep(&self, v: bool) {
        if self.disposed.get() {
            return;
        }
        self.value.update(|x| x.prevents_display_sleep = v);
    }
    pub fn positionUs(&self) -> i64 {
        self.value().position_us
    }
    pub fn durationUs(&self) -> i64 {
        self.value().duration_us
    }
    pub fn frame(&self) -> Option<VideoFrame> {
        self.latest.borrow().clone()
    }
    pub fn pump(&self) -> Option<VideoFrame> {
        self.onFrame();
        self.frame()
    }
    pub fn dispose(&self) {
        if self.disposed.replace(true) {
            return;
        }
        self.cmds.stop.store(true, Ordering::SeqCst);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(h) = self.worker.borrow_mut().take() {
            // 不 join：主线程退出时 RUNTIME 的 TLS 析构会触发本方法，
            // Windows 下在 TLS 析构期 join 线程会 panic
            // "threads should not terminate unexpectedly"（JoinInner::join 的 packet Arc 计数异常）。
            // 解码线程只依赖 Arc 共享的命令/邮箱与独占的 VideoPlayback，不访问主线程 TLS，
            // 读到 stop 后最多一个 4ms 休眠即自行退出，直接 detach 即可。
            drop(h);
        }
        let prev = self.frame.get();
        if prev.id != 0 {
            dropImage(prev.id);
            self.frame.set(FrameSlot::default());
        }
        self.listeners.borrow_mut().clear();
    }
}
impl Drop for VideoPlayerController {
    fn drop(&mut self) {
        // 控制器是可 Clone 的共享句柄：只有最后一个句柄离开时才结束解码线程。
        // 否则任一临时 clone 被丢弃都会把会话 dispose 掉（帧 slot 一并清空）。
        #[cfg(not(target_arch = "wasm32"))]
        if Rc::strong_count(&self.worker) == 1 {
            self.dispose();
        }
        #[cfg(target_arch = "wasm32")]
        if Rc::strong_count(&self.disposed) == 1 {
            self.dispose();
        }
    }
}

/// 解码线程主循环：轮询命令槽 → 同步到状态机 → 播放中按帧 PTS 对齐墙钟取帧。
#[cfg(not(target_arch = "wasm32"))]
fn run_decoder_loop(
    p: &mut VideoPlayback,
    cmds: &WorkerCommands,
    info: &Mutex<Option<VideoInfo>>,
    error: &Mutex<Option<String>>,
    mailbox: &Mutex<Option<VideoFrame>>,
) {
    let mut was_playing = false;
    let mut last_speed = 1.0f64;
    let mut last_volume = 1.0f64;
    let mut pending: Option<VideoFrame> = None;

    while !cmds.stop.load(Ordering::SeqCst) {
        if cmds.init.swap(false, Ordering::SeqCst) {
            p.initialize();
            *info.lock().unwrap() = p.info();
        }
        let seek = cmds.seek_us.swap(NO_SEEK, Ordering::SeqCst);
        if seek != NO_SEEK {
            p.seekTo(seek);
            pending = None;
        }
        let speed = f64::from_bits(cmds.speed_bits.load(Ordering::SeqCst));
        if speed != last_speed {
            p.setPlaybackSpeed(speed);
            last_speed = speed;
        }
        let volume = f64::from_bits(cmds.volume_bits.load(Ordering::SeqCst));
        if volume != last_volume {
            p.setVolume(volume);
            last_volume = volume;
        }
        if p.looping() != cmds.looping.load(Ordering::SeqCst) {
            p.setLooping(cmds.looping.load(Ordering::SeqCst));
        }

        let playing = cmds.playing.load(Ordering::SeqCst);
        if playing && !was_playing {
            p.play();
        } else if !playing && was_playing {
            p.pause();
        }
        was_playing = playing;

        if playing {
            let pos = p.positionUs();
            if let Some(f) = pending.take() {
                // 按帧 PTS 对齐墙钟：早到的帧先扣住，避免解码线程跑得比显示快而积压。
                if f.pts_us <= pos.saturating_add(20_000) {
                    *mailbox.lock().unwrap() = Some(f);
                } else {
                    pending = Some(f);
                    std::thread::sleep(Duration::from_millis(1));
                }
            } else {
                match p.pump() {
                    Some(f) => pending = Some(f),
                    None => {
                        if !p.isPlaying() {
                            cmds.playing.store(false, Ordering::SeqCst);
                            was_playing = false;
                        }
                        std::thread::sleep(Duration::from_millis(2));
                    }
                }
            }
        } else {
            std::thread::sleep(Duration::from_millis(4));
        }
        cmds.position_us.store(p.positionUs(), Ordering::SeqCst);
        cmds.state.store(state_index(p.state()), Ordering::SeqCst);
        *error.lock().unwrap() = p.error();
    }
    p.dispose();
}
