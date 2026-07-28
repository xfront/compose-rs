//! 系统托盘：把托盘点击与菜单事件转发到 winit 事件循环。
//!
//! GTK 后端使用 `ksni`（StatusNotifierItem），直接接收左键 `Activate` 与右键菜单；
//! Windows / macOS 使用 `tray-icon`。平台事件只做两件事：转成纯 Rust 的 [`TrayAction`]
//! 写入 per-app 队列，再用 `EventLoopProxy<()>` 唤醒事件循环；真正的窗口动作在
//! `DesktopApp` 中处理。托盘句柄离开作用域即移除图标。

use std::sync::{Arc, Mutex};

#[cfg(not(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd"
)))]
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
#[cfg(not(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd"
)))]
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::winit::event_loop::EventLoopProxy;

/// 托盘菜单「显示主窗口」的动作 id。
pub const TRAY_SHOW: &str = "rustmp.tray.show";
/// 托盘菜单「隐藏主窗口」的动作 id。
pub const TRAY_HIDE: &str = "rustmp.tray.hide";
/// 托盘菜单「退出」的动作 id。
pub const TRAY_QUIT: &str = "rustmp.tray.quit";

/// 托盘事件经队列折算后的纯动作。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayAction {
    /// 左键点击托盘图标：打开 / 恢复主窗口。
    LeftClick,
    /// 右键菜单项被激活，携带菜单 id。
    Menu(String),
}

/// 托盘菜单的一项。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayMenuItem {
    Separator,
    Action { id: String, label: String, enabled: bool },
}

impl TrayMenuItem {
    pub fn action(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Action { id: id.into(), label: label.into(), enabled: true }
    }
}

/// 托盘图标配置。
pub struct TrayConfig {
    pub tooltip: String,
    /// 自定义图标；GTK 后端固定使用内置图标，此字段仅 Windows/macOS 生效。
    #[cfg(not(any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    )))]
    pub icon: Option<Icon>,
    pub items: Vec<TrayMenuItem>,
}

impl Default for TrayConfig {
    fn default() -> Self {
        Self {
            tooltip: "rustmp".into(),
            #[cfg(not(any(
                target_os = "linux",
                target_os = "freebsd",
                target_os = "dragonfly",
                target_os = "netbsd",
                target_os = "openbsd"
            )))]
            icon: None,
            items: vec![
                TrayMenuItem::action(TRAY_SHOW, "显示主窗口"),
                TrayMenuItem::action(TRAY_HIDE, "隐藏主窗口"),
                TrayMenuItem::Separator,
                TrayMenuItem::action(TRAY_QUIT, "退出"),
            ],
        }
    }
}

#[derive(Clone)]
enum TrayBackend {
    #[cfg(any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    Ksni { _handle: ksni::blocking::Handle<KsniTray> },
    #[cfg(not(any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    )))]
    TrayIcon(#[allow(dead_code)] TrayIcon),
}

/// 托盘图标句柄。必须保存在 `DesktopApp` 中，drop 后系统托盘图标随之移除。
#[derive(Clone)]
pub struct TrayHandle {
    _backend: Option<TrayBackend>,
    events: Arc<Mutex<Vec<TrayAction>>>,
}

impl TrayHandle {
    /// 创建托盘图标，并把托盘 / 菜单事件接入 winit 唤醒通道。
    pub fn new(proxy: EventLoopProxy<()>, config: TrayConfig) -> Result<Self, String> {
        let events = Arc::new(Mutex::new(Vec::new()));
        Self::spawnBackend(proxy, config, events.clone()).map(|backend| Self {
            _backend: Some(backend),
            events,
        })
    }

    #[cfg(any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    fn spawnBackend(
        proxy: EventLoopProxy<()>,
        config: TrayConfig,
        events: Arc<Mutex<Vec<TrayAction>>>,
    ) -> Result<TrayBackend, String> {
        let tray = KsniTray {
            proxy: proxy.clone(),
            events,
            tooltip: config.tooltip,
            items: config.items,
            iconRgba: Self::defaultRgbaIcon(),
        };
        // SNI 服务运行在 ksni 自己的线程，Activate（左键）会直接回调 `Tray::activate`。
        let handle = ksni::blocking::TrayMethods::spawn(tray).map_err(|e| e.to_string())?;
        eprintln!("rustmp system tray: SNI (ksni) active; restore=all-v21");
        Ok(TrayBackend::Ksni { _handle: handle })
    }

