//! 跨平台文本测量上下文：对齐 compose-rs `render::kernel::init_text_context`。
//! 字体扫描在桌面/移动由平台文件系统提供；组合层统一消费 runtime TextMetrics。

use std::cell::RefCell;
use std::rc::Rc;

use rustmp_runtime::prelude::{provideTextMeasurer, TextMetrics};
use valo::{FontCollection, ParagraphBuilder, TextStyle as ValoTextStyle};

/// 初始化文本测量器；所有平台后端在组合前调用一次。
pub fn initTextContext() {
    let fonts = Rc::new(RefCell::new(defaultFontCollection()));
    provideTextMeasurer(Rc::new(move |text: &str, size: f32| {
        if text.is_empty() {
            return TextMetrics::default();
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
        TextMetrics { width: paragraph.width(), offsets }
    }));
}

/// 桌面默认字体集合：扫描系统字体目录，按拉丁 / CJK / 等宽各取一个。
pub fn defaultFontCollection() -> FontCollection {
    let mut collection = FontCollection::default();
    let roots = ["/usr/share/fonts", "/usr/local/share/fonts", "/usr/share/X11/fonts"];
    let mut files = Vec::new();
    for root in roots {
        collectFontFiles(std::path::Path::new(root), 0, &mut files);
    }
    if files.is_empty() {
        return collection;
    }

    let pick = |predicate: &dyn Fn(&str) -> bool| -> Option<std::path::PathBuf> {
        files
            .iter()
            .find(|path| {
                let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
                predicate(&name)
            })
            .cloned()
    };
    let latin = pick(&|name| name.contains("dejavusans") || name.contains("notosans-") || name.contains("liberationsans"))
        .or_else(|| files.first().cloned());
    let cjk = pick(&|name| name.contains("cjk") || name.contains("wqy") || name.contains("droidsansfallback"));
    let mono = pick(&|name| name.contains("mono"));
    for (path, alias) in [(latin, "sans-serif"), (cjk, "sans-serif"), (mono, "monospace")] {
        let Some(path) = path else { continue };
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let Some(mut font) = valo::Font::from_bytes(bytes) else { continue };
        font.add_alias(alias);
        let id = collection.add(font);
        collection.add_fallback(id);
    }
    collection
}

fn collectFontFiles(dir: &std::path::Path, depth: usize, out: &mut Vec<std::path::PathBuf>) {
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
