//! 播放状态机：媒体时钟 + seek / 循环 / 倍速 / 音量，运行在解码线程上。
//!
//! 对齐参考 `VideoPlayback`：位置由墙钟推进（`base_position_us` + `base_instant` × 倍速），
//! `pump` 由解码线程独占调用——到头则循环 seek(0) 或转 Ended；驱动式后端
//! （`pumpDriven`）优先询问 `pumpPositionUs`。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use super::backend::{createBackend, VideoDecoderBackend};
use super::{VideoFrame, VideoInfo, VideoSource};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaybackState {
    #[default]
    Idle,
    Initialized,
    Playing,
    Paused,
    Ended,
    Error,
}

/// 状态与原子槽之间的编解码：解码线程经 `state: AtomicU8` 回写，主线程读回。
pub(crate) fn state_index(s: PlaybackState) -> u8 {
    match s {
        PlaybackState::Idle => 0,
        PlaybackState::Initialized => 1,
        PlaybackState::Playing => 2,
        PlaybackState::Paused => 3,
        PlaybackState::Ended => 4,
        PlaybackState::Error => 5,
    }
}
pub(crate) fn state_from_index(v: u8) -> PlaybackState {
    match v {
        1 => PlaybackState::Initialized,
        2 => PlaybackState::Playing,
        3 => PlaybackState::Paused,
        4 => PlaybackState::Ended,
        5 => PlaybackState::Error,
        _ => PlaybackState::Idle,
    }
}

/// 墙钟媒体时钟驱动的播放状态机（跨线程共享原子命令见 `controller`）。
pub struct VideoPlayback {
    backend: Box<dyn VideoDecoderBackend>,
    state: PlaybackState,
    initialized: bool,
    completed: bool,
    looping: bool,
    speed: f64,
    volume: f64,
    position_us: i64,
    base_position_us: i64,
    base_instant: Option<Instant>,
    last_frame: VideoFrame,
    seq: Arc<AtomicU64>,
    error: Option<String>,
    disposed: bool,
}
impl VideoPlayback {
    pub fn new(backend: Box<dyn VideoDecoderBackend>) -> Self {
        Self::withBackend(backend)
    }
    pub fn withBackend(backend: Box<dyn VideoDecoderBackend>) -> Self {
        Self {
            backend,
            state: PlaybackState::Idle,
            initialized: false,
            completed: false,
            looping: false,
            speed: 1.0,
            volume: 1.0,
            position_us: 0,
            base_position_us: 0,
            base_instant: None,
            last_frame: VideoFrame::new(),
            seq: Arc::new(AtomicU64::new(0)),
            error: None,
            disposed: false,
        }
    }
    /// 打开来源并立即初始化；失败时回填 `error`。
    pub fn create(source: &VideoSource, error: &mut String) -> Option<Self> {
        let backend = createBackend(source, error)?;
        let mut p = Self::withBackend(backend);
        if !p.initialize() {
            *error = p.error().unwrap_or_else(|| "视频初始化失败".into());
            return None;
        }
        Some(p)
    }
    pub fn state(&self) -> PlaybackState {
        self.state
    }
    pub fn info(&self) -> Option<VideoInfo> {
        self.backend.info()
    }
    pub fn isInitialized(&self) -> bool {
        self.initialized
    }
    pub fn isPlaying(&self) -> bool {
        self.state == PlaybackState::Playing
    }
    pub fn isCompleted(&self) -> bool {
        self.completed
    }
    /// 当前位置：优先驱动式后端的时钟，否则按墙钟 × 倍速推进。
    pub fn positionUs(&self) -> i64 {
        if self.completed {
            return self.durationUs();
        }
        if self.state == PlaybackState::Playing {
            if let Some(t) = self.backend.pumpPositionUs() {
                return (t.max(0) as i64).min(self.durationUs().max(0));
            }
            if let Some(base) = self.base_instant {
                let elapsed = base.elapsed().as_micros() as f64 * self.speed;
                return (self.base_position_us as f64 + elapsed).round() as i64;
            }
        }
        self.position_us
    }
    pub fn durationUs(&self) -> i64 {
        self.info().map(|i| i.duration_us).unwrap_or(0).max(0)
    }
    pub fn speed(&self) -> f64 {
        self.speed
    }
    pub fn volume(&self) -> f64 {
        self.volume
    }
    pub fn error(&self) -> Option<String> {
        self.error.clone().or_else(|| self.backend.error())
    }
    /// 后端是否自带音频输出（当前工程恒为 false：无音频输出层）。
    pub fn hasAudioOutput(&self) -> bool {
        self.backend.hasAudioStream()
    }

