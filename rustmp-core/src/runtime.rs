//! 宏层运行时 ABI：Composer / Changed / 调用点身份 / restart group。
//!
//! 从一开始就是多窗口架构：一个 `ComposeContext` 可被多个窗口共享，
//! 每个窗口拥有独立的 scope 分配、参数快照与 restart group 状态。
//! 不使用全局或 thread_local 状态；`Composer` 只是对上下文的借用句柄。

use std::any::Any;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// 组合调用的参数变化位掩码。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changed(pub u32);

impl Changed {
    pub const NONE: Self = Changed(0);
    pub const UNKNOWN: Self = Changed(u32::MAX);

    pub fn of<T>(_args: T) -> Self {
        Self::UNKNOWN
    }

    pub fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    pub fn bits(self) -> u32 {
        self.0
    }

    pub fn is_changed(self) -> bool {
        self.0 != 0
    }
}

/// 窗口 / 组合根身份。多窗口共享同一个 ComposeContext。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RestartGroupId {
    window: WindowId,
    scope: u32,
    key: u64,
}

impl RestartGroupId {
    pub fn window(&self) -> WindowId {
        self.window
    }

    pub fn scope(&self) -> u32 {
        self.scope
    }

    pub fn key(&self) -> u64 {
        self.key
    }
}

#[derive(Clone, Copy, Default)]
struct GroupState {
    executed: bool,
    invalid: bool,
}

#[derive(Default)]
struct WindowState {
    next_scope: u32,
    arg_snapshots: HashMap<(u32, u64, usize), Box<dyn Any>>,
    restart_groups: HashMap<RestartGroupId, GroupState>,
}

/// 宏层所需的全部可变状态；由调用方显式持有和传递。
#[derive(Default)]
pub struct ComposeContext {
    windows: HashMap<WindowId, WindowState>,
    next_window: u32,
}

impl ComposeContext {
    pub fn new() -> Self {
        Self::default()
    }

    /// 创建一个新窗口；每个窗口是独立的组合根与状态域。
    pub fn create_window(&mut self) -> WindowId {
        let id = WindowId(self.next_window);
        self.next_window = self.next_window.wrapping_add(1);
        self.windows.insert(id, WindowState::default());
        id
    }

    /// 销毁窗口并回收其参数快照与 restart group 状态。
    pub fn destroy_window(&mut self, window: WindowId) -> bool {
        self.windows.remove(&window).is_some()
    }

    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    /// 为指定窗口创建根 Composer；窗口不存在时返回 None。
    pub fn root_composer(&mut self, window: WindowId) -> Option<Composer<'_>> {
        let state = self.windows.get_mut(&window)?;
        let scope = state.next_scope;
        state.next_scope = state.next_scope.wrapping_add(1);
        Some(Composer {
            ctx: self,
            window,
            scope: Some(scope),
            site: 0,
            changed: Changed::UNKNOWN,
        })
    }
}

/// 一次组合调用的句柄：借用 `ComposeContext`，携带窗口、作用域、调用点与 changed 位。
pub struct Composer<'a> {
    ctx: &'a mut ComposeContext,
    window: WindowId,
    scope: Option<u32>,
    site: u64,
    changed: Changed,
}

impl<'a> Composer<'a> {
    pub fn changed(&self) -> Changed {
        self.changed
    }

    pub fn window(&self) -> WindowId {
        self.window
    }

    pub fn scope(&self) -> Option<u32> {
        self.scope
    }

    pub fn call_site(&self) -> u64 {
        self.site
    }

    /// 为子调用派生 Composer；只借用当前句柄，不移动它。
    pub fn child(&mut self, site: u64, changed: Changed) -> Composer<'_> {
        Composer {
            ctx: &mut *self.ctx,
            window: self.window,
            scope: self.scope,
            site,
            changed,
        }
    }

    /// 字面量参数按值比较：同窗口同作用域同调用点同值返回 false。
    pub fn compose_changed_bit<T: Clone + PartialEq + 'static>(
        &mut self,
        arg: &T,
        site: u64,
        index: usize,
    ) -> bool {
        let scope = self.scope.unwrap_or(u32::MAX);
        let window = self.window;
        let state = self
            .ctx
            .windows
            .get_mut(&window)
            .expect("composer window must exist");
        let key = (scope, site, index);
        let unchanged = state
            .arg_snapshots
            .get(&key)
            .and_then(|snapshot| snapshot.downcast_ref::<T>())
            .map(|previous| previous == arg)
            .unwrap_or(false);
        if unchanged {
            return false;
        }
        state.arg_snapshots.insert(key, Box::new(arg.clone()));
        true
    }

    /// 进入 restart group；组合外调用（scope 为 None）不启用跳过。
    pub fn start_restart_group(&mut self, site: u64, changed: Changed) -> RestartGroupGuard {
        let Some(scope) = self.scope else {
            return RestartGroupGuard {
                id: None,
                execute: true,
            };
        };
        let id = RestartGroupId {
            window: self.window,
            scope,
            key: site,
        };
        let state = self
            .ctx
            .windows
            .get_mut(&self.window)
            .expect("composer window must exist");
        let execute = match state.restart_groups.get_mut(&id) {
            Some(group) if changed == Changed::NONE && !group.invalid => {
                group.invalid = false;
                false
            }
            Some(group) => {
                group.invalid = false;
                group.executed = true;
                true
            }
            None => {
                state.restart_groups.insert(
                    id,
                    GroupState {
                        executed: true,
                        invalid: false,
                    },
                );
                true
            }
        };
        RestartGroupGuard {
            id: Some(id),
            execute,
        }
    }

    /// 标脏当前窗口 / 作用域下的指定 restart group。
    pub fn invalidate_group(&mut self, site: u64) -> bool {
        let Some(scope) = self.scope else {
            return false;
        };
        let id = RestartGroupId {
            window: self.window,
            scope,
            key: site,
        };
        let state = self
            .ctx
            .windows
            .get_mut(&self.window)
            .expect("composer window must exist");
        match state.restart_groups.get_mut(&id) {
            Some(group) => {
                group.invalid = true;
                true
            }
            None => false,
        }
    }

    /// 读取当前窗口 / 作用域下的 restart group 状态：(是否执行过, 是否失效)。
    pub fn restart_group_state(&self, site: u64) -> Option<(bool, bool)> {
        let scope = self.scope?;
        let id = RestartGroupId {
            window: self.window,
            scope,
            key: site,
        };
        self.ctx
            .windows
            .get(&self.window)?
            .restart_groups
            .get(&id)
            .map(|group| (group.executed, group.invalid))
    }
}

/// 把宏展开点的 `file!/line!/column!` 折叠为稳定的调用点身份。
#[doc(hidden)]
pub fn call_site_hash(site: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    site.hash(&mut hasher);
    hasher.finish()
}

/// Restart group Guard：只保存判定结果，不持有运行时状态。
pub struct RestartGroupGuard {
    id: Option<RestartGroupId>,
    execute: bool,
}

impl RestartGroupGuard {
    pub fn id(&self) -> Option<RestartGroupId> {
        self.id
    }
}

/// 宏生成代码用：本组本次是否应执行函数体。
#[doc(hidden)]
pub fn restart_group_should_execute(guard: &RestartGroupGuard) -> bool {
    guard.execute
}
