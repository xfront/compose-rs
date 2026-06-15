// 对外 API 采用 Java 命名：类型 UpperCamelCase，方法/函数/字段 lowerCamelCase，常量 UPPER_SNAKE_CASE。
#![allow(non_snake_case)]

extern crate self as rustmp_runtime;

pub mod runtime;
pub mod composition;
pub mod effects;
pub mod locals;
mod state;

#[cfg(feature = "macros")]
pub use rustmp_macros::{
    composable, rustmp_call, rustmp_call_default, stable, Compose, ComposeWith, Stable,
};

#[cfg(feature = "macros")]
pub mod entry {
    use crate::composable;

    /// 组合根入口：把内容闭包挂到当前 Composer 下。
    #[composable]
    pub fn Root(content: impl FnOnce()) {
        content();
    }
}

pub mod prelude {
    #[cfg(feature = "macros")]
    pub use rustmp_macros::{
        composable, rustmp_call, rustmp_call_default, stable, Compose, ComposeWith, Stable,
    };
    pub use crate::composition::{Composition, Recomposer};
    pub use crate::effects::{
        cancelTask, delayFrames, disposableEffect, disposableEffectUnit, isTaskCancelled,
        launchedEffect, postToMain, sleep, sideEffect, LaunchedEffect, TaskId, TaskScope,
    };
    pub use crate::locals::{compositionLocalOf, currentLocal, staticCompositionLocalOf};
    #[cfg(feature = "macros")]
    pub use crate::locals::CompositionLocalProvider;
    pub use crate::runtime::{
        callSiteHash, currentComposer, currentLocale, enterComposer, localeState, nextLocale,
        remember, restartGroupShouldExecute, setLocale, Changed, Color, ComposeContext, Composer,
        CompositionLocal, DrawCmd, DrawTransform, Locale, MutableState, NodeId, Stable, WindowId,
        rememberWithKeys, beginInteractionWindow, containsHit, dispatchHover, dispatchInteractionKey,
        dispatchPointer, dispatchWheel, hasPointerCapture, hitInteraction, registerInteractionHit,
        registerInteractionKey, HitRegion, InteractionKey, KeyHandler, PointerInputEvent,
        PointerPhase, PointerRegion, WheelRegion,
    };
    pub use crate::runtime::clipboard_bridge::{
        clearCopy, offerCopy, providePaste, takeCopy, takePaste,
    };
    pub use crate::runtime::text_metrics::{
        measureText, provideTextMeasurer, resetTextMeasurer, MeasureTextFn, TextMetrics,
    };
    pub use crate::runtime::coroutines::{
        delay, drainMainTasks, drainTasks, postMainFromThread, rememberCoroutineScope,
        setMainWakeHook, spawn, spawnBlocking, spawnBlockingCancellable, spawnTask,
        takeTaskWakeDelay, taskFrame, wakeMain, CancelToken, CoroutineContext, CoroutineScope,
        Deferred, Job,
    };
    pub use crate::state::mutableStateOf;
    pub use crate::runtime::applier::{Applier, NodeTree, TreeApplier};
    pub use crate::runtime::extensions::{extension, extension_with};
    pub use crate::runtime::image_cache::{dropImage, nextImageId, submitDecoded, takeChanges, DecodedBitmap};
    pub use crate::runtime::collections::{
        mutableStateListFrom, mutableStateListOf, mutableStateMapOf, SnapshotStateList,
        SnapshotStateMap,
    };
    pub use crate::runtime::derived::{
        derivedStateOf, rememberUpdatedState, DerivedState, SnapshotMutationPolicy, State,
        UpdatedState,
    };
    pub use crate::runtime::produce_state::{produceState, ProduceStateScope};
    pub use crate::runtime::slot_table::SlotTable;
    pub use crate::runtime::snapshots::{
        currentSnapshotId, mutableSnapshotStateOf, observe, registerApplyObserver, takeMutableSnapshot,
        takeSnapshot, withoutReadObservation, MutableSnapshot, ObserverHandle, Snapshot,
        SnapshotGuard, SnapshotId, SnapshotState,
    };
    #[cfg(feature = "macros")]
    pub use crate::runtime::keys::{keyedSite, Key};
    #[cfg(feature = "macros")]
    pub use crate::entry::Root;
}
