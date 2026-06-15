//! 运行时扩展槽：上层 crate 把进程级状态挂到运行时，替代各自声明 thread_local。
//!
//! 对齐参考 `compose::runtime::extension`：视频解码后端注册表 / 偏好这类
//! 「进程级状态、非 UI 状态」没有可归属的组合节点，宿主在启动期（无组合上下文）
//! 读写、单测在无 runtime 环境直接查询。集中挂在扩展槽后，上层 crate 不再自带
//! thread_local 或全局静态变量，与「除组合函数外不要全局函数与 thread_local」约定一致。

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// 运行时扩展表类型：条目本身是 `Rc<RefCell<dyn Any>>` 句柄，读取时先从
/// `RuntimeData` 借出句柄再释放运行时借用，避免初始化器再次访问运行时造成重入。
pub(crate) type ExtensionSlots = HashMap<TypeId, Rc<RefCell<Box<dyn Any>>>>;

/// 取运行时上的类型化扩展状态（惰性创建，返回的句柄可在运行时借用外使用）。
pub fn extension<T: Default + 'static>() -> Rc<RefCell<T>> {
    extension_with(T::default)
}

/// 在已借到 `RuntimeData` 的上下文中取扩展槽，避免嵌套 `with_rt` 造成 RefCell 重入。
pub(crate) fn extension_in<T: Default + 'static>(
    rt: &mut crate::runtime::RuntimeData,
) -> Rc<RefCell<T>> {
    let type_id = TypeId::of::<T>();
    let existing = rt.extensions.get(&type_id).cloned().and_then(|slot| {
        let slot = slot.borrow();
        slot.downcast_ref::<Rc<RefCell<T>>>().cloned()
    });
    if let Some(handle) = existing {
        return handle;
    }
    let handle = Rc::new(RefCell::new(T::default()));
    let slot = rt
        .extensions
        .entry(type_id)
        .or_insert_with(|| Rc::new(RefCell::new(Box::new(()))));
    let mut slot = slot.borrow_mut();
    if let Some(existing) = slot.downcast_ref::<Rc<RefCell<T>>>() {
        existing.clone()
    } else {
        *slot = Box::new(handle.clone());
        handle
    }
}

/// 同 [`extension`]，但用自定义初始化器。
pub fn extension_with<T: 'static>(init: fn() -> T) -> Rc<RefCell<T>> {
    let type_id = TypeId::of::<T>();
    let existing = crate::runtime::with_rt(|rt| {
        rt.extensions.get(&type_id).cloned()
    })
    .and_then(|slot| {
        let slot = slot.borrow();
        slot.downcast_ref::<Rc<RefCell<T>>>().cloned()
    });
    if let Some(handle) = existing {
        return handle;
    }
    let handle = Rc::new(RefCell::new(init()));
    crate::runtime::with_rt(|rt| {
        let slot = rt
            .extensions
            .entry(type_id)
            .or_insert_with(|| Rc::new(RefCell::new(Box::new(()))));
        let mut slot = slot.borrow_mut();
        if let Some(existing) = slot.downcast_ref::<Rc<RefCell<T>>>() {
            existing.clone()
        } else {
            *slot = Box::new(handle.clone());
            handle
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Default)]
    struct Probe {
        value: u32,
    }

    #[test]
    fn extension_roundtrip_and_take() {
        let cell = extension::<Probe>();
        assert_eq!(cell.borrow().value, 0);
        *cell.borrow_mut() = Probe { value: 42 };
        let taken = std::mem::take(&mut *cell.borrow_mut());
        assert_eq!(taken.value, 42);
        assert_eq!(cell.borrow().value, 0);
        assert!(Rc::ptr_eq(&cell, &extension::<Probe>()), "同一类型应复用同一槽位");
    }

    #[test]
    fn extension_yields_shared_handle() {
        let handle = extension::<Vec<u32>>();
        handle.borrow_mut().push(1);
        extension::<Vec<u32>>().borrow_mut().push(2);
        assert_eq!(*handle.borrow(), vec![1, 2]);
    }
}
