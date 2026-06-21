//! 可移植宿主核心：Android / iOS / OHOS / Web 共用的组合、事件、帧与动作队列。
//!
//! Desktop 仍保留多窗口 winit 宿主；单 Surface 平台直接用 `PlatformHost`，
//! 平台 SDK 只需把原生事件翻译成 `PlatformEvent` 并驱动 `frame()`。

use rustmp_runtime::composition::Recomposer;
use rustmp_runtime::prelude::{
    clearCopy, dispatchInteractionKey, dispatchPointer, dispatchWheel, hasPointerCapture,
    hitInteraction, providePaste, takeCopy, DrawCmd, InteractionKey, MutableState, WindowId,
};

use crate::{
    interactionKeyFromName, KeyEvent, Lifecycle, PlatformContext, PlatformEvent, PointerEvent,
    PointerPhase,
};

/// 平台渲染器：宿主把 runtime 的绘制命令交给任意后端（Skia/valo/Canvas/平台 API）。
pub trait PlatformRenderer {
    fn render(&mut self, commands: &[std::rc::Rc<DrawCmd>], viewport: (f32, f32), displayScale: f32);
}

/// 无渲染后端（逻辑测试 / 后台窗口）。
pub struct NoopRenderer;

impl PlatformRenderer for NoopRenderer {
    fn render(&mut self, _commands: &[std::rc::Rc<DrawCmd>], _viewport: (f32, f32), _displayScale: f32) {}
}

/// 平台剪贴板：同步接口覆盖移动端与 Web；不支持时可留空。
pub trait PlatformClipboard {
    fn get_text(&mut self) -> Option<String>;
    fn set_text(&mut self, text: &str);
}

/// 平台事件组件：与 desktop 的 `WindowEventComponent` 同职责，但消费平台无关事件。
/// 返回 true 表示事件已消费，仍会继续交给 runtime 控件语义，组件用于业务副作用。
pub trait PlatformEventComponent {
    fn onEvent(&mut self, host: &mut PlatformHost, event: &PlatformEvent) -> bool;
}

/// 单 Surface 平台宿主，对齐 Compose 的 Composition + Recomposer + 输入适配层。
pub struct PlatformHost {
    context: rustmp_runtime::runtime::ComposeContext,
    recomposer: Recomposer,
    window: WindowId,
    renderer: Option<Box<dyn PlatformRenderer>>,
    clipboard: Option<Box<dyn PlatformClipboard>>,
    components: Vec<Box<dyn PlatformEventComponent>>,
    actions: Vec<Box<dyn FnOnce(&mut PlatformHost)>>,
}

impl PlatformHost {
    pub fn new() -> Self {
        let context = rustmp_runtime::runtime::ComposeContext::new();
        let window = context.createWindow();
        Self {
            context,
            recomposer: Recomposer::new(context),
            window,
            renderer: None,
            clipboard: None,
            components: Vec::new(),
            actions: Vec::new(),
        }
    }

    pub fn window(&self) -> WindowId {
        self.window
    }

