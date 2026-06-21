//! FFmpeg C FFI 后端（`cfg(compose_ffmpeg)`）：由 build.rs 探测到系统/vcpkg FFmpeg
//! 并编译 `csrc/ffmpeg_shim.c` 后启用。Rust 侧只持有不透明上下文指针。

use std::ffi::{c_char, c_int, c_void, CStr, CString};

use super::backend::{VideoBackendKind, VideoDecoderBackend};
use super::{VideoFrame, VideoInfo, VideoMediaKind, VideoSource};

mod ffi {
    use std::ffi::{c_char, c_int, c_void};

    unsafe extern "C" {
        pub fn compose_ffmpeg_open(
            uri: *const c_char,
            bytes: *const u8,
            bytes_len: c_int,
            format_hint: *const c_char,
            width: *mut c_int,
            height: *mut c_int,
            duration_us: *mut i64,
            frame_rate: *mut f64,
            rotation: *mut c_int,
            has_audio: *mut c_int,
            codec_name: *mut c_char,
            codec_name_len: c_int,
            err: *mut c_char,
            err_len: c_int,
        ) -> *mut c_void;
        pub fn compose_ffmpeg_read(
            ctx: *mut c_void,
            rgba: *mut *mut u8,
            width: *mut c_int,
            height: *mut c_int,
            pts_us: *mut i64,
        ) -> c_int;
        pub fn compose_ffmpeg_release_buffer(ptr: *mut u8);
        pub fn compose_ffmpeg_seek(ctx: *mut c_void, pts_us: i64);
        pub fn compose_ffmpeg_at_end(ctx: *mut c_void) -> c_int;
        pub fn compose_ffmpeg_error(ctx: *mut c_void) -> *const c_char;
        pub fn compose_ffmpeg_close(ctx: *mut c_void);
    }
}

pub struct FfmpegVideoBackend {
    ctx: *mut c_void,
    info: VideoInfo,
}
unsafe impl Send for FfmpegVideoBackend {}
impl FfmpegVideoBackend {
    pub fn open(source: &VideoSource, error: &mut String) -> Option<Self> {
        let uri = CString::new(source.uri.as_str()).unwrap_or_default();
        let hint = CString::new(source.format_hint.as_str()).unwrap_or_default();
        let mut w: c_int = 0;
        let mut h: c_int = 0;
        let mut duration = 0i64;
        let mut fps = 0.0f64;
        let mut rotation: c_int = 0;
        let mut audio: c_int = 0;
        let mut codec = [0 as c_char; 64];
        let mut err = [0 as c_char; 256];
        let bytes_ptr = if source.bytes.is_empty() {
            std::ptr::null()
        } else {
            source.bytes.as_ptr()
        };
        let ctx = unsafe {
            ffi::compose_ffmpeg_open(
                if source.bytes.is_empty() { uri.as_ptr() } else { std::ptr::null() },
                bytes_ptr,
                source.bytes.len() as c_int,
                if source.format_hint.is_empty() { std::ptr::null() } else { hint.as_ptr() },
                &mut w,
                &mut h,
                &mut duration,
                &mut fps,
                &mut rotation,
                &mut audio,
                codec.as_mut_ptr(),
                codec.len() as c_int,
                err.as_mut_ptr(),
                err.len() as c_int,
            )
        };
        if ctx.is_null() {
            let msg = unsafe { CStr::from_ptr(err.as_ptr()) }
                .to_string_lossy()
                .to_string();
            *error = if msg.is_empty() { "FFmpeg 打开失败".into() } else { msg };
            return None;
        }
        let codec_name = unsafe { CStr::from_ptr(codec.as_ptr()) }
            .to_string_lossy()
            .to_string();
        let kind = if w == 0 || h == 0 {
            VideoMediaKind::Unknown
        } else if fps > 0.0 {
            VideoMediaKind::VideoContainer
        } else {
            VideoMediaKind::StaticImage
        };
        Some(Self {
            ctx,
            info: VideoInfo {
                width: w as u32,
                height: h as u32,
                duration_us: duration,
                frame_rate: fps,
                rotation: rotation as i32,
                has_audio: audio != 0,
                kind,
                codec: codec_name,
            },
        })
    }
}
impl Drop for FfmpegVideoBackend {
    fn drop(&mut self) {
        unsafe { ffi::compose_ffmpeg_close(self.ctx) };
    }
}
impl VideoDecoderBackend for FfmpegVideoBackend {
    fn kind(&self) -> VideoBackendKind {
        VideoBackendKind::Ffmpeg
    }
    fn info(&self) -> Option<VideoInfo> {
        Some(self.info.clone())
    }
    fn readFrame(&mut self) -> Option<VideoFrame> {
        let mut ptr: *mut u8 = std::ptr::null_mut();
        let (mut w, mut h, mut pts) = (0 as c_int, 0 as c_int, 0i64);
        let ret = unsafe { ffi::compose_ffmpeg_read(self.ctx, &mut ptr, &mut w, &mut h, &mut pts) };
        if ret <= 0 || ptr.is_null() {
            return None;
        }
        let len = (w.max(0) as usize) * (h.max(0) as usize) * 4;
        let rgba = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
        unsafe { ffi::compose_ffmpeg_release_buffer(ptr) };
        Some(VideoFrame {
            rgba,
            width: w as u32,
            height: h as u32,
            pts_us: pts,
            seq: 0,
        })
    }
    fn seekTo(&mut self, pts_us: i64) {
        unsafe { ffi::compose_ffmpeg_seek(self.ctx, pts_us) };
    }
    fn atEnd(&self) -> bool {
        unsafe { ffi::compose_ffmpeg_at_end(self.ctx) != 0 }
    }
    fn error(&self) -> Option<String> {
        let p = unsafe { ffi::compose_ffmpeg_error(self.ctx) };
        if p.is_null() {
            return None;
        }
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }
    fn hasAudioStream(&self) -> bool {
        self.info.has_audio
    }
}
