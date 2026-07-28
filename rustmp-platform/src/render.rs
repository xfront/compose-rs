//! 跨平台 GPU 渲染后端：wgpu 30 + valo 0.27，对齐 compose-rs `render::gpu`。
//!
//! DrawCmd → DisplayList → GPU 管线五端共用；只有 Surface 创建按平台分叉。

use std::collections::HashMap;
use std::sync::Arc;

#[cfg(not(any(target_os = "android", target_env = "ohos")))]
use winit::window::Window as WinitWindow;

use rustmp_runtime::runtime::image_cache::{self, DecodedBitmap};
use rustmp_runtime::runtime::{Color, DrawCmd};

use crate::PlatformRenderer;
use valo::{
    Backdrop, ClipOp, Color as ValoColor, DisplayListBuilder, DrawParagraphExt, FillRule,
    FontCollection, Paint, PaintStyle, ParagraphBuilder, PathBuilder, Point as ValoPoint,
    Rect as ValoRect, Refused, Stroke, TextStyle as ValoTextStyle,
};

/// 文本段落缓存上限。compose-rs 用 4096，但每条是完整排版对象（几十 KB 级），
/// 动画页的动态数字文本会持续产生新键；收紧到 1024 并淘汰 1/4，
/// 稳态占用约几 MB，换算命中仍覆盖静态 UI 的全部文本。
const PARA_CACHE_LIMIT: usize = 1024;

/// 小面积玻璃面板跳过 backdrop blur：σ16 的模糊在按钮/图标尺寸上几乎不可见，
/// 却要为每个面板付一次 pass break + 高斯模糊。只保留 tint 与双层高光描边。
const GLASS_BACKDROP_MIN_WIDTH: f32 = 56.0;
const GLASS_BACKDROP_MIN_HEIGHT: f32 = 36.0;
const GLASS_BACKDROP_MIN_AREA: f32 = 10_000.0;

/// 同 σ 的玻璃面板在单帧内共享一次 backdrop 快照（valo `Backdrop::shared`，
/// 对齐 Impeller `shared_filter_snapshot`）：valo 取所有面板的并集区域只模糊一次，
/// 其余面板直接复用，避免停靠工作区每个面板各触发一次 pass break + blur。
fn glass_backdrop_key(blur: f32) -> u64 {
    0x4752_534D_504C_4153 ^ (blur.to_bits() as u64)
}

/// 只有足够大、模糊可见的面板才值得开 backdrop layer。
fn glass_needs_backdrop(width: f32, height: f32) -> bool {
    width >= GLASS_BACKDROP_MIN_WIDTH
        && height >= GLASS_BACKDROP_MIN_HEIGHT
        && width * height >= GLASS_BACKDROP_MIN_AREA
}

/// 五端共享的渲染器：设备/队列一次创建，Surface 按平台窗口句柄创建。
///
/// 参考 compose-rs `render::kernel` 的快路径：命令指纹未变时跳过 DisplayList
/// 重建与 GPU 提交；文本段落缓存有界复用，避免每条 Text 每帧重新排版。
pub struct GpuRenderer {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    context: valo::Context,
    images: HashMap<u64, valo::Image>,
    /// 上一帧指纹 + 已构建的 DisplayList（跨帧复用）。
    frame_cache: Option<(u64, Arc<valo::DisplayList>)>,
    /// 段落缓存：`text|size|color` → 已完成 layout 的 Paragraph。
    para_cache: HashMap<String, valo::Paragraph>,
    /// 软件/CPU 适配器（如 Windows WARP / Microsoft Basic Render Driver）：
    /// 其 backdrop blur 完全在 CPU 上执行，需降级为无模糊玻璃。
    software_adapter: bool,
}

