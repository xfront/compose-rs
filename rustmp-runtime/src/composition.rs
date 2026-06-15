//! Kotlin 风格的 Composition / Recomposer：失效驱动的定向重组。
//!
//! - `Composition`：持有窗口的组合内容。
//! - `Recomposer`：在状态失效后驱动受影响窗口的重组。

use std::collections::HashMap;

use crate::runtime::image_cache;
use crate::runtime::coroutines::{drainMainTasks, drainTasks};
use crate::runtime::{invalidate_all_groups, with_rt, ComposeContext, WindowId};

/// 组合内容：持有窗口的组合闭包，可被反复重组。
pub struct Composition {
    window: WindowId,
    content: Option<Box<dyn FnMut()>>,
}

impl Composition {
    pub fn new(window: WindowId) -> Self {
        Self {
            window,
            content: None,
        }
    }

    pub fn window(&self) -> WindowId {
        self.window
    }

    /// 设置组合内容（替换旧内容）。
    pub fn setContent(&mut self, content: impl FnMut() + 'static) {
        self.content = Some(Box::new(content));
    }

    /// 是否还没有内容。
    pub fn isEmpty(&self) -> bool {
        self.content.is_none()
    }

    /// 是否已有内容。
    pub fn hasContent(&self) -> bool {
        self.content.is_some()
    }
}

/// 重组器：管理多个 Composition，按失效状态驱动重组。
pub struct Recomposer {
    context: ComposeContext,
    compositions: HashMap<WindowId, Composition>,
}

impl Recomposer {
    pub fn new(context: ComposeContext) -> Self {
        Self {
            context,
            compositions: HashMap::new(),
        }
    }

    pub fn context(&self) -> ComposeContext {
        self.context
    }

    /// 设置窗口内容并完成首次组合。
    pub fn compose(&mut self, window: WindowId, content: impl FnMut() + 'static) {
        self.setContent(window, content);
        self.rerustmp_window(window);
    }

    /// 替换窗口的组合内容（不立即重组）。
    pub fn setContent(&mut self, window: WindowId, content: impl FnMut() + 'static) {
        self.compositions
            .entry(window)
            .or_insert_with(|| Composition::new(window))
            .setContent(content);
    }

    pub fn composition(&self, window: WindowId) -> Option<&Composition> {
        self.compositions.get(&window)
    }

    /// 标记窗口失效，等待下一轮重组。
    pub fn invalidate(&mut self, window: WindowId) {
        with_rt(|rt| crate::runtime::mark_dirty(rt, window));
    }

    /// 强制窗口内所有 restart group 重跑（主题 / 语言等全局外观切换用）。
    pub fn invalidateAll(&mut self, window: WindowId) {
        with_rt(|rt| invalidate_all_groups(rt, window));
    }

    /// 强制所有已注册窗口整窗重组（主题 / 语言影响每一个窗口）。
    pub fn invalidateAllWindows(&mut self) {
        let windows: Vec<WindowId> = self.compositions.keys().copied().collect();
        for window in windows {
            self.invalidateAll(window);
        }
    }

    /// 是否存在待重组的窗口。
    pub fn hasPendingWork(&self) -> bool {
        with_rt(|rt| !rt.dirty_windows.is_empty())
    }

    /// 对齐 KMP `FrameRecomposer.performFrame`：宿主每帧调用一次。
    ///
    /// `onFrame` 由动画层提供（desktop 传 `animationFrame(now)`），runtime 不依赖
    /// 动画 crate；其余任务泵 / 图片增量检测均留在 runtime，宿主只负责触发渲染。
    pub fn performFrame(&mut self, onFrame: impl FnOnce()) -> bool {
        drainMainTasks();
        onFrame();
        let had_images = image_cache::pendingNonempty();
        let mut recomposed = self.recomposePending();
        if drainTasks() {
            recomposed += self.recomposePending();
        }
        recomposed > 0 || had_images || image_cache::pendingNonempty()
    }

    /// 重组所有失效窗口，返回实际重组的窗口数量。
    pub fn recomposePending(&mut self) -> usize {
        let windows = self.take_dirty_windows();
        let mut count = 0;
        for window in windows {
            if self.rerustmp_window(window) {
                count += 1;
            }
        }
        count
    }

    /// 立即重组指定窗口（无论是否失效）。
    pub fn recompose(&mut self, window: WindowId) -> bool {
        self.rerustmp_window(window)
    }

    /// 移除窗口的组合内容。
    pub fn remove(&mut self, window: WindowId) -> bool {
        self.compositions.remove(&window).is_some()
    }

    fn take_dirty_windows(&mut self) -> Vec<WindowId> {
        let compositions = &self.compositions;
        with_rt(|rt| {
            let dirty: Vec<WindowId> = rt
                .dirty_windows
                .iter()
                .copied()
                .filter(|window| compositions.contains_key(window))
                .collect();
            for window in &dirty {
                rt.dirty_windows.remove(window);
            }
            dirty
        })
    }

    fn rerustmp_window(&mut self, window: WindowId) -> bool {
        let content = match self.compositions.get_mut(&window) {
            Some(composition) => composition.content.take(),
            None => None,
        };
        let Some(mut content) = content else {
            return false;
        };
        let context = self.context;
        context.recompose(window, |_| {
            content();
        });
        if let Some(composition) = self.compositions.get_mut(&window) {
            composition.content = Some(content);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::rustmp_call;
    use std::cell::Cell;
    use std::rc::Rc;

    #[crate::composable]
    fn CountingGroup(runs: Rc<Cell<usize>>) {
        runs.set(runs.get() + 1);
    }

    #[test]
    fn invalidate_all_forces_recomposition() {
        let context = ComposeContext::new();
        let mut recomposer = Recomposer::new(context);
        let window = context.createWindow();
        let groupRuns = Rc::new(Cell::new(0));
        recomposer.setContent(window, {
            let runs = groupRuns.clone();
            move || {
                rustmp_call!(CountingGroup, runs.clone());
            }
        });
        recomposer.invalidate(window);
        recomposer.recomposePending();
        let first = groupRuns.get();
        assert!(first > 0);

        recomposer.recomposePending();
        assert_eq!(groupRuns.get(), first);

        recomposer.invalidateAll(window);
        recomposer.recomposePending();
        assert!(groupRuns.get() > first);
    }
}
