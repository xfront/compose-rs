//! 宿主窗口层：消费 `rustmp_ui::window` 的平台无关模型，完成原生窗口创建 /
//! 关闭、模态阻断、几何计算与窗口命令。这里只保留依赖 winit 的部分。

use std::sync::Arc;

use crate::winit::dpi::{LogicalSize, PhysicalPosition};
use crate::winit::event::WindowEvent;
use crate::winit::window::Window as WinitWindow;

use rustmp_runtime::runtime::WindowId;

pub use rustmp_ui::window::{
    DialogModalityType, DialogProperties, DialogState, WindowConfig, WindowContent,
    WindowPlacement, WindowPosition, WindowState,
};

use crate::DesktopApp;

/// 窗口事件处理器；可访问 DesktopApp 以打开/关闭窗口，状态通过 ComposeContext 句柄传递。
pub type WindowEventHandler = Box<dyn FnMut(&mut DesktopApp, WindowId, &WindowEvent)>;

pub(crate) struct PendingWindow {
    pub(crate) id: WindowId,
    pub(crate) config: WindowConfig,
    pub(crate) handler: WindowEventHandler,
}

pub(crate) struct NativeWindow {
    pub(crate) winit: Arc<WinitWindow>,
    pub(crate) surface: Option<crate::valo::Surface>,
    pub(crate) fonts: crate::valo::FontCollection,
    pub(crate) config: WindowConfig,
    pub(crate) handler: Option<WindowEventHandler>,
    /// 是否至少完整渲染过一帧；尺寸变化后重置以强制重绘。
    pub(crate) rendered: bool,
}

/// 计算子窗口居中于父窗口 outer 区域的左上角（物理像素）；
/// 子窗口大于父窗口时贴齐父窗口原点（不出负偏移）。
pub(crate) fn centered_origin(
    parent_origin: (i32, i32),
    parent_size: (u32, u32),
    child_size: (u32, u32),
) -> (i32, i32) {
    let dx = ((parent_size.0 as i32 - child_size.0 as i32) / 2).max(0);
    let dy = ((parent_size.1 as i32 - child_size.1 as i32) / 2).max(0);
    (parent_origin.0 + dx, parent_origin.1 + dy)
}

impl DesktopApp {
    /// 注册一个普通系统窗口；实际建窗在事件循环 resumed/about_to_wait 时完成。
    pub fn openWindow(
        &mut self,
        config: WindowConfig,
        content: impl FnMut() + 'static,
    ) -> WindowId {
        self.openWindowWithEvents(config, |_, _, _| {}, content)
    }

    /// 注册一个带事件处理器的系统窗口（content 保持最后一个参数）。
    pub fn openWindowWithEvents(
        &mut self,
        config: WindowConfig,
        handler: impl FnMut(&mut DesktopApp, WindowId, &WindowEvent) + 'static,
        content: impl FnMut() + 'static,
    ) -> WindowId {
        let id = self.context.createWindow();
        self.recomposer.setContent(id, content);
        self.recomposer.invalidate(id);
        self.pending.push(PendingWindow {
            id,
            config,
            handler: Box::new(handler),
        });
        id
    }

    /// 注册一个非模态系统对话框；它拥有独立的 OS 窗口与 ComposeWindow。
    pub fn openDialog(
        &mut self,
        parent: WindowId,
        config: WindowConfig,
        content: impl FnMut() + 'static,
    ) -> WindowId {
        let config = if config.parent.is_none() && !config.isDialog {
            WindowConfig::dialog(config.title.clone(), parent).size(config.width, config.height)
        } else {
            config
        };
        self.openWindow(config, content)
    }

    /// 注册一个模态系统对话框；父窗口在它存在期间不再接收输入。
    pub fn openModalDialog(
        &mut self,
        parent: WindowId,
        config: WindowConfig,
        content: impl FnMut() + 'static,
    ) -> WindowId {
        let config = if !config.isModal {
            WindowConfig {
                isDialog: true,
                isModal: true,
                modality: DialogModalityType::DocumentModal,
                parent: Some(parent),
                ..config
            }
        } else {
            config
        };
        self.openWindow(config, content)
    }