impl GpuRenderer {
    pub fn new() -> Self {
        #[cfg(target_os = "android")]
        let backends = Self::pickAndroidBackend();
        #[cfg(all(target_os = "windows", not(target_os = "android")))]
        let backends = wgpu::Backends::DX12 | wgpu::Backends::VULKAN;
        #[cfg(all(not(target_os = "windows"), not(target_os = "android")))]
        let backends = wgpu::Backends::all();

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("no suitable GPU adapter");
        let info = adapter.get_info();
        let software_adapter = info.device_type == wgpu::DeviceType::Cpu
            || ["basic render", "warp", "swiftshader", "llvmpipe", "software rasterizer"]
                .iter()
                .any(|k| format!("{} {}", info.name, info.driver).to_ascii_lowercase().contains(k));
        let limits = adapter.limits();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: limits,
            ..Default::default()
        }))
        .expect("failed to create wgpu device");
        Self {
            instance,
            adapter,
            context: valo::Context::new(device, queue),
            images: HashMap::new(),
            frame_cache: None,
            para_cache: HashMap::new(),
            software_adapter,
        }
    }

    #[cfg(target_os = "android")]
    fn pickAndroidBackend() -> wgpu::Backends {
        use wgpu::Backends;
        let probe = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: Backends::VULKAN | Backends::GL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapters = pollster::block_on(probe.enumerate_adapters(Backends::VULKAN | Backends::GL));
        let emulator = |name: &str| {
            ["goldfish", "ranchu", "gfxstream", "emulator", "crosvm", "virgl", "qemu", "cuttlefish", "swiftshader"]
                .iter()
                .any(|k| name.to_ascii_lowercase().contains(k))
        };
        let real_vulkan = adapters.iter().any(|adapter| {
            let info = adapter.get_info();
            info.backend == wgpu::Backend::Vulkan
                && !emulator(&format!("{} {}", info.name, info.device))
        });
        if real_vulkan { Backends::VULKAN } else { Backends::GL }
    }

    /// 桌面 winit 窗口 Surface。
    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android"), not(target_env = "ohos")))]
    pub fn surfaceForWinit(&self, window: Arc<WinitWindow>) -> valo::Surface {
        let size = window.inner_size();
        valo::Surface::new(
            &self.instance,
            &self.adapter,
            self.context.device(),
            window,
            [size.width, size.height],
        )
        .expect("failed to create valo surface")
    }

    /// Web winit 窗口 Surface（wgpu raw handle 路径）。
    #[cfg(target_arch = "wasm32")]
    pub fn surfaceForWinit(&self, window: Arc<WinitWindow>) -> valo::Surface {
        let size = window.inner_size();
        let target = unsafe {
            wgpu::SurfaceTargetUnsafe::from_window(&window)
                .expect("failed to get raw window handle from winit window")
        };
        unsafe {
            valo::Surface::new_unsafe(
                &self.instance,
                &self.adapter,
                self.context.device(),
                target,
                [size.width, size.height],
            )
            .expect("failed to create valo surface on wasm")
        }
    }

    /// Android `ANativeWindow` Surface。
    #[cfg(target_os = "android")]
    pub fn surfaceForNativeWindow(&self, nativeWindow: &ndk::native_window::NativeWindow) -> valo::Surface {
        let width = nativeWindow.width() as u32;
        let height = nativeWindow.height() as u32;
        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_window_handle: raw_window_handle::RawWindowHandle::AndroidNdk(
                raw_window_handle::AndroidNdkWindowHandle::new(nativeWindow.ptr().cast()),
            ),
            raw_display_handle: Some(raw_window_handle::RawDisplayHandle::Android(
                raw_window_handle::AndroidDisplayHandle::new(),
            )),
        };
        unsafe {
            valo::Surface::new_unsafe(
                &self.instance,
                &self.adapter,
                self.context.device(),
                target,
                [width, height],
            )
            .expect("failed to create valo surface from ANativeWindow")
        }
    }

    /// iOS `CAMetalLayer` Surface。
    #[cfg(target_os = "ios")]
    pub fn surfaceForMetalLayer(&self, layer: *mut core::ffi::c_void, width: u32, height: u32) -> valo::Surface {
        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_window_handle: raw_window_handle::RawWindowHandle::UiKit(
                raw_window_handle::UiKitWindowHandle::new(
                    std::ptr::NonNull::new(layer).expect("null metal layer"),
                ),
            ),
            raw_display_handle: Some(raw_window_handle::RawDisplayHandle::UiKit(
                raw_window_handle::UiKitDisplayHandle::new(),
            )),
        };
        unsafe {
            valo::Surface::new_unsafe(
                &self.instance,
                &self.adapter,
                self.context.device(),
                target,
                [width, height],
            )
            .expect("failed to create valo surface from metal layer")
        }
    }

    /// OHOS `OHNativeWindow` Surface。
    #[cfg(target_env = "ohos")]
    pub fn surfaceForOhosWindow(&self, window: *mut core::ffi::c_void, width: u32, height: u32) -> valo::Surface {
        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_window_handle: raw_window_handle::RawWindowHandle::OhosNdk(
                raw_window_handle::OhosNdkWindowHandle::new(
                    std::ptr::NonNull::new(window).expect("null OHOS window"),
                ),
            ),
            raw_display_handle: Some(raw_window_handle::RawDisplayHandle::Ohos(
                raw_window_handle::OhosDisplayHandle::new(),
            )),
        };
        unsafe {
            valo::Surface::new_unsafe(
                &self.instance,
                &self.adapter,
                self.context.device(),
                target,
                [width, height],
            )
            .expect("failed to create valo surface from OHNativeWindow")
        }
    }

    /// 丢弃命令指纹缓存，强制下一帧重新提交 GPU。
    /// 窗口从托盘隐藏恢复时 surface 可能重建，缓存命中会显示旧帧 / 背景内容。
    pub fn invalidateFrameCache(&mut self) {
        self.frame_cache = None;
    }

    /// 本帧确实提交 GPU 时返回 `Ok(())`；命令未变走快路径同样返回 `Ok(())`
    /// （跳过 DisplayList 重建与 acquire/render/present，画面保留上一帧）。
    /// `Err(Refused)` 表示拿不到 drawable，调用方保留未渲染标记待下一次唤醒。
    pub fn render(
        &mut self,
        surface: &mut valo::Surface,
        fonts: &mut FontCollection,
        cmds: &[std::rc::Rc<DrawCmd>],
    ) -> Result<(), Refused> {
        let images_changed = self.syncImages();
        let fingerprint = cmdHash(cmds, surface.size());
        if !images_changed {
            if let Some((last, _)) = &self.frame_cache {
                if *last == fingerprint {
                    if std::env::var_os("RUSTMP_TRAY_DEBUG").is_some() {
                        eprintln!("[render] cache hit; skip present");
                    }
                    return Ok(());
                }
            }
        }
        if std::env::var_os("RUSTMP_TRAY_DEBUG").is_some() {
            eprintln!("[render] submit frame; alpha={:?}", surface.alpha());
        }
        let display_list = Arc::new(self.buildDisplayList(cmds, fonts));
        self.frame_cache = Some((fingerprint, display_list.clone()));
        let frame = surface.acquire()?;
        let target = frame.target(Some(ValoColor::rgb(0.10, 0.10, 0.12)));
        self.context.render(&display_list, &target);
        self.context.present(frame);
        Ok(())
    }

    /// DrawCmd → valo DisplayList（文本段落走有界缓存）。
    fn buildDisplayList(&mut self, cmds: &[std::rc::Rc<DrawCmd>], fonts: &mut FontCollection) -> valo::DisplayList {
        let mut builder = DisplayListBuilder::new();
        for cmd in cmds {
            match &**cmd {
                DrawCmd::Rect { x, y, width, height, color } => {
                    builder.draw_rect(
                        to_valo_rect(*x, *y, *width, *height),
                        &Paint { color: to_valo_color(color), style: PaintStyle::Fill, ..Default::default() },
                    );
                }
                DrawCmd::RRect { x, y, width, height, radius, color } => {
                    builder.draw_rrect(
                        to_valo_rect(*x, *y, *width, *height),
                        *radius,
                        &Paint { color: to_valo_color(color), style: PaintStyle::Fill, ..Default::default() },
                    );
                }
                DrawCmd::Path { points, closed, fill, stroke, strokeWidth } => {
                    if points.is_empty() { continue; }
                    let mut path = PathBuilder::new();
                    for (index, (px, py)) in points.iter().enumerate() {
                        if index == 0 { path.move_to((*px, *py)); } else { path.line_to((*px, *py)); }
                    }
                    if *closed { path.close(); }
                    let path = path.build();
                    if let Some(color) = fill {
                        builder.draw_path(
                            &path,
                            FillRule::NonZero,
                            &Paint { color: to_valo_color(color), style: PaintStyle::Fill, ..Default::default() },
                        );
                    }
                    if let Some(color) = stroke {
                        builder.draw_path(
                            &path,
                            FillRule::NonZero,
                            &Paint {
                                color: to_valo_color(color),
                                style: PaintStyle::Stroke(Stroke::new(strokeWidth.max(0.5))),
                                ..Default::default()
                            },
                        );
                    }
                }
                DrawCmd::Text { x, y, text, size, color } => {
                    if text.is_empty() { continue; }
                    let key = paraKey(text, *size, color);
                    if !self.para_cache.contains_key(&key) {
                        let mut paragraph_builder = ParagraphBuilder::new(fonts);
                        paragraph_builder.add_text(
                            text,
                            &ValoTextStyle {
                                size: *size,
                                color: to_valo_color(color),
                                families: vec!["sans-serif".to_string()],
                                ..Default::default()
                            },
                        );
                        let mut paragraph = paragraph_builder.build();
                        paragraph.layout(f32::MAX);
                        self.pruneParaCache();
                        self.para_cache.insert(key.clone(), paragraph);
                    }
                    if let Some(paragraph) = self.para_cache.get(&key) {
                        builder.draw_paragraph(paragraph, ValoPoint::new(*x, *y));
                    }
                }
                DrawCmd::Image { x, y, width, height, image_id } => {
                    if let Some(image) = self.images.get(image_id) {
                        builder.draw_image(image, to_valo_rect(*x, *y, *width, *height), &Paint::default());
                    }
                }
                DrawCmd::GlassPanel { x, y, width, height, radius, tint, blur, highlight, outline, line } => {
                    let rect = to_valo_rect(*x, *y, *width, *height);
                    let has_backdrop = !self.software_adapter && glass_needs_backdrop(*width, *height);
                    builder.save();
                    builder.clip_rrect(rect, *radius, ClipOp::Intersect, true);
                    if has_backdrop {
                        builder.save_layer_backdrop(
                            Some(rect),
                            &Paint::default(),
                            Backdrop::blur(*blur).shared(glass_backdrop_key(*blur)),
                        );
                    }
                    builder.draw_rrect(rect, *radius, &Paint { color: to_valo_color(tint), style: PaintStyle::Fill, ..Default::default() });
                    let stroke = |color: &Color, width: f32| Paint {
                        color: to_valo_color(color),
                        style: PaintStyle::Stroke(Stroke::new(width)),
                        ..Default::default()
                    };
                    builder.draw_rrect(rect, *radius, &stroke(highlight, *line));
                    let inner = to_valo_rect(*x + *line, *y + *line, (*width - *line * 2.0).max(0.0), (*height - *line * 2.0).max(0.0));
                    builder.draw_rrect(inner, (*radius - *line).max(0.0), &stroke(&[highlight[0], highlight[1], highlight[2], highlight[3] * 0.45], *line * 0.8));
                    if has_backdrop {
                        builder.restore();
                    }
                    builder.restore();
                    if outline[3] > 0.0 {
                        builder.draw_rrect(rect, *radius, &stroke(outline, *line));
                    }
                }
                DrawCmd::ClipRect { x, y, width, height } => {
                    builder.save();
                    builder.clip_rect(to_valo_rect(*x, *y, *width, *height), ClipOp::Intersect, false);
                }
                DrawCmd::RestoreClip => builder.restore(),
            }
        }
        builder.build()
    }

    /// 段落缓存到限时淘汰 1/4（对齐 compose-rs `TextContext`）。
    fn pruneParaCache(&mut self) {
        if self.para_cache.len() < PARA_CACHE_LIMIT { return; }
        let keys: Vec<String> = self.para_cache.keys().take(PARA_CACHE_LIMIT / 4).cloned().collect();
        for key in keys { self.para_cache.remove(&key); }
    }

    /// 同步图片上传/移除，返回本帧是否有图片变化（有变化必须让帧缓存失效）。
    fn syncImages(&mut self) -> bool {
        let (uploads, removals) = image_cache::takeChanges();
        let changed = !uploads.is_empty() || !removals.is_empty();
        for id in removals {
            self.images.remove(&id);
        }
        for (id, bitmap) in uploads {
            let DecodedBitmap { rgba, width, height } = bitmap;
            let image = self.context.upload_image(
                valo::ImageDesc { size: [width, height], premultiplied: false, mips: false },
                &rgba,
            );
            self.images.insert(id, image);
        }
        changed
    }
}

