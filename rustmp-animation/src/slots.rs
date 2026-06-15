//! 组合槽位隔离：让「同一调用点上数量可变的子项」各自拥有独立的 remember / effect 空间。
//!
//! Kotlin 的每个 composable 组都自带独立的 gap buffer，因此列表项之间不会互相挤占槽位。
//! 本工程的 `#[composable]` 在**有返回值**时不会新建 restart group（见 `rustmp-macros`），
//! 于是动画层的条目（`AnimatedContent` 的多条目、`AnimatedVisibility` 的子句柄……）都与宿主
//! 共用一维扁平槽位：条目数量一变，后续注册点的下标就漂移，轻则缓存失效重建，重则还在使用
//! 的 `DisposableEffect` 被当成「离开组合」提前执行。
//!
//! 这里用 [`rustmp_runtime::runtime::Composer::childScope`] 显式派生作用域，恢复 Kotlin 的
//! 组隔离语义：`key` 由条目自身的稳定标识（过渡 token / contentKey）混合而来，因此同一个
//! 条目跨重组落在同一个槽位空间，不同条目互不干扰。

use rustmp_runtime::runtime::{currentComposer, enterComposer};

/// 把一组 key 混合成单个稳定标识（FNV-1a，避免与 0 撞车）。
pub(crate) fn mixKeys(keys: &[u64]) -> u64 {
    let mut value: u64 = 0xcbf2_9ce4_8422_2325;
    for key in keys {
        value ^= key;
        value = value.wrapping_mul(0x0000_0100_0000_01b3);
    }
    if value == 0 {
        1
    } else {
        value
    }
}

/// 在 `key` 派生的独立槽位作用域内执行 `body`，返回其结果。
///
/// 作用域内登记的所有 `remember` / `DisposableEffect` 都以该 key 为身份，不受外层条目
/// 数量变化影响；`body` 离开组合后未再登记时，其 effect 会在本轮组合结束时被清理。
pub(crate) fn inSlotScope<T>(key: u64, body: impl FnOnce() -> T) -> T {
    let composer = currentComposer();
    let child = composer.childScope(key, composer.sourceInfo(), composer.changed());
    let _guard = enterComposer(child);
    body()
}