    /// 请求关闭窗口；同时回收 ComposeContext 中该窗口的状态。
    pub fn closeWindow(&mut self, id: WindowId) -> bool {
        self.pending.retain(|pending| pending.id != id);
        let removed = self.windows.remove(&id);
        let removed_any = removed.is_some();
        if let Some(state) = removed {
            self.winit_to_window.remove(&state.winit.id());
        }
        self.recomposer.remove(id);
        let context_removed = self.context.destroyWindow(id);
        self.closed.insert(id);
        // 模态窗口关闭后，立即恢复父窗口的任务栏可见性。
        self.syncModalTaskbarState();
        removed_any || context_removed
    }

    /// 请求最小化窗口（对齐 winit `Window::set_minimized`）。
    pub fn minimizeWindow(&self, id: WindowId) -> bool {
        if let Some(state) = self.windows.get(&id) {
            state.winit.set_minimized(true);
            true
        } else {
            false
        }
    }

    /// 切换最大化状态（对齐 winit `Window::set_maximized` / `is_maximized`）。
    pub fn toggleMaximizeWindow(&self, id: WindowId) -> bool {
        if let Some(state) = self.windows.get(&id) {
            let next = !state.winit.is_maximized();
            state.winit.set_maximized(next);
            next
        } else {
            false
        }
    }

    /// 在按下事件上下文中开始原生窗口拖动（对齐 winit `Window::drag_window`）。
    /// 无边框窗口的系统级拖拽由 WM 接管，返回 Err 时忽略（如部分平台不支持）。
    pub fn startWindowDrag(&self, id: WindowId) -> bool {
        if let Some(state) = self.windows.get(&id) {
            state.winit.drag_window().is_ok()
        } else {
            false
        }
    }

    pub fn windowCount(&self) -> usize {
        self.windows.len() + self.pending.len()
    }

    fn config(&self, id: WindowId) -> Option<&WindowConfig> {
        self.windows
            .get(&id)
            .map(|state| &state.config)
            .or_else(|| self.pending.iter().find_map(|p| (p.id == id).then_some(&p.config)))
    }

    pub fn isDialog(&self, id: WindowId) -> bool {
        self.config(id).map(|config| config.isDialog).unwrap_or(false)
    }

    pub fn isModal(&self, id: WindowId) -> bool {
        self.config(id).map(|config| config.isModal).unwrap_or(false)
    }

    pub fn parent(&self, id: WindowId) -> Option<WindowId> {
        self.config(id).and_then(|config| config.parent)
    }

    /// 计算对话框居中于父窗口**当前**位置的物理坐标（每次建窗时实时读取，
    /// 父窗口被移动后依然正确）；父窗口不存在或位置未知（Wayland 不暴露全局坐标）
    /// 时返回 None，交由窗口管理器摆放。
    pub(crate) fn centered_over_parent(&self, config: &WindowConfig) -> Option<PhysicalPosition<i32>> {
        let parent = &self.windows.get(&config.parent?)?.winit;
        let origin = parent.outer_position().ok()?;
        let parent_size = parent.outer_size();
        let child_size = LogicalSize::new(config.width as f64, config.height as f64)
            .to_physical::<u32>(parent.scale_factor());
        let (x, y) = centered_origin(
            (origin.x, origin.y),
            (parent_size.width, parent_size.height),
            (child_size.width, child_size.height),
        );
        Some(PhysicalPosition::new(x, y))
    }

    /// 是否存在任意模态窗口（含尚未创建的）。
    pub fn hasModal(&self) -> bool {
        self.windows.values().any(|state| state.config.isModal)
            || self.pending.iter().any(|pending| pending.config.isModal)
    }

    /// 是否存在以该窗口为父的模态对话框（存在则父窗口输入被屏蔽）。
    pub fn hasModalChild(&self, id: WindowId) -> bool {
        self.windows
            .values()
            .any(|state| state.config.isModal && state.config.parent == Some(id))
            || self
                .pending
                .iter()
                .any(|pending| pending.config.isModal && pending.config.parent == Some(id))
    }

    /// 事件处理器调用：取消本轮 CloseRequested，窗口保持打开（对齐 `onCloseRequest`）。
    pub fn cancelClose(&mut self) {
        self.closeCancelled = true;
    }

    /// 本轮 CloseRequested 是否被取消。
    pub fn isCloseCancelled(&self) -> bool {
        self.closeCancelled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centered_origin_offsets_by_half_the_size_delta() {
        assert_eq!(centered_origin((100, 80), (800, 600), (460, 300)), (270, 230));
    }

    #[test]
    fn centered_origin_clamps_when_child_is_larger() {
        assert_eq!(centered_origin((50, 40), (400, 300), (800, 600)), (50, 40));
    }
}