    #[cfg(not(any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    )))]
    fn spawnBackend(
        proxy: EventLoopProxy<()>,
        config: TrayConfig,
        events: Arc<Mutex<Vec<TrayAction>>>,
    ) -> Result<TrayBackend, String> {
        let trayEvents = events.clone();
        let trayProxy = proxy.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if let Some(action) = TrayAction::fromIconEvent(&event) {
                if let Ok(mut queue) = trayEvents.lock() {
                    queue.push(action);
                    let _ = trayProxy.send_event(());
                }
            }
        }));

        let menuEvents = events.clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if let Ok(mut queue) = menuEvents.lock() {
                queue.push(TrayAction::Menu(event.id.0.clone()));
                let _ = proxy.send_event(());
            }
        }));

        let menu = Menu::new();
        for item in &config.items {
            match item {
                TrayMenuItem::Separator => {
                    menu.append(&PredefinedMenuItem::separator()).map_err(|e| e.to_string())?;
                }
                TrayMenuItem::Action { id, label, enabled } => {
                    let item = MenuItem::with_id(id.clone(), label.clone(), *enabled, None);
                    menu.append(&item).map_err(|e| e.to_string())?;
                }
            }
        }

        let icon = match config.icon {
            Some(icon) => icon,
            None => Self::defaultIcon().map_err(|e| e.to_string())?,
        };
        let icon = TrayIconBuilder::new()
            .with_tooltip(config.tooltip)
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(TrayBackend::TrayIcon(icon))
    }

    #[cfg(test)]
    pub(crate) fn forTest(actions: Vec<TrayAction>) -> Self {
        Self { _backend: None, events: Arc::new(Mutex::new(actions)) }
    }

    #[cfg(not(any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "dragonfly",
        target_os = "netbsd",
        target_os = "openbsd"
    )))]
    fn defaultIcon() -> Result<Icon, tray_icon::BadIcon> {
        let rgba = Self::defaultRgbaIcon();
        Icon::from_rgba(rgba, 16, 16)
    }

    fn defaultRgbaIcon() -> Vec<u8> {
        const SIZE: u32 = 16;
        let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let border = x < 2 || y < 2 || x >= SIZE - 2 || y >= SIZE - 2;
                let glyph = (x >= 5 && x <= 10 && y >= 5 && y <= 10)
                    && ((x == 5 || x == 10) || (y == 5 || y == 10) || (x == 7 || x == 8));
                let (r, g, b, a) = if glyph {
                    (255, 255, 255, 255)
                } else if border {
                    (45, 105, 210, 255)
                } else {
                    (90, 155, 240, 255)
                };
                rgba.extend_from_slice(&[r, g, b, a]);
            }
        }
        rgba
    }

    /// 事件循环取走本轮排队的托盘动作。
    pub(crate) fn drainActions(&self) -> Vec<TrayAction> {
        match self.events.lock() {
            Ok(mut queue) => queue.drain(..).collect(),
            Err(poisoned) => poisoned.into_inner().drain(..).collect(),
        }
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd"
))]
struct KsniTray {
    proxy: EventLoopProxy<()>,
    events: Arc<Mutex<Vec<TrayAction>>>,
    tooltip: String,
    items: Vec<TrayMenuItem>,
    iconRgba: Vec<u8>,
}

#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd"
))]
impl KsniTray {
    fn push(&self, action: TrayAction) {
        if let Ok(mut queue) = self.events.lock() {
            queue.push(action);
            let _ = self.proxy.send_event(());
        }
    }

    fn menuAction(
        events: Arc<Mutex<Vec<TrayAction>>>,
        proxy: EventLoopProxy<()>,
        id: String,
    ) -> Box<dyn Fn(&mut Self) + Send> {
        Box::new(move |_| {
            if let Ok(mut queue) = events.lock() {
                queue.push(TrayAction::Menu(id.clone()));
                let _ = proxy.send_event(());
            }
        })
    }
}

#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd"
))]
impl ksni::Tray for KsniTray {
    fn id(&self) -> String {
        "rustmp".into()
    }

    fn title(&self) -> String {
        self.tooltip.clone()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        // ksni 要求 ARGB32 网络字节序（A,R,G,B）。
        let mut argb = Vec::with_capacity(self.iconRgba.len());
        for rgba in self.iconRgba.chunks_exact(4) {
            argb.extend_from_slice(&[rgba[3], rgba[0], rgba[1], rgba[2]]);
        }
        vec![ksni::Icon { width: 16, height: 16, data: argb }]
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        self.items
            .iter()
            .map(|item| match item {
                TrayMenuItem::Separator => ksni::MenuItem::Separator,
                TrayMenuItem::Action { id, label, enabled } => {
                    ksni::menu::StandardItem {
                        label: label.clone(),
                        enabled: *enabled,
                        activate: Self::menuAction(
                            self.events.clone(),
                            self.proxy.clone(),
                            id.clone(),
                        ),
                        ..Default::default()
                    }
                    .into()
                }
            })
            .collect()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.push(TrayAction::LeftClick);
    }

    fn secondary_activate(&mut self, _x: i32, _y: i32) {
        // 部分托盘宿主把主按钮点击派到这里，也按“打开主窗口”处理。
        self.push(TrayAction::LeftClick);
    }
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "dragonfly",
    target_os = "netbsd",
    target_os = "openbsd"
)))]
impl TrayAction {
    fn fromIconEvent(event: &TrayIconEvent) -> Option<TrayAction> {
        match event {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } => Some(TrayAction::LeftClick),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_tray_menu_has_show_hide_and_quit() {
        let config = TrayConfig::default();
        let ids: Vec<_> = config
            .items
            .iter()
            .filter_map(|item| match item {
                TrayMenuItem::Action { id, .. } => Some(id.as_str()),
                TrayMenuItem::Separator => None,
            })
            .collect();
        assert_eq!(ids, vec![TRAY_SHOW, TRAY_HIDE, TRAY_QUIT]);
    }
}
