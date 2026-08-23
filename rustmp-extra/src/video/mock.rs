//! Mock 后端：纯色渐变帧序列，供离线演示与回归测试（无任何系统依赖）。

use super::backend::{VideoBackendKind, VideoDecoderBackend};
use super::{VideoFrame, VideoInfo, VideoMediaKind};

pub struct MockVideoBackend {
    info: VideoInfo,
    frames: Vec<VideoFrame>,
    index: usize,
}
impl MockVideoBackend {
    /// `frames` 帧均分 `duration_us`；每帧为单一灰度（随帧序渐变）的纯色图。
    pub fn new(width: u32, height: u32, duration_us: i64, frames: usize) -> Self {
        let n = frames.max(1);
        let frames = (0..frames)
            .map(|i| VideoFrame {
                rgba: vec![((i * 40) % 255) as u8; (width * height * 4) as usize],
                width,
                height,
                pts_us: i as i64 * duration_us / n as i64,
                seq: 0,
            })
            .collect();
        Self {
            info: VideoInfo {
                width,
                height,
                duration_us,
                kind: VideoMediaKind::VideoContainer,
                codec: "mock".into(),
                ..Default::default()
            },
            frames,
            index: 0,
        }
    }
}
impl VideoDecoderBackend for MockVideoBackend {
    fn kind(&self) -> VideoBackendKind {
        VideoBackendKind::System
    }
    fn info(&self) -> Option<VideoInfo> {
        Some(self.info.clone())
    }
    fn readFrame(&mut self) -> Option<VideoFrame> {
        let f = self.frames.get(self.index)?.clone();
        self.index += 1;
        Some(f)
    }
    fn seekTo(&mut self, pts_us: i64) {
        let step = self.info.duration_us.max(1) / self.frames.len().max(1) as i64;
        self.index = (pts_us / step.max(1)) as usize;
    }
    fn atEnd(&self) -> bool {
        self.index >= self.frames.len()
    }
}
