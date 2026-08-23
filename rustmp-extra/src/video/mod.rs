//! 视频播放：来源探测 / 解码后端表 / FFmpeg 真解码 / 播放状态机 / 控制器 / 组合函数控件。
//!
//! 对齐 compose-material `widgets/video.rs` 的分层：
//! - 数据层（本文件）：`VideoSource` / `VideoInfo` / `VideoFrame` / `AudioChunk`；
//! - 后端层（`backend`）：`VideoDecoderBackend` trait + 后端目录/偏好/能力（FFmpeg 由
//!   `build.rs` 探测到系统/vcpkg FFmpeg 时启用 `cfg(compose_ffmpeg)`，否则只有 Mock）；
//! - 播放层（`playback`）：`VideoPlayback`（媒体时钟 + seek/循环/倍速/音量）在解码线程上运行；
//! - 线程层（`controller`）：`VideoPlayerController` 用原子命令驱动解码线程，帧经 mailbox
//!   送回主线程；
//! - 控件层（`widgets`）：`Video` 画面、可点击进度条、`VideoControls`、`VideoPlayer`、
//!   `VideoPlayerWidget`（自动隐藏）。
//!
//! 帧显示复用 runtime 的 `image_cache`：解码线程只把 RGBA 帧送进 mailbox，主线程帧驱动
//! 取最新帧、逐帧分配新 `image_id` 并 `submitDecoded`，控件 emit `DrawCmd::Image`；旧纹理
//! 同帧 `dropImage`，避免显存无限增长。
//!
//! 音频：FFmpeg 后端能探测音轨并上报 `hasAudioStream`，但本工程尚无音频输出后端，
//! 因此播放是静音的（与参考实现的能力边界一致）。

#![allow(non_snake_case)]

pub mod backend;
pub mod controller;
pub mod mock;
pub mod playback;
pub mod ui;
pub mod widgets;

#[cfg(compose_ffmpeg)]
pub mod ffmpeg;

pub use backend::{
    clearRegisteredVideoBackends, createBackend, ffmpegCompiled, registerVideoBackend,
    registeredVideoBackends, setVideoBackendPreference, videoBackendCatalog,
    videoBackendPreference, videoCapabilities, VideoBackendCatalog, VideoBackendFactory,
    VideoBackendKind, VideoBackendPreference, VideoBackendRegistration, VideoBackendStatus,
    VideoCapabilities, VideoDecoderBackend,
};
pub use controller::{DurationRange, FrameSlot, VideoPlayerController, VideoPlayerValue};
pub use mock::MockVideoBackend;
pub use playback::{PlaybackState, VideoPlayback};
pub use ui::{VideoUi, VideoUiHot};
pub use widgets::{
    Video, VideoControls, VideoControlsBuilder, VideoControlsOverlay, VideoPlayer,
    VideoPlayerWidget, STAGE_FADE_SECS, STAGE_HIDE_DELAY_SECS,
};

// ── 数据层 ──────────────────────────────────────────────────────────────────

/// 媒体内容形态（决定后端选择与控件行为）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VideoMediaKind {
    #[default]
    Unknown,
    /// 容器化视频（mp4/mkv/webm…）。
    VideoContainer,
    /// 逐帧动画图（GIF/WebP 动图）。
    AnimatedImage,
    /// 静态图（PNG/JPEG…）。
    StaticImage,
}

/// 视频来源类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoSourceType {
    Asset,
    Network,
    File,
    ContentUri,
}
impl Default for VideoSourceType {
    fn default() -> Self {
        Self::File
    }
}

/// 解码输入：文件路径 / 网络地址 / 资产名 / 内存字节。
#[derive(Clone, Debug, Default)]
pub struct VideoSource {
    pub source_type: VideoSourceType,
    pub uri: String,
    /// 扩展名级别的格式提示（如 "mp4"），供无扩展名来源使用。
    pub format_hint: String,
    pub bytes: Vec<u8>,
}
impl VideoSource {
    pub fn file(path: impl Into<String>) -> Self {
        Self { source_type: VideoSourceType::File, uri: path.into(), ..Default::default() }
    }
    pub fn network(url: impl Into<String>) -> Self {
        Self { source_type: VideoSourceType::Network, uri: url.into(), ..Default::default() }
    }
    pub fn asset(name: impl Into<String>) -> Self {
        Self { source_type: VideoSourceType::Asset, uri: name.into(), ..Default::default() }
    }
    pub fn memory(bytes: Vec<u8>, format_hint: impl Into<String>) -> Self {
        Self {
            source_type: VideoSourceType::File,
            uri: String::new(),
            format_hint: format_hint.into(),
            bytes,
        }
    }
}

/// 解码器探测出的媒体元信息。
#[derive(Clone, Debug, Default)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub duration_us: i64,
    pub frame_rate: f64,
    /// 旋转校正（度），来自容器元数据。
    pub rotation: i32,
    pub has_audio: bool,
    pub kind: VideoMediaKind,
    pub codec: String,
}

/// 一帧解码结果：RGBA8（每像素 4 字节，straight alpha）。
#[derive(Clone, Debug, Default)]
pub struct VideoFrame {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub pts_us: i64,
    pub seq: u64,
}
impl VideoFrame {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn valid(&self) -> bool {
        self.width > 0 && self.height > 0 && !self.rgba.is_empty()
    }
}

/// 音轨参数（当前工程无音频输出，仅作探测上报）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioFormat {
    pub sample_rate: u32,
    pub channels: u16,
}

/// 一段 PCM 音频样本。
#[derive(Clone, Debug, Default)]
pub struct AudioChunk {
    pub format: AudioFormat,
    pub pts_us: i64,
    pub samples: Vec<i16>,
}
