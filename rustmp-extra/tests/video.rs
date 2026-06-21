//! 视频模块跨层回归测试（对齐参考 6 个纯状态机单测中的跨层子集；播放状态机
//! 的 3 个已内嵌于 `video/playback.rs`）。
//!
//! 注意：`VideoPlayerController` 内部创建 `MutableState`，必须在
//! `ComposeContext::new()` 之后构造（memory e4127783：state id 注册依赖运行时上下文）。

use rustmp::runtime::runtime::ComposeContext;
use rustmp_animation::driver::{animFramesRequested, takeAnimFramesRequest};
use rustmp_extra::{
    ffmpegCompiled, videoBackendCatalog, MockVideoBackend, VideoBackendKind, VideoPlayerController,
    VideoPlayerValue,
};

/// 后端目录形状：FFmpeg 条目与编译开关一致（探测失败退回 Mock 时目录无 FFmpeg）。
#[test]
fn catalog_shape() {
    let c = videoBackendCatalog();
    assert_eq!(
        c.catalog().iter().any(|e| e.kind == VideoBackendKind::Ffmpeg),
        cfg!(compose_ffmpeg)
    );
    assert_eq!(ffmpegCompiled(), cfg!(compose_ffmpeg));
}

/// 控制器快照默认值与宽高比语义（未初始化退回 1.0）。
#[test]
fn player_value_defaults_and_aspect() {
    let v = VideoPlayerValue::default();
    assert!((v.aspectRatio() - 1.0).abs() < 1e-9);
    let v = VideoPlayerValue {
        is_initialized: true,
        width: 160,
        height: 90,
        ..Default::default()
    };
    assert!((v.aspectRatio() - 16.0 / 9.0).abs() < 1e-9);
}

/// 控制器命令通道：会话同一性 / 播放暂停 / 音量与倍速边界 / seek 乐观反馈。
#[test]
fn controller_value_and_session() {
    let _context = ComposeContext::new();
    let c = VideoPlayerController::withBackend(Box::new(MockVideoBackend::new(
        16,
        16,
        2_000_000,
        20,
    )));
    let c2 = c.clone();
    assert!(c.isSameSession(&c2));
    c.initialize();
    c.play();
    c.pause();
    assert!(!c.value().is_playing);
    c.setVolume(0.25);
    assert!((c.value().volume - 0.25).abs() < 1e-9);
    assert!(!c.setPlaybackSpeed(0.0));
    c.seekTo(500_000);
    assert_eq!(c.value().position_us, 500_000);
}

/// 播放/seek 才请求下一帧；暂停后 `onFrame` 不再续帧，避免空闲 60fps 空转。
#[test]
fn frame_requests_follow_playback_state() {
    let _context = ComposeContext::new();
    let c = VideoPlayerController::withBackend(Box::new(MockVideoBackend::new(
        16,
        16,
        1_000_000,
        20,
    )));
    let _ = takeAnimFramesRequest();
    c.initialize();
    c.play();
    assert!(animFramesRequested());
    assert!(takeAnimFramesRequest());

    c.pause();
    let _ = takeAnimFramesRequest();
    let _ = c.onFrame();
    assert!(!animFramesRequested(), "paused player must not keep requesting frames");

    let _ = takeAnimFramesRequest();
    c.seekTo(250_000);
    assert!(animFramesRequested(), "seek needs one frame to refresh the画面");
    let _ = takeAnimFramesRequest();
    c.dispose();
}
