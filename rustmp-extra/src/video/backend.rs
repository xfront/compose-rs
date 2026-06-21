//! 解码后端层：trait 契约 + 后端注册表 / 偏好 / 能力目录。
//!
//! 进程级状态挂运行时扩展槽（`rustmp_runtime::runtime::extension`）：
//! `registerVideoBackend` / `setVideoBackendPreference` 由宿主在启动期（无组合上下文）
//! 调用，`videoCapabilities` 与 `createBackend` 也在组合外读取，单测更是直接查 catalog——
//! 没有可归属的 UI 节点，不引入 thread_local。

use std::rc::Rc;

use rustmp_runtime::runtime::extension;

use super::{AudioChunk, AudioFormat, VideoInfo, VideoSource};

/// 解码后端类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VideoBackendKind {
    /// 宿主注册的平台后端（含 Mock）。
    System,
    /// FFmpeg C FFI 后端（`cfg(compose_ffmpeg)` 编译期启用）。
    Ffmpeg,
    /// 逐帧动画图后端（保留枚举，当前无实现）。
    AnimatedImage,
}

/// 后端选择偏好。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VideoBackendPreference {
    #[default]
    Auto,
    SystemFirst,
    FfmpegFirst,
    SystemOnly,
    FfmpegOnly,
}

/// 目录里一个后端的可见状态。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VideoBackendStatus {
    pub name: String,
    pub kind: VideoBackendKind,
    pub compiled: bool,
    pub available: bool,
    /// 后端自身是否带音频输出（当前全部 false：工程尚无音频输出层）。
    pub self_audio: bool,
    pub audio_name: String,
    pub note: String,
}

/// 按偏好排序后的后端目录。
#[derive(Clone, Debug, Default)]
pub struct VideoBackendCatalog {
    entries: Vec<VideoBackendStatus>,
}
impl VideoBackendCatalog {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn catalog(&self) -> Vec<VideoBackendStatus> {
        self.entries.clone()
    }
    pub fn preferred(&self) -> Option<VideoBackendKind> {
        self.entries.iter().find(|e| e.available).map(|e| e.kind)
    }
}

/// 平台解码能力摘要。
#[derive(Clone, Debug, Default)]
pub struct VideoCapabilities {
    pub ffmpeg: bool,
    pub animated_image: bool,
    pub native_audio: bool,
    pub platform_decoder: bool,
    pub system_decoder: bool,
    pub system_name: String,
    pub system_audio_name: String,
    pub native_name: String,
}
impl VideoCapabilities {
    pub fn summary(&self) -> String {
        if self.native_name.is_empty() {
            "只有 Mock 后端（无 FFmpeg / 系统解码）".into()
        } else if self.native_audio {
            format!("{}（有声：{}）", self.native_name, self.system_audio_name)
        } else {
            format!("{}（无声 + 墙钟）", self.native_name)
        }
    }
}

/// 宿主注入的解码后端工厂；`error` 用于回填打开失败的原因。
pub type VideoBackendFactory =
    Rc<dyn Fn(&VideoSource, &mut String) -> Option<Box<dyn VideoDecoderBackend>>>;

/// 一个注册表条目；`factory` 为 `None` 表示仅占位（不可用）。
#[derive(Clone)]
pub struct VideoBackendRegistration {
    pub name: String,
    pub audio_name: String,
    pub factory: Option<VideoBackendFactory>,
    pub platform_decoder: bool,
}

/// 解码后端 trait：宿主可注入真后端，控制层只依赖此接口。
///
/// `pump_*` 系列给「自行驱动播放时钟」的后端（如平台播放器）使用：
/// `pumpDriven()` 为 true 时控制层不再自管墙钟，改询问 `pumpPositionUs`。
pub trait VideoDecoderBackend: Send {
    fn kind(&self) -> VideoBackendKind;
    fn info(&self) -> Option<VideoInfo>;
    fn readFrame(&mut self) -> Option<super::VideoFrame>;
    fn seekTo(&mut self, pts_us: i64);
    fn atEnd(&self) -> bool;
    fn error(&self) -> Option<String> {
        None
    }
    fn hasAudioStream(&self) -> bool {
        false
    }
    fn audioFormat(&self) -> Option<AudioFormat> {
        None
    }
    fn readAudio(&mut self) -> Option<AudioChunk> {
        None
    }
    fn flushAudio(&mut self) {}
    fn pumpDriven(&self) -> bool {
        false
    }
    fn pumpSetPlaying(&mut self, _playing: bool) {}
    fn pumpSetSpeed(&mut self, _speed: f64) {}
    fn pumpSetVolume(&mut self, _volume: f64) {}
    fn pumpPositionUs(&self) -> Option<i64> {
        None
    }
}

