//! Kotlin 风格副作用：`SideEffect` / `DisposableEffect` / `LaunchedEffect`。
//!
//! - `SideEffect`：组合成功应用后执行（每轮重组一次）。
//! - `DisposableEffect`：keys 变化或作用域销毁时执行清理。
//! - `LaunchedEffect`：keys 绑定的任务；keys 变化时旧任务被取消。
//!
//! effect 按 (窗口, 作用域, 调用点, 序号) 定位：同一调用点在每轮组合中拿到
//! 稳定的序号，因此 keys 不变时复用旧 effect，keys 变化时先销毁旧 effect。

use crate::runtime::{
    hash_keys, coroutines, with_rt, currentComposer, EffectEntry, EffectKind, RuntimeData, WindowId,
};

pub use crate::runtime::coroutines::{delayFrames, postToMain, sleep, TaskScope};
pub use crate::runtime::TaskId;

/// effect 槽位的定位键。
type SlotKey = (WindowId, u32, u64, usize);

/// 槽位占用结果。
enum SlotOutcome {
    /// 已存在同 keys 的 effect：复用，不重复执行副作用体。
    Reuse,
    /// 新建或替换：旧的（keys 变化时）需要在锁外销毁。
    Replace(Option<EffectKind>),
}

/// 占用当前调用点的下一个 effect 槽位。
fn claim_slot(keys: Option<u64>) -> (SlotOutcome, SlotKey) {
    let composer = currentComposer();
    let window = composer.window();
    let scope = composer.scope().unwrap_or(u32::MAX);
    let site = composer.callSite();
    let cursor_key = (window, scope, site);
    let (index, existing_keys) = with_rt(|rt| {
        let index = *rt.effect_cursors.entry(cursor_key).or_insert(0);
        rt.effect_cursors.insert(cursor_key, index + 1);
        let entry_key = (window, scope, site, index);
        rt.effect_visited.insert(entry_key);
        let existing_keys = rt.effects.get(&entry_key).map(|entry| entry.keys);
        (index, existing_keys)
    });
    let entry_key = (window, scope, site, index);
    match existing_keys {
        Some(existing) if existing == keys => (SlotOutcome::Reuse, entry_key),
        _ => {
            let old = with_rt(|rt| rt.effects.remove(&entry_key));
            (SlotOutcome::Replace(old.map(|entry| entry.kind)), entry_key)
        }
    }
}

/// 写入新的 effect 条目。
fn store_effect(entry_key: SlotKey, keys: Option<u64>, kind: EffectKind) {
    with_rt(|rt| {
        rt.effects
            .insert(entry_key, EffectEntry { keys, kind });
    });
}

/// 销毁 effect：清理回调执行 / 任务取消。
fn dispose_kind(kind: EffectKind) {
    match kind {
        EffectKind::Disposable(cleanup) => cleanup(),
        EffectKind::Launched(task) | EffectKind::LaunchedAsync(task) => {
            coroutines::cancelTask(task);
        }
    }
}

/// 组合成功应用后执行副作用（对齐 Kotlin 的 `SideEffect`）。
#[allow(non_snake_case)]
pub fn sideEffect(block: impl FnMut() + 'static) {
    with_rt(|rt| rt.side_effects.push(Box::new(block)));
}

/// 注册带清理回调的副作用：keys 变化或作用域销毁时执行清理。
///
/// 副作用体在注册时执行一次，返回的闭包作为清理回调被保存。
#[allow(non_snake_case)]
pub fn disposableEffect(keys: &[u64], effect: impl FnOnce() -> Box<dyn FnOnce()> + 'static) {
    let keys_hash = hash_keys(keys);
    let (outcome, entry_key) = claim_slot(Some(keys_hash));
    match outcome {
        SlotOutcome::Reuse => return,
        SlotOutcome::Replace(old) => {
            if let Some(kind) = old {
                dispose_kind(kind);
            }
        }
    }
    let cleanup = effect();
    store_effect(entry_key, Some(keys_hash), EffectKind::Disposable(cleanup));
}

/// 只注册清理回调（不执行副作用体）。
#[allow(non_snake_case)]
pub fn disposableEffectUnit(keys: &[u64], on_dispose: impl FnOnce() + 'static) {
    disposableEffect(keys, move || Box::new(on_dispose) as Box<dyn FnOnce()>)
}

/// 启动与 keys 绑定的任务：keys 变化时旧任务被取消，新任务重新启动。
///
/// 运行时是同步的，因此任务体在注册时立即执行一次；任务体可拿到自己的
/// `TaskId`，通过 `is_task_cancelled` 判断是否已被取消。
#[allow(non_snake_case)]
pub fn launchedEffect(keys: &[u64], block: impl FnOnce(TaskId) + 'static) -> TaskId {
    let keys_hash = hash_keys(keys);
    let (outcome, entry_key) = claim_slot(Some(keys_hash));
    match outcome {
        SlotOutcome::Reuse => {
            return with_rt(|rt| {
                rt.effects
                    .get(&entry_key)
                    .and_then(|entry| match &entry.kind {
                        EffectKind::Launched(task) => Some(*task),
                        _ => None,
                    })
                    .unwrap_or(TaskId(u32::MAX))
            });
        }
        SlotOutcome::Replace(old) => {
            if let Some(kind) = old {
                dispose_kind(kind);
            }
        }
    }
    let task = with_rt(|rt| {
        let id = rt.next_task;
        rt.next_task = rt.next_task.wrapping_add(1);
        rt.tasks.insert(id, false);
        TaskId(id)
    });
    block(task);
    store_effect(entry_key, Some(keys_hash), EffectKind::Launched(task));
    task
}

