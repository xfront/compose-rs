//! 解码帧位图注册表：视频等控件把 RGBA 帧按 id 提交，desktop 渲染层每帧 drain
//! 增量并上传 GPU（valo `upload_image`），`DrawCmd::Image` 按 id 查纹理表绘制。
//!
//! 帧模型对齐参考 `image_cache`：每帧分配新 `image_id` 提交，旧 id 随后
//! [`dropImage`] 释放，避免显存无限增长。提交与释放只在主线程发生（解码线程
//! 把帧送进控制器 mailbox，主线程帧驱动回调里 submit），故存储用线程级容器。

use std::collections::HashMap;

use crate::runtime::extension;

/// 已解码的 RGBA 位图（每像素 4 字节，straight alpha）。
pub struct DecodedBitmap {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[derive(Default)]
struct ImageCache {
    next_id: u64,
    /// 待上传位图：同 id 重复提交时覆盖（渲染层尚未取走旧帧的场景）。
    pending_uploads: HashMap<u64, DecodedBitmap>,
    /// 待移除 id：仅当位图已被渲染层取走（可能已上传 GPU）时才有意义。
    pending_removals: Vec<u64>,
}

fn cache() -> std::rc::Rc<std::cell::RefCell<ImageCache>> {
    extension::<ImageCache>()
}

/// 分配一个新的位图 id（每帧新帧分配新 id，旧 id 随后 [`dropImage`] 释放）。
pub fn nextImageId() -> u64 {
    let handle = cache();
    let mut cache = handle.borrow_mut();
    let id = cache.next_id;
    cache.next_id = id.wrapping_add(1);
    id
}

/// 提交 RGBA 位图（渲染层在下一帧上传 GPU）。
pub fn submitDecoded(id: u64, rgba: Vec<u8>, width: u32, height: u32) {
    cache().borrow_mut().pending_uploads.insert(
        id,
        DecodedBitmap { rgba, width, height },
    );
}

/// 释放位图。若尚未被渲染层取走则直接抵消对应上传（不产生 GPU 工作）；
/// 已取走的则入移除队列，渲染层移除纹理句柄（valo Image 是 Arc，移除即释放显存）。
pub fn dropImage(id: u64) {
    let handle = cache();
    let mut cache = handle.borrow_mut();
    if cache.pending_uploads.remove(&id).is_none() {
        cache.pending_removals.push(id);
    }
}

/// 是否有待上传/待移除的位图增量（宿主据此跳过空帧渲染）。
pub fn pendingNonempty() -> bool {
    let handle = cache();
    let cache = handle.borrow();
    !cache.pending_uploads.is_empty() || !cache.pending_removals.is_empty()
}

/// 渲染层每帧取走增量：返回 (待上传位图, 待移除 id)。
pub fn takeChanges() -> (Vec<(u64, DecodedBitmap)>, Vec<u64>) {
    let handle = cache();
    let mut cache = handle.borrow_mut();
    let uploads: Vec<(u64, DecodedBitmap)> = cache.pending_uploads.drain().collect();
    let removals = std::mem::take(&mut cache.pending_removals);
    (uploads, removals)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn submit_then_take_yields_bitmap_once() {
        let id = nextImageId();
        submitDecoded(id, vec![1, 2, 3, 4], 1, 1);
        let (uploads, removals) = takeChanges();
        assert_eq!(uploads.len(), 1);
        assert_eq!(uploads[0].0, id);
        assert_eq!(uploads[0].1.rgba, vec![1, 2, 3, 4]);
        assert!(removals.is_empty());
        // 已取走后再 take 为空。
        let (uploads, _) = takeChanges();
        assert!(uploads.is_empty());
    }

    #[test]
    fn drop_before_upload_cancels_pending() {
        let id = nextImageId();
        submitDecoded(id, vec![0; 16], 2, 2);
        dropImage(id);
        let (uploads, removals) = takeChanges();
        assert!(uploads.is_empty(), "未上传的位图应被抵消");
        assert!(removals.is_empty(), "无需 GPU 释放");
    }

    #[test]
    fn drop_after_take_notifies_removal() {
        let id = nextImageId();
        submitDecoded(id, vec![0; 8], 1, 2);
        let _ = takeChanges();
        dropImage(id);
        let (uploads, removals) = takeChanges();
        assert!(uploads.is_empty());
        assert_eq!(removals, vec![id]);
    }
}
