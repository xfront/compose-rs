//! Kotlin 风格的可观察状态：`mutableStateOf` / `get` / `set` / `update`。
//!
//! 状态值存放在 thread_local runtime；读取时把当前 restart group 登记为读者，
//! 写入时只标脏读到它的组（并沿父链向上传播）。

use crate::runtime::{
    bump_state_version, current_group_id, derived::record_read, invalidate_group_tree, with_rt,
    MutableState,
};

/// 创建可观察状态（对齐 Compose 的 `mutableStateOf`）。
pub fn mutableStateOf<T: 'static>(value: T) -> MutableState<T> {
    with_rt(|rt| {
        let raw = rt.next_state;
        rt.next_state = rt.next_state.wrapping_add(1);
        rt.states.push(Box::new(value));
        MutableState::from_raw(raw)
    })
}

/// 读取状态值并登记依赖。
pub(crate) fn read_state<T: Clone + 'static>(raw: u32) -> T {
    let value = with_rt(|rt| {
        rt.states
            .get(raw as usize)
            .and_then(|slot| slot.downcast_ref::<T>())
            .expect("state id out of range or wrong type")
            .clone()
    });
    record_read(raw);
    if let Some(group) = current_group_id() {
        with_rt(|rt| {
            rt.state_readers.entry(raw).or_default().insert(group);
            for capture in &mut rt.group_captures {
                capture.reads.push(raw);
            }
        });
    }
    value
}

/// 读取状态值但不登记依赖。
pub(crate) fn read_state_unregistered<T: Clone + 'static>(raw: u32) -> T {
    with_rt(|rt| {
        rt.states
            .get(raw as usize)
            .and_then(|slot| slot.downcast_ref::<T>())
            .expect("state id out of range or wrong type")
            .clone()
    })
}

/// 写入状态值并精确标脏读者。
pub(crate) fn write_state<T: Clone + 'static>(raw: u32, value: T) {
    with_rt(|rt| {
        if let Some(slot) = rt.states.get_mut(raw as usize) {
            *slot = Box::new(value);
        }
        let readers = rt.state_readers.get(&raw).cloned().unwrap_or_default();
        for reader in readers {
            invalidate_group_tree(rt, reader);
        }
    });
    bump_state_version(raw);
}

/// 写入但不标脏读者（对齐 `rememberUpdatedState` 在组合期的写法）。
pub(crate) fn write_state_unregistered<T: Clone + 'static>(raw: u32, value: T) {
    with_rt(|rt| {
        if let Some(slot) = rt.states.get_mut(raw as usize) {
            *slot = Box::new(value);
        }
    });
    bump_state_version(raw);
}

impl<T: Clone + 'static> MutableState<T> {
    /// 读取当前值（登记组合依赖）。
    pub fn get(&self) -> T {
        read_state(self.raw)
    }

    /// 读取当前值但不登记依赖（对齐 Compose 的 `peek`）。
    pub fn peek(&self) -> T {
        read_state_unregistered(self.raw)
    }

    /// 写入新值并标脏读者。
    pub fn set(&self, value: T) {
        write_state(self.raw, value);
    }

    /// 基于当前值更新（不登记读依赖，避免自触发）。
    pub fn update(&self, update: impl FnOnce(&mut T)) {
        let mut current = read_state_unregistered(self.raw);
        update(&mut current);
        write_state(self.raw, current);
    }
}

impl<T: Clone + PartialEq + 'static> MutableState<T> {
    /// 值未变则不写、不标脏读者（对齐 Compose `structuralEqualityPolicy`）。
    ///
    /// 组合期回填测量值 / 几何快照必须走这里：无条件 `set` 会标脏组合期读者，
    /// 形成「重组 → 写状态 → 再重组」的自持帧循环（空闲时 CPU 与内存持续上涨）。
    pub fn setIfChanged(&self, value: T) {
        if self.peek() != value {
            self.set(value);
        }
    }
}
