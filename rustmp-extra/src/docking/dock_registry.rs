//! 面板注册表 —— `DockState` 自有的值类型（对齐参考实现的 `registerDockable` /
//! `dock_panel_info` / `call_dock_panel`，不再是进程级单例）。
//!
//! 面板的**静态信息**（标题/选项）供引擎的契约校验与最小尺寸钳制读取；
//! **内容闭包**供渲染层在面板矩形内调用。注册发生在组合期（应用先在本地
//! `DockState` 的注册表上注册面板），
//! 查询发生在引擎层与绘制层（均经 `DockState` 句柄读取）。

use std::rc::Rc;

use crate::docking::dock_model::{DockableOptions, DockRect, PanelId};

/// 一个已注册的停靠面板。
pub struct DockablePanel {
    /// 面板 id（注册时分配）。
    pub id: PanelId,
    /// 显示标题（标签头 / 边条文字）。
    pub title: String,
    /// 静态停靠行为。
    pub options: DockableOptions,
    /// 面板内容组合闭包：在面板内容区矩形内被调用（rustmp 是绝对坐标
    /// 参数式 UI 模型，引擎把内容区矩形传进来，闭包内部按它自行排版）。
    pub content: Rc<dyn Fn(DockRect)>,
}

/// 面板静态信息快照（注册表的只读投影，可 Clone）。
#[derive(Clone, Debug)]
pub struct DockPanelInfo {
    /// 面板 id。
    pub id: PanelId,
    /// 显示标题。
    pub title: String,
    /// 静态停靠行为。
    pub options: DockableOptions,
}

/// 面板注册表（`DockState` 的成员，随状态对象自有）。
///
/// 可 Clone（`Rc` 内容闭包共享）；`DockState` 经 `MutableState` 持有，
/// `setPanelTitle` 等写操作整体替换值即触发重组。
#[derive(Clone, Default)]
pub struct DockRegistry {
    entries: Vec<Rc<DockablePanel>>,
    next_id: u64,
}

impl DockRegistry {
    /// 空注册表（面板 id 自 1 起）。
    pub fn new() -> Self {
        DockRegistry { entries: Vec::new(), next_id: 1 }
    }

    /// 注册面板并分配 id；重复标题允许（id 才是身份）。
    pub fn register(
        &mut self,
        title: &str,
        options: DockableOptions,
        content: Rc<dyn Fn(DockRect)>,
    ) -> PanelId {
        let id = self.next_id;
        self.next_id += 1;
        self.entries.push(Rc::new(DockablePanel {
            id,
            title: title.to_string(),
            options,
            content,
        }));
        id
    }

    /// 面板静态信息快照。
    pub fn info(&self, id: PanelId) -> Option<DockPanelInfo> {
        self.entries.iter().find(|p| p.id == id).map(|panel| DockPanelInfo {
            id: panel.id,
            title: panel.title.clone(),
            options: panel.options.clone(),
        })
    }

    /// 面板是否已注册。
    pub fn exists(&self, id: PanelId) -> bool {
        self.entries.iter().any(|panel| panel.id == id)
    }

    /// 面板完整句柄（渲染层读标题/选项与调用内容用）。
    pub fn panel(&self, id: PanelId) -> Option<Rc<DockablePanel>> {
        self.entries.iter().find(|panel| panel.id == id).cloned()
    }

    /// 调用面板内容闭包（传入面板内容区矩形，窗口绝对坐标）。
    pub fn callPanel(&self, id: PanelId, rect: DockRect) {
        if let Some(panel) = self.panel(id) {
            (panel.content)(rect);
        }
    }

    /// 覆盖面板显示标题（i18n 场景：标题随语言切换，内容闭包不变）。
    pub fn setTitle(&mut self, id: PanelId, title: &str) {
        if let Some(panel) = self.entries.iter_mut().find(|p| p.id == id) {
            let mut p = DockablePanel {
                id: panel.id,
                title: panel.title.clone(),
                options: panel.options.clone(),
                content: panel.content.clone(),
            };
            p.title = title.to_string();
            *panel = Rc::new(p);
        }
    }

    /// 全部已注册面板 id（升序）。
    pub fn ids(&self) -> Vec<PanelId> {
        let mut v = self.entries.iter().map(|p| p.id).collect::<Vec<_>>();
        v.sort_unstable();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_override_and_registration_are_value_scoped() {
        let mut reg = DockRegistry::new();
        let id = reg.register("解决方案资源管理器", DockableOptions::default(), Rc::new(|_| {}));
        assert_eq!(reg.info(id).unwrap().title, "解决方案资源管理器");
        reg.setTitle(id, "솔루션 탐색기");
        assert_eq!(reg.info(id).unwrap().title, "솔루션 탐색기");
        // 值语义：另一份注册表互不影响。
        let other = DockRegistry::new();
        assert!(other.info(id).is_none());
    }
}
