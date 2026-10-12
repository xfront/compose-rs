//! story 的多平台入口：Android/iOS/OHOS 通过 C ABI 获取 AppRoot，
//! Web/wasm 通过 wasm-bindgen 创建并驱动同一个 PlatformHost。

#[cfg(target_arch = "wasm32")]
use rustmp::animation::driver::animationFrame;
use rustmp::platform::{
    initTextContext, setIosAppFactory, setOhosAppFactory, AppRoot, PlatformContext, PlatformHost,
};
#[cfg(target_arch = "wasm32")]
use rustmp::platform::WebBridge;
use rustmp::runtime::prelude::MutableState;

use crate::story_app::createAppRoot;

fn storyAppFactory() -> Box<dyn AppRoot> {
    Box::new(createAppRoot())
}

/// 可跨平台读取的最小运行统计。
#[derive(Clone, Copy)]
pub struct StoryStats {
    pub page: MutableState<usize>,
    pub actionCount: MutableState<u32>,
}

/// 把一个完整 story 内容树挂接到单 Surface 宿主。
pub fn attachStory(host: &mut PlatformHost) -> StoryStats {
    initTextContext();
    let root = createAppRoot();
    let stats = StoryStats {
        page: root.app.env.page,
        actionCount: root.app.env.actionCount,
    };
    let contentRoot = root.clone();
    host.setContent(move || contentRoot.content());
    PlatformContext::current().resize(1080.0, 760.0);
    stats
}

/// C ABI 不透明句柄；原生侧只保存指针，组合内容完全在 Rust 侧运行。
pub struct StoryAppRootHandle {
    root: Box<dyn AppRoot>,
}

/// Android JNI / NativeActivity 侧通过 dlsym 获取应用根工厂。
#[unsafe(no_mangle)]
pub extern "C" fn rustmp_create_story_app_root() -> *mut std::ffi::c_void {
    let handle = Box::new(StoryAppRootHandle { root: storyAppFactory() });
    Box::into_raw(handle).cast()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn rustmp_release_story_app_root(ptr: *mut std::ffi::c_void) {
    if !ptr.is_null() {
        unsafe { drop(Box::from_raw(ptr.cast::<StoryAppRootHandle>())) };
    }
}

/// iOS / OHOS 宿主启动时调用一次，注册工厂（对齐 compose-rs setter 方案）。
#[unsafe(no_mangle)]
pub extern "C" fn rustmp_register_story_app_factories() {
    setIosAppFactory(Some(storyAppFactory));
    setOhosAppFactory(Some(storyAppFactory));
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;
    use wasm_bindgen::prelude::*;

    fn with_host(body: impl FnOnce(&mut PlatformHost)) {
        let slot = rustmp::runtime::runtime::extension::<Option<Rc<RefCell<PlatformHost>>>>()
            .borrow()
            .clone()
            .expect("story_web_main() must be called first");
        let mut host = slot.borrow_mut();
        body(&mut host);
    }

    #[wasm_bindgen]
    pub fn story_web_main() {
        let mut host = PlatformHost::new();
        let stats = attachStory(&mut host);
        *rustmp::runtime::runtime::extension::<Option<Rc<RefCell<PlatformHost>>>>().borrow_mut() =
            Some(Rc::new(RefCell::new(host)));
        *rustmp::runtime::runtime::extension::<Option<StoryStats>>().borrow_mut() = Some(stats);
    }

    #[wasm_bindgen]
    pub fn story_web_frame(now_ms: f64) {
        with_host(|host| {
            host.frame(|| animationFrame((now_ms * 1_000_000.0) as i64));
        });
    }

    #[wasm_bindgen]
    pub fn story_web_pointer(event_type: &str, x: f32, y: f32, button: i32, pointer_type: &str) {
        WebBridge::pointer(event_type, x, y, button as u64, pointer_type);
    }

    #[wasm_bindgen]
    pub fn story_web_wheel(delta_x: f32, delta_y: f32, x: f32, y: f32) {
        WebBridge::wheel(delta_x, delta_y, x, y);
    }

    #[wasm_bindgen]
    pub fn story_web_keyboard(event_type: &str, key: &str, code: &str) {
        WebBridge::keyboard(event_type, key, code);
    }

    #[wasm_bindgen]
    pub fn story_web_ime_commit(text: &str) {
        WebBridge::imeCommit(text);
    }

    #[wasm_bindgen]
    pub fn story_web_back() {
        WebBridge::popState();
    }

    #[wasm_bindgen]
    pub fn story_web_stats() -> String {
        let stats = rustmp::runtime::runtime::extension::<Option<StoryStats>>()
            .borrow()
            .expect("story_web_main() must be called first");
        format!("{}:{}", stats.page.get(), stats.actionCount.get())
    }
}

#[cfg(target_arch = "wasm32")]
pub use web::*;