// ══════════════════════════ 帧指纹 / 段落键 ══════════════════════════

/// FNV-1a 混合一步。
fn mixHash(h: &mut u64, value: u64) {
    *h ^= value;
    *h = h.wrapping_mul(0x100000001b3);
}

fn mixF32(h: &mut u64, value: f32) {
    mixHash(h, value.to_bits() as u64);
}

fn mixColor(h: &mut u64, color: &Color) {
    for channel in color { mixF32(h, *channel); }
}

fn mixRect(h: &mut u64, x: f32, y: f32, width: f32, height: f32) {
    mixF32(h, x); mixF32(h, y); mixF32(h, width); mixF32(h, height);
}

/// 命令内容指纹（含 surface 尺寸）。对齐 compose-rs `segment_hash` 的用途：
/// O(M) 轻量哈希取代每帧重建 DisplayList / 文本排版 / GPU 上传。
fn cmdHash(cmds: &[std::rc::Rc<DrawCmd>], surface: [u32; 2]) -> u64 {
    let mut h = 0xcbf29ce484222325;
    mixHash(&mut h, surface[0] as u64);
    mixHash(&mut h, surface[1] as u64);
    mixHash(&mut h, cmds.len() as u64);
    for cmd in cmds {
        match &**cmd {
            DrawCmd::Rect { x, y, width, height, color } => {
                mixHash(&mut h, 1); mixRect(&mut h, *x, *y, *width, *height); mixColor(&mut h, color);
            }
            DrawCmd::RRect { x, y, width, height, radius, color } => {
                mixHash(&mut h, 2); mixRect(&mut h, *x, *y, *width, *height);
                mixF32(&mut h, *radius); mixColor(&mut h, color);
            }
            DrawCmd::Path { points, closed, fill, stroke, strokeWidth } => {
                mixHash(&mut h, 3);
                mixHash(&mut h, *closed as u64);
                mixF32(&mut h, *strokeWidth);
                mixHash(&mut h, points.len() as u64);
                for (px, py) in points { mixF32(&mut h, *px); mixF32(&mut h, *py); }
                for color in [fill, stroke] {
                    match color { Some(c) => { mixHash(&mut h, 1); mixColor(&mut h, c); }, None => mixHash(&mut h, 0) }
                }
            }
            DrawCmd::Text { x, y, text, size, color } => {
                mixHash(&mut h, 4);
                mixF32(&mut h, *x); mixF32(&mut h, *y); mixF32(&mut h, *size);
                mixColor(&mut h, color);
                for byte in text.as_bytes() { mixHash(&mut h, *byte as u64); }
            }
            DrawCmd::Image { x, y, width, height, image_id } => {
                mixHash(&mut h, 5); mixRect(&mut h, *x, *y, *width, *height); mixHash(&mut h, *image_id);
            }
            DrawCmd::GlassPanel { x, y, width, height, radius, tint, blur, highlight, outline, line } => {
                mixHash(&mut h, 6); mixRect(&mut h, *x, *y, *width, *height);
                mixF32(&mut h, *radius); mixF32(&mut h, *blur); mixF32(&mut h, *line);
                for color in [tint, highlight, outline] { mixColor(&mut h, color); }
            }
            DrawCmd::ClipRect { x, y, width, height } => {
                mixHash(&mut h, 7); mixRect(&mut h, *x, *y, *width, *height);
            }
            DrawCmd::RestoreClip => mixHash(&mut h, 8),
        }
    }
    h
}