pub fn setVideoBackendPreference(p: VideoBackendPreference) {
    *extension::<VideoBackendPreference>().borrow_mut() = p;
}
pub fn videoBackendPreference() -> VideoBackendPreference {
    *extension::<VideoBackendPreference>().borrow()
}

/// 注册或按名覆盖一个后端；`factory` 缺失时拒绝。
pub fn registerVideoBackend(reg: VideoBackendRegistration) -> bool {
    if reg.factory.is_none() {
        return false;
    }
    let handle = extension::<Vec<VideoBackendRegistration>>();
    let mut registry = handle.borrow_mut();
    if let Some(old) = registry.iter_mut().find(|x| x.name == reg.name) {
        *old = reg;
    } else {
        registry.push(reg);
    }
    true
}

pub fn clearRegisteredVideoBackends() {
    extension::<Vec<VideoBackendRegistration>>().borrow_mut().clear();
}

pub fn registeredVideoBackends() -> Vec<VideoBackendRegistration> {
    extension::<Vec<VideoBackendRegistration>>().borrow().clone()
}

pub fn ffmpegCompiled() -> bool {
    cfg!(compose_ffmpeg)
}

/// 偏好 → 探测顺序。
fn preferenceOrder(pref: VideoBackendPreference) -> Vec<VideoBackendKind> {
    match pref {
        VideoBackendPreference::FfmpegFirst => {
            vec![VideoBackendKind::Ffmpeg, VideoBackendKind::System]
        }
        VideoBackendPreference::SystemOnly => vec![VideoBackendKind::System],
        VideoBackendPreference::FfmpegOnly => vec![VideoBackendKind::Ffmpeg],
        VideoBackendPreference::Auto | VideoBackendPreference::SystemFirst => {
            vec![VideoBackendKind::System, VideoBackendKind::Ffmpeg]
        }
    }
}

pub fn videoBackendCatalog() -> VideoBackendCatalog {
    let order = preferenceOrder(videoBackendPreference());
    let mut entries = Vec::new();
    for kind in order {
        match kind {
            VideoBackendKind::System => {
                for reg in registeredVideoBackends() {
                    entries.push(VideoBackendStatus {
                        name: reg.name,
                        kind: VideoBackendKind::System,
                        compiled: reg.factory.is_some(),
                        available: reg.factory.is_some(),
                        self_audio: false,
                        audio_name: reg.audio_name,
                        note: String::new(),
                    });
                }
            }
            VideoBackendKind::Ffmpeg if cfg!(compose_ffmpeg) => {
                entries.push(VideoBackendStatus {
                    name: "FFmpeg".into(),
                    kind: VideoBackendKind::Ffmpeg,
                    compiled: true,
                    available: true,
                    self_audio: false,
                    audio_name: "FFmpeg+平台输出（待接入）".into(),
                    note: "视频解码可用，当前无音频输出".into(),
                });
            }
            _ => {}
        }
    }
    VideoBackendCatalog { entries }
}

pub fn videoCapabilities() -> VideoCapabilities {
    let catalog = videoBackendCatalog();
    let first = catalog.entries.iter().find(|e| e.available);
    let name = first.map(|e| e.name.clone()).unwrap_or_default();
    VideoCapabilities {
        ffmpeg: cfg!(compose_ffmpeg),
        animated_image: false,
        native_audio: false,
        platform_decoder: first.map(|e| e.kind == VideoBackendKind::System).unwrap_or(false),
        system_decoder: first.map(|e| e.kind == VideoBackendKind::System).unwrap_or(false),
        system_audio_name: first.map(|e| e.audio_name.clone()).unwrap_or_default(),
        system_name: name.clone(),
        native_name: name,
    }
}

/// 按目录顺序尝试创建可用后端；全部失败时把原因写入 `error`。
pub fn createBackend(source: &VideoSource, error: &mut String) -> Option<Box<dyn VideoDecoderBackend>> {
    for status in videoBackendCatalog().catalog() {
        if !status.available {
            continue;
        }
        if status.kind == VideoBackendKind::Ffmpeg {
            #[cfg(compose_ffmpeg)]
            if let Some(b) = super::ffmpeg::FfmpegVideoBackend::open(source, error) {
                return Some(Box::new(b));
            }
            #[cfg(not(compose_ffmpeg))]
            let _ = error;
        } else {
            for reg in registeredVideoBackends() {
                if reg.name != status.name {
                    continue;
                }
                if let Some(factory) = &reg.factory {
                    if let Some(b) = factory(source, error) {
                        return Some(b);
                    }
                }
            }
        }
    }
    if error.is_empty() {
        *error = if cfg!(compose_ffmpeg) {
            "没有可用解码后端".into()
        } else {
            "FFmpeg 未编译进来，也没有注册后端".into()
        };
    }
    None
}
