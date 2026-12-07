//! 应用级全局对象 — 对应 Jetpack Compose 中随应用进程存活的 `Application`。
//!
//! [`Application<T>`] 是一个可克隆的共享句柄：所有克隆指向同一份 `T`，可在组合内、
//! 点击回调、协程与平台事件之间传递。需要触发重组的字段请直接放 [`crate::runtime::MutableState`]，
//! 读取它仍会注册依赖、写入仍会定向失效；普通字段则按 Rust 常规可变性读写。
//!
//! 推荐在 `App` 实例里持有一份，在 `content()` 最外层用 [`LocalApplication::provides`] 下发，
//! 子树通过 [`LocalApplication::current`] 读取。组合外也可显式 `set_global` / `global`。

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::rc::Rc;

use crate::runtime::CompositionLocal;

thread_local! {
    /// 显式注册的全局 Application（按 `T` 的 TypeId 隔离，UI 单线程）。
    static GLOBAL_APPLICATIONS: RefCell<HashMap<TypeId, Box<dyn Any>>> =
        RefCell::new(HashMap::new());
}

/// 应用级全局对象句柄；`Clone` 只复制句柄，不复制数据。
pub struct Application<T: 'static> {
    inner: Rc<RefCell<T>>,
}

impl<T: 'static> Clone for Application<T> {
    fn clone(&self) -> Self {
        Self {
            inner: Rc::clone(&self.inner),
        }
    }
}

impl<T: Default + 'static> Default for Application<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T: 'static> Application<T> {
    /// 创建一份全局数据；之后克隆出的句柄都指向它。
    pub fn new(value: T) -> Self {
        Self {
            inner: Rc::new(RefCell::new(value)),
        }
    }

    /// 借用全局数据（不要在同一句柄的 `with` 内再次 `with_mut`）。
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        let value = self.inner.borrow();
        f(&value)
    }

    /// 可变借用全局数据。
    pub fn with_mut<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let mut value = self.inner.borrow_mut();
        f(&mut value)
    }

    /// 注册为当前线程的全局实例（同名类型重复注册会覆盖）。
    pub fn set_global(app: Self) {
        GLOBAL_APPLICATIONS.with(|apps| {
            apps.borrow_mut().insert(TypeId::of::<T>(), Box::new(app));
        });
    }

    /// 取已注册的全局实例；未注册返回 `None`。
    pub fn try_global() -> Option<Self> {
        GLOBAL_APPLICATIONS.with(|apps| {
            apps.borrow()
                .get(&TypeId::of::<T>())
                .and_then(|v| v.downcast_ref::<Application<T>>())
                .cloned()
        })
    }

    /// 取全局实例；未注册时用 `Default` 创建并注册。
    pub fn global() -> Self
    where
        T: Default,
    {
        Self::try_global().unwrap_or_else(|| {
            let app = Self::default();
            Self::set_global(app.clone());
            app
        })
    }

    /// 移除全局实例（测试隔离 / 重建应用时使用）。
    pub fn clear_global() {
        GLOBAL_APPLICATIONS.with(|apps| {
            apps.borrow_mut().remove(&TypeId::of::<T>());
        });
    }
}

impl<T: Clone + 'static> Application<T> {
    /// 复制当前值（要求 `T: Clone`）。
    pub fn get(&self) -> T {
        self.with(|v| v.clone())
    }

    /// 整体替换当前值。
    pub fn set(&self, value: T) {
        self.with_mut(|v| *v = value);
    }
}

/// `LocalApplication<T>` — 用 `CompositionLocal` 在组合树中下发应用对象。
///
/// 身份按 `Application<T>` 的 `TypeId`，因此不同 `T` 互不干扰；未 `provides` 时
/// [`Self::current`] 会回退到 [`Application::try_global`]。
pub struct LocalApplication<T: 'static> {
    _marker: PhantomData<fn() -> T>,
}

impl<T: 'static> LocalApplication<T> {
    fn local() -> CompositionLocal<Application<T>> {
        CompositionLocal::new()
    }

    /// 在 `content` 作用域内提供应用对象（对齐 `CompositionLocalProvider`）。
    pub fn provides(app: Application<T>, content: impl Fn() + 'static) {
        Self::local().provides(app, content);
    }

    /// 读取当前应用对象；作用域未覆盖且未注册全局实例时 panic。
    pub fn current() -> Application<T> {
        Self::try_current().unwrap_or_else(|| {
            panic!(
                "Application<{}> not provided: call LocalApplication::provides or Application::set_global",
                std::any::type_name::<T>()
            )
        })
    }

    /// 沿作用域祖先链查找，找不到时回退到全局注册实例。
    pub fn try_current() -> Option<Application<T>> {
        Self::local()
            .try_current()
            .or_else(Application::<T>::try_global)
    }
}