    pub fn getState<T: Clone + 'static>(&self, state: MutableState<T>) -> T {
        self.context.getState(state)
    }

    pub fn setState<T: Clone + 'static>(&self, state: MutableState<T>, value: T) {
        self.context.setState(state, value);
    }

    pub fn setContent(&mut self, content: impl FnMut() + 'static) {
        self.recomposer.setContent(self.window, content);
        // 首帧前先组合一次，保证首帧输入也能命中刚登记的控件。
        self.recomposer.recompose(self.window);
        self.invalidateAll();
    }

    pub fn setRenderer(&mut self, renderer: impl PlatformRenderer + 'static) {
        self.renderer = Some(Box::new(renderer));
    }

    pub fn setClipboard(&mut self, clipboard: impl PlatformClipboard + 'static) {
        self.clipboard = Some(Box::new(clipboard));
    }

    pub fn registerComponent(&mut self, component: impl PlatformEventComponent + 'static) {
        self.components.push(Box::new(component));
    }

    /// 组合期投递宿主动作，在 `frame()` 末尾按 FIFO 执行（对齐 desktop 的 postAppAction）。
    pub fn postAction(&mut self, action: impl FnOnce(&mut PlatformHost) + 'static) {
        self.actions.push(Box::new(action));
    }

    pub fn invalidateAll(&mut self) {
        self.recomposer.invalidateAll(self.window);
    }

    /// 平台事件入口：可单次派发（iOS/Android 回调）或批量派发（`frame()` 自动排空队列）。
    pub fn dispatchEvent(&mut self, event: &PlatformEvent) {
        for index in 0..self.components.len() {
            let mut component = self.components.remove(index);
            let _consumed = component.onEvent(self, event);
            self.components.insert(index, component);
        }
        match event {
            PlatformEvent::Pointer(pointer) => Self::dispatchPointerEvent(self.window, pointer),
            PlatformEvent::Key(key) if key.down => self.dispatchKey(key),
            PlatformEvent::ImeCommit(text) => {
                dispatchInteractionKey(self.window, &InteractionKey::Commit(text.clone()));
            }
            PlatformEvent::ImePreedit(text) => {
                dispatchInteractionKey(self.window, &InteractionKey::Preedit(text.clone()));
            }
            PlatformEvent::ImeDisabled => {
                dispatchInteractionKey(self.window, &InteractionKey::ImeDisabled);
            }
            PlatformEvent::Wheel { x, y, deltaY, .. } => {
                // 约定与 desktop WheelDelta 一致：正值 = 向下滚动（ScrollState 偏移增大）。
                dispatchWheel(self.window, *x, *y, *deltaY);
            }
            PlatformEvent::BackPressed => {
                dispatchInteractionKey(self.window, &InteractionKey::Escape);
            }
            PlatformEvent::Resize { width, height } => {
                PlatformContext::current().setViewport(*width, *height);
            }
            PlatformEvent::Lifecycle(lifecycle) => {
                if *lifecycle == Lifecycle::Created {
                    self.invalidateAll();
                }
            }
            PlatformEvent::CloseRequested | PlatformEvent::Key(_) => {}
        }
    }

    fn dispatchPointerEvent(window: WindowId, pointer: &PointerEvent) {
        let phase = match pointer.phase {
            PointerPhase::Down => rustmp_runtime::prelude::PointerPhase::Down,
            PointerPhase::Move => rustmp_runtime::prelude::PointerPhase::Move,
            PointerPhase::Up => rustmp_runtime::prelude::PointerPhase::Up,
            PointerPhase::Cancel => rustmp_runtime::prelude::PointerPhase::Cancel,
        };
        if phase == rustmp_runtime::prelude::PointerPhase::Up && !hasPointerCapture(window) {
            hitInteraction(window, pointer.x, pointer.y);
        }
        dispatchPointer(window, phase, pointer.x, pointer.y);
    }

    fn dispatchKey(&mut self, key: &KeyEvent) {
        let semantic = interactionKeyFromName(&key.key, key.modifiers);
        match semantic {
            InteractionKey::Paste => {
                if let Some(clipboard) = self.clipboard.as_mut() {
                    if let Some(text) = clipboard.get_text() {
                        providePaste(text);
                    }
                }
                dispatchInteractionKey(self.window, &semantic);
            }
            InteractionKey::Copy | InteractionKey::Cut => {
                clearCopy();
                dispatchInteractionKey(self.window, &semantic);
                if let Some(text) = takeCopy() {
                    if let Some(clipboard) = self.clipboard.as_mut() {
                        clipboard.set_text(&text);
                    }
                }
            }
            _ => {
                dispatchInteractionKey(self.window, &semantic);
            }
        }
    }

    fn drainActions(&mut self) {
        let actions = std::mem::take(&mut self.actions);
        for action in actions {
            action(self);
        }
    }

    /// 每帧入口：先排空平台事件，再推进重组/动画，最后渲染与执行宿主动作。
    /// `onFrame` 由平台传入动画帧驱动（如 `animationFrame(now)`）。
    pub fn frame(&mut self, onFrame: impl FnOnce()) -> bool {
        let context = PlatformContext::current();
        for event in context.drainEvents() {
            self.dispatchEvent(&event);
        }
        let changed = self.recomposer.performFrame(onFrame);
        let commands = self.context.takeDrawCommands(self.window);
        let (width, height) = context.viewport();
        let scale = context.displayScale();
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.render(&commands, (width, height), scale);
        }
        self.context.putDrawCommands(self.window, commands);
        self.drainActions();
        changed || context.takeRedrawRequest()
    }

    /// 显式渲染（平台已有自己的帧循环时可不调用 `frame()`）。
    pub fn render(&mut self) {
        let commands = self.context.takeDrawCommands(self.window);
        let context = PlatformContext::current();
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.render(&commands, context.viewport(), context.displayScale());
        }
        self.context.putDrawCommands(self.window, commands);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WebBridge;
    use rustmp_runtime::prelude::{currentComposer, mutableStateOf};
    use rustmp_ui::EventModifier;
    use std::cell::RefCell;
    use std::rc::Rc;

    struct RecordingRenderer {
        frames: Rc<RefCell<usize>>,
    }

    impl PlatformRenderer for RecordingRenderer {
        fn render(&mut self, _commands: &[std::rc::Rc<DrawCmd>], _viewport: (f32, f32), _displayScale: f32) {
            *self.frames.borrow_mut() += 1;
        }
    }

    #[test]
    fn host_dispatches_platform_events_and_renders() {
        let frames = Rc::new(RefCell::new(0));
        let mut host = PlatformHost::new();
        host.setRenderer(RecordingRenderer { frames: frames.clone() });
        let state = mutableStateOf(0_u32);
        let target = state;
        host.setContent(move || {
            // 仅通过组合登记一个命中区，验证 Web 指针事件能走 runtime 路由。
            let composer = currentComposer();
            EventModifier::clickable(true, move || target.set(target.get() + 1))
                .applyTo(&composer, 0.0, 0.0, 100.0, 100.0);
        });

        WebBridge::pointer("pointerdown", 10.0, 20.0, 1, "mouse");
        WebBridge::pointer("pointerup", 10.0, 20.0, 1, "mouse");
        let redrawn = host.frame(|| {});
        assert!(redrawn);
        assert_eq!(*frames.borrow(), 1);
        assert_eq!(state.get(), 1);
    }
}