/// 段落缓存键：文本 + 字号 + 颜色（位模式，避免 f32 的 Eq/Hash 约束）。
fn paraKey(text: &str, size: f32, color: &Color) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}",
        text, size.to_bits(), color[0].to_bits(), color[1].to_bits(), color[2].to_bits(), color[3].to_bits()
    )
}

/// 把共享 `GpuRenderer` 包装成 `PlatformRenderer`，供单 Surface 平台宿主使用。
pub struct GpuSurfaceRenderer {
    renderer: GpuRenderer,
    surface: valo::Surface,
    fonts: FontCollection,
}

impl GpuSurfaceRenderer {
    pub fn new(renderer: GpuRenderer, surface: valo::Surface, fonts: FontCollection) -> Self {
        Self { renderer, surface, fonts }
    }
}

impl PlatformRenderer for GpuSurfaceRenderer {
    fn render(&mut self, commands: &[std::rc::Rc<DrawCmd>], _viewport: (f32, f32), _display_scale: f32) {
        // 单 Surface 平台由宿主帧循环再次驱动；拿不到 drawable 就跳过本帧。
        let _ = self.renderer.render(&mut self.surface, &mut self.fonts, commands);
    }
}

fn to_valo_color(color: &Color) -> ValoColor {
    ValoColor::rgba(color[0], color[1], color[2], color[3])
}