    pub fn initialize(&mut self) -> bool {
        if self.disposed {
            return false;
        }
        if self.backend.info().is_some() {
            self.initialized = true;
            self.state = PlaybackState::Initialized;
            self.error = None;
            self.seekTo(0);
            true
        } else {
            self.state = PlaybackState::Error;
            self.error = Some("视频打开失败".into());
            false
        }
    }
    pub fn play(&mut self) {
        if self.disposed || self.state == PlaybackState::Error {
            return;
        }
        // 已播完再播：从头重放。
        if self.completed || self.state == PlaybackState::Ended {
            self.completed = false;
            self.seekTo(0);
        }
        self.state = PlaybackState::Playing;
        self.base_position_us = self.position_us;
        self.base_instant = Some(Instant::now());
        self.backend.pumpSetPlaying(true);
    }
    pub fn pause(&mut self) {
        if self.disposed {
            return;
        }
        if self.state == PlaybackState::Playing {
            self.position_us = self.positionUs();
            self.base_instant = None;
            self.state = PlaybackState::Paused;
            self.backend.pumpSetPlaying(false);
        }
    }
    /// 跳转：clamp 到 [0, duration]；跳到末尾且不循环时转 Ended。
    pub fn seekTo(&mut self, pts_us: i64) {
        if self.disposed {
            return;
        }
        let duration = self.durationUs();
        let target = pts_us.max(0).min(duration.max(0));
        self.position_us = target;
        self.base_position_us = target;
        self.base_instant = if self.state == PlaybackState::Playing {
            Some(Instant::now())
        } else {
            None
        };
        self.completed = !self.looping && duration > 0 && target >= duration;
        if self.completed {
            self.state = PlaybackState::Ended;
            self.backend.pumpSetPlaying(false);
        }
        self.backend.seekTo(target);
        self.backend.flushAudio();
    }
    /// 倍速：重置墙钟基准，保证切换瞬间位置连续。非法值（≤0 / 非有限）拒绝。
    pub fn setPlaybackSpeed(&mut self, s: f64) -> bool {
        if self.disposed || !s.is_finite() || s <= 0.0 {
            return false;
        }
        self.position_us = self.positionUs();
        self.base_position_us = self.position_us;
        self.base_instant = if self.state == PlaybackState::Playing {
            Some(Instant::now())
        } else {
            None
        };
        self.speed = s;
        self.backend.pumpSetSpeed(s);
        true
    }
    pub fn setVolume(&mut self, v: f64) {
        if self.disposed {
            return;
        }
        self.volume = v.clamp(0.0, 1.0);
        self.backend.pumpSetVolume(self.volume);
    }
    pub fn setLooping(&mut self, v: bool) {
        if self.disposed {
            return;
        }
        self.looping = v;
        if v {
            self.completed = false;
        }
    }
    pub fn looping(&self) -> bool {
        self.looping
    }

    /// 帧循环：用媒体时钟推进位置并取最新帧（由解码线程独占调用）。
    pub fn pump(&mut self) -> Option<VideoFrame> {
        if self.disposed {
            return None;
        }
        if self.state != PlaybackState::Playing {
            return self.last_frame.valid().then(|| self.last_frame.clone());
        }
        let duration = self.durationUs();
        let pos = self.positionUs();
        if duration > 0 && pos >= duration {
            if self.looping {
                self.seekTo(0);
                self.state = PlaybackState::Playing;
                self.base_instant = Some(Instant::now());
            } else {
                self.position_us = duration;
                self.completed = true;
                self.state = PlaybackState::Ended;
                self.base_instant = None;
                self.backend.pumpSetPlaying(false);
                return None;
            }
        }
        let frame = self.backend.readFrame();
        if let Some(mut f) = frame {
            f.seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
            self.last_frame = f.clone();
            return Some(f);
        }
        if self.backend.atEnd() {
            if self.looping {
                self.seekTo(0);
                self.state = PlaybackState::Playing;
                self.base_instant = Some(Instant::now());
            } else if let Some(e) = self.backend.error() {
                self.error = Some(e);
                self.state = PlaybackState::Error;
                self.base_instant = None;
            } else {
                self.completed = true;
                self.state = PlaybackState::Ended;
                self.base_instant = None;
            }
        }
        None
    }
    pub fn takeLatestFrame(&self) -> Option<VideoFrame> {
        self.last_frame.valid().then(|| self.last_frame.clone())
    }
    pub fn hasPendingFrame(&self) -> bool {
        self.last_frame.valid()
    }
    pub fn dispose(&mut self) {
        if self.disposed {
            return;
        }
        self.disposed = true;
        self.state = PlaybackState::Ended;
        self.base_instant = None;
        self.backend.pumpSetPlaying(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::mock::MockVideoBackend;

    #[test]
    fn playback_state_machine() {
        let mut p = VideoPlayback::withBackend(Box::new(MockVideoBackend::new(16, 16, 1_000_000, 10)));
        assert!(p.initialize());
        assert_eq!(p.state(), PlaybackState::Initialized);
        p.play();
        assert_eq!(p.state(), PlaybackState::Playing);
        assert!(p.pump().unwrap().valid());
        p.pause();
        assert_eq!(p.state(), PlaybackState::Paused);
    }

    #[test]
    fn seek_clamp_and_replay() {
        let mut p = VideoPlayback::withBackend(Box::new(MockVideoBackend::new(16, 16, 1_000_000, 10)));
        p.initialize();
        p.seekTo(5_000_000);
        assert_eq!(p.positionUs(), 1_000_000);
        assert!(p.isCompleted());
        p.play();
        assert_eq!(p.positionUs(), 0);
        assert!(!p.isCompleted());
        assert!(p.isPlaying());
    }

    #[test]
    fn speed_and_volume_bounds() {
        let mut p = VideoPlayback::withBackend(Box::new(MockVideoBackend::new(16, 16, 1_000_000, 10)));
        p.initialize();
        assert!(!p.setPlaybackSpeed(0.0));
        assert!(p.setPlaybackSpeed(2.0));
        p.setVolume(3.0);
        assert_eq!(p.volume(), 1.0);
        p.setVolume(-1.0);
        assert_eq!(p.volume(), 0.0);
    }

    #[test]
    fn state_index_roundtrip() {
        for v in [PlaybackState::Idle, PlaybackState::Initialized, PlaybackState::Playing,
            PlaybackState::Paused, PlaybackState::Ended, PlaybackState::Error]
        {
            assert_eq!(state_from_index(state_index(v)), v);
        }
    }
}