/// 任务是否已被取消。
pub fn isTaskCancelled(task: TaskId) -> bool {
    coroutines::isTaskCancelled(task)
}

/// 取消任务。
pub fn cancelTask(task: TaskId) {
    coroutines::cancelTask(task);
}

/// 组合绑定的异步任务：keys 不变时复用；变化 / 离开组合 / 窗口销毁时取消旧 Future。
///
/// 对齐 compose-rs `LaunchedEffect(scope) { ... }`：`block` 是 Future 工厂，
/// 只在启动或 key 变化时调用。Future 由主线程 [`drainTasks`](crate::runtime::coroutines::drainTasks) 逐帧 poll。
#[allow(non_snake_case)]
pub fn LaunchedEffect<F>(
    keys: &[u64],
    block: impl FnOnce(TaskScope) -> F,
) -> TaskId
where
    F: std::future::Future<Output = ()> + 'static,
{
    let keys_hash = hash_keys(keys);
    let (outcome, entry_key) = claim_slot(Some(keys_hash));
    match outcome {
        SlotOutcome::Reuse => {
            return with_rt(|rt| {
                match rt.effects.get(&entry_key).map(|entry| &entry.kind) {
                    Some(EffectKind::LaunchedAsync(task)) => *task,
                    _ => TaskId(u32::MAX),
                }
            });
        }
        SlotOutcome::Replace(old) => {
            if let Some(kind) = old {
                dispose_kind(kind);
            }
        }
    }
    let scope = TaskScope::current();
    let task = coroutines::spawnTask(block(scope), Some(scope));
    store_effect(entry_key, Some(keys_hash), EffectKind::LaunchedAsync(task));
    task
}

/// 一轮组合开始：清空该窗口的 effect 游标与访问记录。
pub(crate) fn begin_pass(window: WindowId) {
    with_rt(|rt| {
        rt.effect_cursors.retain(|&(w, ..), _| w != window);
        rt.effect_visited.retain(|&(w, ..)| w != window);
        rt.skipped_groups.retain(|&(w, ..)| w != window);
    });
}

/// 判断 effect 所属的调用链上是否有被跳过的 restart group（沿 `childScope` 父链回溯）。
///
/// 被跳过的组本轮不重新登记 effect，但组内（含 `childScope` 派生的子作用域）的 effect 仍存活。
fn in_skipped_group(rt: &RuntimeData, window: WindowId, scope: u32, site: u64) -> bool {
    let mut current = Some((scope, site));
    // 父链理论上无环，此处仍加上限兜底，避免异常映射导致死循环。
    for _ in 0..32 {
        let Some((scope, site)) = current else { return false };
        if rt.skipped_groups.contains(&(window, scope, site)) {
            return true;
        }
        current = rt.scope_owners.get(&(window, scope, site)).copied();
    }
    false
}

/// 一轮组合结束：销毁本轮未再访问的 effect（对应 Compose 的 effect 离开组合）。
///
/// 被跳过的 restart group（未重跑）里的 effect 仍然存活。
pub(crate) fn end_pass(window: WindowId) {
    let stale: Vec<SlotKey> = with_rt(|rt| {
        rt.effect_cursors.retain(|&(w, ..), _| w != window);
        rt.effects
            .keys()
            .filter(|(w, ..)| *w == window)
            .filter(|key| !rt.effect_visited.contains(*key))
            .filter(|key| {
                let (w, scope, site, _) = **key;
                !in_skipped_group(rt, w, scope, site)
            })
            .copied()
            .collect()
    });
    for key in stale {
        let entry = with_rt(|rt| rt.effects.remove(&key));
        if let Some(entry) = entry {
            dispose_kind(entry.kind);
        }
    }
}

/// 窗口销毁：清理该窗口的全部 effect。
pub(crate) fn dispose_window(window: WindowId) {
    coroutines::dispose_tasks_for_window(window);
    with_rt(|rt| {
        rt.effect_visited.retain(|&(w, ..)| w != window);
        rt.effect_cursors.retain(|&(w, ..), _| w != window);
        rt.scope_owners.retain(|&(w, ..), _| w != window);
    });
    end_pass(window);
}

/// 组合结束后执行本轮登记的 `SideEffect`。
pub(crate) fn drain_side_effects() {
    let effects = with_rt(|rt| std::mem::take(&mut rt.side_effects));
    for mut effect in effects {
        effect();
    }
}