fn to_valo_rect(x: f32, y: f32, width: f32, height: f32) -> ValoRect {
    ValoRect::from_ltrb(x, y, x + width, y + height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32) -> DrawCmd {
        DrawCmd::Rect { x, y: 0.0, width: 10.0, height: 10.0, color: [0.1, 0.2, 0.3, 1.0] }
    }

    #[test]
    fn command_fingerprint_is_stable_and_sensitive() {
        let a: Vec<_> = vec![rect(1.0), DrawCmd::RestoreClip].into_iter().map(std::rc::Rc::new).collect();
        let b: Vec<_> = vec![rect(1.0), DrawCmd::RestoreClip].into_iter().map(std::rc::Rc::new).collect();
        let changed: Vec<_> = vec![rect(2.0), DrawCmd::RestoreClip].into_iter().map(std::rc::Rc::new).collect();
        assert_eq!(cmdHash(&a, [800, 600]), cmdHash(&b, [800, 600]));
        assert_ne!(cmdHash(&a, [800, 600]), cmdHash(&changed, [800, 600]));
        assert_ne!(cmdHash(&a, [800, 600]), cmdHash(&a, [801, 600]), "surface 尺寸参与指纹");
    }

    #[test]
    fn paragraph_key_separates_text_size_and_color() {
        let white = [1.0, 1.0, 1.0, 1.0];
        let red = [1.0, 0.0, 0.0, 1.0];
        assert_eq!(paraKey("A", 12.0, &white), paraKey("A", 12.0, &white));
        assert_ne!(paraKey("A", 12.0, &white), paraKey("B", 12.0, &white));
        assert_ne!(paraKey("A", 12.0, &white), paraKey("A", 13.0, &white));
        assert_ne!(paraKey("A", 12.0, &white), paraKey("A", 12.0, &red));
    }

    #[test]
    fn glass_backdrop_only_for_large_panels_and_shared_by_sigma() {
        assert!(!glass_needs_backdrop(82.0, 22.0), "小按钮不做 backdrop 模糊");
        assert!(!glass_needs_backdrop(1200.0, 28.0), "细长条不做 backdrop 模糊");
        assert!(glass_needs_backdrop(1200.0, 48.0), "标题栏/停靠面板做 backdrop 模糊");
        assert_eq!(glass_backdrop_key(16.0), glass_backdrop_key(16.0));
        assert_ne!(glass_backdrop_key(16.0), glass_backdrop_key(8.0));
    }
}
