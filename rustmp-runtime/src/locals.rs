//! Kotlin 风格的 CompositionLocal：局部值提供与读取。
//!
//! - `composition_local_of`：可被 `CompositionLocalProvider` 局部覆盖的动态 local。
//! - `static_composition_local_of`：静态 local，读取不登记依赖。
//! - `current_local`：在组合上下文中读取当前值（对应 `LocalContext.current`）。

use crate::runtime::{alloc_local, CompositionLocal, currentComposer};

/// 创建可被局部覆盖的 CompositionLocal（对齐 Kotlin 的 `compositionLocalOf`）。
pub fn compositionLocalOf<T: Clone + 'static>(default: T) -> CompositionLocal<T> {
    alloc_local(default, false)
}

/// 创建静态 CompositionLocal（对齐 Kotlin 的 `staticcompositionLocalOf`）。
pub fn staticCompositionLocalOf<T: Clone + 'static>(default: T) -> CompositionLocal<T> {
    alloc_local(default, true)
}

/// 读取当前组合上下文中的 CompositionLocal 值（对齐 `LocalContext.current`）。
pub fn currentLocal<T: Clone + 'static>(local: CompositionLocal<T>) -> T {
    currentComposer().current(local)
}

/// 为子组合提供 CompositionLocal 值：内容闭包内读取到新值。
#[cfg(feature = "macros")]
#[allow(non_snake_case)]
#[crate::composable]
pub fn CompositionLocalProvider<T: Clone + PartialEq + 'static>(
    local: CompositionLocal<T>,
    value: T,
    content: impl FnOnce(),
) {
    composer.provide(local, value, content);
}
