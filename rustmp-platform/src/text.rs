//! 跨平台文本测量上下文：对齐 compose-rs `render::kernel::init_text_context`。
//! 字体扫描在桌面/移动由平台文件系统提供；组合层统一消费 runtime TextMetrics。

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use rustmp_runtime::prelude::{provideTextMeasurer, TextMetrics};
use valo::{FontCollection, ParagraphBuilder, TextStyle as ValoTextStyle};

/// 测量缓存上限；按钮/控件每帧都会查宽度，避免重复排版。
const MEASURE_CACHE_LIMIT: usize = 1024;

/// 初始化文本测量器；所有平台后端在组合前调用一次。
pub fn initTextContext() {
    let fonts = Rc::new(RefCell::new(defaultFontCollection()));
    let cache = Rc::new(RefCell::new(HashMap::<(String, u32), TextMetrics>::new()));
    provideTextMeasurer(Rc::new(move |text: &str, size: f32| {
        if text.is_empty() {
            return TextMetrics::default();
        }
        let key = (text.to_string(), size.to_bits());
        if let Some(metrics) = cache.borrow().get(&key) {
            return metrics.clone();
        }
        let style = ValoTextStyle {
            size,
            families: vec!["sans-serif".to_string()],
            ..Default::default()
        };
        let mut fonts_ref = fonts.borrow_mut();
        let mut paragraph_builder = ParagraphBuilder::new(&mut fonts_ref);
        paragraph_builder.add_text(text, &style);
        let mut paragraph = paragraph_builder.build();
        paragraph.layout(f32::MAX);
        let mut offsets = Vec::with_capacity(text.chars().count());
        for (byte, _) in text.char_indices() {
            offsets.push(paragraph.caret_for_offset(byte).x);
        }
        offsets.push(paragraph.caret_for_offset(text.len()).x);
        drop(fonts_ref);
        let metrics = TextMetrics { width: paragraph.width(), height: paragraph.height(), offsets };
        let mut map = cache.borrow_mut();
        if map.len() >= MEASURE_CACHE_LIMIT {
            map.clear();
        }
        map.insert(key, metrics.clone());
        metrics
    }));
}

/// 桌面默认字体集合：扫描系统字体目录，按拉丁 / CJK / 等宽各取一个。
pub fn defaultFontCollection() -> FontCollection {
    let mut collection = FontCollection::default();
    let mut files = Vec::new();
    for root in fontRoots() {
        collectFontFiles(&root, 0, &mut files);
    }
    if files.is_empty() {
        return collection;
    }

    let pick = |keys: &[&str]| -> Option<PathBuf> {
        keys.iter().find_map(|key| {
            files
                .iter()
                .find(|path| {
                    let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
                    name.contains(key)
                })
                .cloned()
        })
    };
    // Windows 上按精确文件名优先，避免选到粗体/细体等变体（如 segoeuib.ttf、msyhbd.ttc）。
    #[cfg(target_os = "windows")]
    let (latin, cjk, mono) = (
        pick(&["segoeui.ttf", "segoeui", "arial.ttf", "arial"]).or_else(|| files.first().cloned()),
        pick(&["msyh.ttc", "msyh", "deng.ttf", "simhei.ttf", "simsun.ttc"]),
        pick(&["consola.ttf", "consola", "cour.ttf"]),
    );
    #[cfg(not(target_os = "windows"))]
    let (latin, cjk, mono) = (
        pick(&["dejavusans", "notosans-", "liberationsans"]).or_else(|| files.first().cloned()),
        pick(&["cjk", "wqy", "droidsansfallback"]),
        pick(&["mono"]),
    );
    for (path, alias) in [(latin, "sans-serif"), (cjk, "sans-serif"), (mono, "monospace")] {
        let Some(path) = path else { continue };
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let Some(mut font) = valo::Font::from_bytes(bytes) else { continue };
        font.add_alias(alias);
        let id = collection.add(font);
        collection.add_fallback(id);
    }
    // Windows 主字体不含常用几何/箭头符号，补 Segoe UI Symbol 作 fallback；
    // 只进 fallback 链不注册 sans-serif 别名，避免影响正文拉丁字形。
    #[cfg(target_os = "windows")]
    if let Some(path) = pick(&["seguisym.ttf"]) {
        if let Ok(bytes) = std::fs::read(&path) {
            if let Some(font) = valo::Font::from_bytes(bytes) {
                let id = collection.add(font);
                collection.add_fallback(id);
            }
        }
    }
    collection
}

/// 系统字体扫描根目录。Windows 必须扫描 `%WINDIR%\Fonts`，
/// 否则沿用 Linux 路径会拿到空集合，导致整个界面无字可绘。
#[cfg(target_os = "windows")]
fn fontRoots() -> Vec<PathBuf> {
    let windir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let mut roots = vec![windir.join("Fonts")];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        roots.push(PathBuf::from(local).join("Microsoft").join("Windows").join("Fonts"));
    }
    roots
}

#[cfg(not(target_os = "windows"))]
fn fontRoots() -> Vec<PathBuf> {
    ["/usr/share/fonts", "/usr/local/share/fonts", "/usr/share/X11/fonts"]
        .into_iter()
        .map(PathBuf::from)
        .collect()
}

fn collectFontFiles(dir: &std::path::Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 4 || out.len() > 512 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collectFontFiles(&path, depth + 1, out);
        } else if let Some(ext) = path.extension().and_then(|ext| ext.to_str()) {
            let ext = ext.to_ascii_lowercase();
            if ext == "ttf" || ext == "otf" || ext == "ttc" {
                out.push(path);
            }
        }
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn default_collection_renders_latin_and_cjk() {
        let mut fonts = defaultFontCollection();
        assert!(!fonts.is_empty(), "Windows 上必须加载系统字体集合");
        let mut builder = ParagraphBuilder::new(&mut fonts);
        builder.add_text(
            "文件管理器 FileMgr 123",
            &ValoTextStyle {
                size: 14.0,
                families: vec!["sans-serif".to_string()],
                ..Default::default()
            },
        );
        let mut paragraph = builder.build();
        paragraph.layout(f32::MAX);
        assert!(paragraph.width() > 0.0);
        assert!(paragraph.caret_for_offset("文件管理器".len()).x > 0.0);
    }

    #[test]
    fn default_collection_covers_ui_symbols() {
        let fonts = defaultFontCollection();
        let covered = |ch: char| {
            (0..fonts.len() as u32).any(|i| fonts.get(valo::FontId(i)).covers(ch))
        };
        for ch in "▣⇩▤▧♪▶⌂★▭∧↻‹›⌕×⋯─❚■▰".chars() {
            assert!(covered(ch), "U+{:04X} {ch} 无字体覆盖", ch as u32);
        }
    }
}
