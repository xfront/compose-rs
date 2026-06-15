//! 对齐 `androidx.compose.ui.window` 的窗口配置与状态数据层。
//!
//! 真实挂载由 desktop 宿主完成；这里只持有平台无关的窗口 / 对话框配置、
//! 可提升状态、位置与模态语义，避免这些模型沉淀在宿主层。

use rustmp_runtime::runtime::WindowId;

use crate::unit::IntRect;

/// 窗口内容闭包；宿主把 `Composer` 注入组合上下文，闭包无需接收参数。
pub type WindowContent = Box<dyn FnMut()>;

/// 对齐 `WindowInsets`：四边安全区尺寸。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowInsets {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl WindowInsets {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }

    pub fn add(self, other: Self) -> Self {
        Self {
            left: self.left + other.left,
            top: self.top + other.top,
            right: self.right + other.right,
            bottom: self.bottom + other.bottom,
        }
    }

    pub fn max(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    pub fn consume(self, sides: WindowInsetsSides) -> Self {
        Self {
            left: if sides.left { 0 } else { self.left },
            top: if sides.top { 0 } else { self.top },
            right: if sides.right { 0 } else { self.right },
            bottom: if sides.bottom { 0 } else { self.bottom },
        }
    }

    pub fn applyToRect(self, rect: IntRect) -> IntRect {
        IntRect::new(
            rect.left + self.left,
            rect.top + self.top,
            rect.right - self.right,
            rect.bottom - self.bottom,
        )
    }
}

/// 对齐 `WindowInsetsSides` 的布尔表示。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowInsetsSides {
    pub start: bool,
    pub top: bool,
    pub end: bool,
    pub bottom: bool,
    pub left: bool,
    pub right: bool,
}

impl WindowInsetsSides {
    pub fn horizontal() -> Self {
        Self { start: true, end: true, left: true, right: true, ..Self::default() }
    }

    pub fn vertical() -> Self {
        Self { top: true, bottom: true, ..Self::default() }
    }

    pub fn all() -> Self {
        Self { start: true, top: true, end: true, bottom: true, left: true, right: true }
    }
}

/// 对齐 `PopupProperties` 的可移植字段。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PopupProperties {
    pub focusable: bool,
    pub dismissOnBackPress: bool,
    pub dismissOnClickOutside: bool,
    pub clippingEnabled: bool,
}

impl Default for PopupProperties {
    fn default() -> Self {
        Self {
            focusable: false,
            dismissOnBackPress: true,
            dismissOnClickOutside: true,
            clippingEnabled: true,
        }
    }
}

/// 对齐 `DialogProperties` 的可移植字段。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialogProperties {
    pub dismissOnBackPress: bool,
    pub dismissOnClickOutside: bool,
    pub securePolicy: bool,
    pub usePlatformDefaultWidth: bool,
}

impl Default for DialogProperties {
    fn default() -> Self {
        Self {
            dismissOnBackPress: true,
            dismissOnClickOutside: true,
            securePolicy: false,
            usePlatformDefaultWidth: true,
        }
    }
}

/// 系统窗口配置：平台无关的声明式描述，desktop 宿主据此创建原生窗口。
#[derive(Clone, Debug, PartialEq)]
pub struct WindowConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub isDialog: bool,
    pub isModal: bool,
    pub parent: Option<WindowId>,
    /// KMP `DialogModalityType` 等价；与 `isModal` 同步维护。
    pub modality: DialogModalityType,
    pub dialogProperties: DialogProperties,
    /// 可提升的窗口状态（尺寸变化等由宿主回写）。
    pub windowState: Option<WindowState>,
    /// 是否请求无系统装饰窗口（去掉原生标题栏，由内容自绘）。
    pub undecorated: bool,
}

impl WindowConfig {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            width: 800,
            height: 600,
            isDialog: false,
            isModal: false,
            parent: None,
            modality: DialogModalityType::Modeless,
            dialogProperties: DialogProperties::default(),
            windowState: None,
            undecorated: false,
        }
    }

    /// 非模态对话框：独立系统窗口，不屏蔽父窗口输入。
    pub fn dialog(title: impl Into<String>, parent: WindowId) -> Self {
        Self {
            isDialog: true,
            modality: DialogModalityType::Modeless,
            parent: Some(parent),
            ..Self::new(title)
        }
    }

    /// 模态对话框：独立系统窗口，并屏蔽父窗口输入（默认文档模态）。
    pub fn modal(title: impl Into<String>, parent: WindowId) -> Self {
        Self {
            isDialog: true,
            isModal: true,
            modality: DialogModalityType::DocumentModal,
            parent: Some(parent),
            ..Self::new(title)
        }
    }

    /// 对齐 KMP `DialogModalityType`：显式设置模态级别。
    pub fn modality(mut self, modality: DialogModalityType) -> Self {
        self.isDialog = true;
        self.isModal = modality.isModal();
        self.modality = modality;
        self
    }

    pub fn dialogProperties(mut self, properties: DialogProperties) -> Self {
        self.dialogProperties = properties;
        self
    }

    /// 绑定可提升的窗口状态；尺寸来自该状态而非固定字面量。
    pub fn state(mut self, state: WindowState) -> Self {
        if state.sizeIsSpecified() {
            self.width = state.size.0.max(0.0) as u32;
            self.height = state.size.1.max(0.0) as u32;
        }
        self.windowState = Some(state);
        self
    }

    pub fn size(mut self, width: u32, height: u32) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    /// 请求无系统装饰窗口：去掉原生标题栏，由组合内容自绘（如自绘标题栏 + 窗口按钮）。
    pub fn undecorated(mut self) -> Self {
        self.undecorated = true;
        self
    }
}

/// 对齐 KMP `WindowPosition`：位置可未指定（由平台决定）、按对齐方式或绝对像素指定。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WindowPosition {
    PlatformDefault,
    /// 归一化坐标 [0,1]（0.5,0.5 即居中）。
    Aligned(f32, f32),
    /// 物理像素。
    Absolute(f32, f32),
}

impl WindowPosition {
    pub fn center() -> Self {
        Self::Aligned(0.5, 0.5)
    }

    pub fn isSpecified(&self) -> bool {
        !matches!(self, WindowPosition::PlatformDefault)
    }
}

/// 对齐 KMP `WindowPlacement`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowPlacement {
    Floating,
    Maximized,
    Fullscreen,
}

/// 对齐 KMP `WindowState`：可提升、可持久化的窗口状态（与原生窗口句柄分离）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowState {
    pub placement: WindowPlacement,
    pub isMinimized: bool,
    pub position: WindowPosition,
    /// 未指定尺寸用负宽高表示（对齐 `Dp.Unspecified`，由内容决定）。
    pub size: (f32, f32),
}

impl WindowState {
    pub fn new(size: (f32, f32)) -> Self {
        Self {
            placement: WindowPlacement::Floating,
            isMinimized: false,
            position: WindowPosition::PlatformDefault,
            size,
        }
    }

    pub fn sizeIsSpecified(&self) -> bool {
        self.size.0 >= 0.0 && self.size.1 >= 0.0
    }

    /// 轻量 Saver：序列化为 `placement|minimized|position|width,height`。
    pub fn save(&self) -> String {
        let placement = match self.placement {
            WindowPlacement::Floating => "floating",
            WindowPlacement::Maximized => "maximized",
            WindowPlacement::Fullscreen => "fullscreen",
        };
        let position = match self.position {
            WindowPosition::PlatformDefault => "default".to_string(),
            WindowPosition::Aligned(x, y) => format!("aligned:{x},{y}"),
            WindowPosition::Absolute(x, y) => format!("absolute:{x},{y}"),
        };
        format!(
            "{}|{}|{}|{},{}",
            placement, self.isMinimized, position, self.size.0, self.size.1
        )
    }

    /// 与 [`WindowState::save`] 对应的恢复入口。
    pub fn restore(saved: &str) -> Option<Self> {
        let mut parts = saved.split('|');
        let placement = match parts.next()? {
            "floating" => WindowPlacement::Floating,
            "maximized" => WindowPlacement::Maximized,
            "fullscreen" => WindowPlacement::Fullscreen,
            _ => return None,
        };
        let isMinimized = parts.next()?.parse().ok()?;
        let position = match parts.next()? {
            "default" => WindowPosition::PlatformDefault,
            value if value.starts_with("aligned:") => {
                let (x, y) = parsePair(&value[8..])?;
                WindowPosition::Aligned(x, y)
            }
            value if value.starts_with("absolute:") => {
                let (x, y) = parsePair(&value[9..])?;
                WindowPosition::Absolute(x, y)
            }
            _ => return None,
        };
        let size = parsePair(parts.next()?)?;
        Some(Self { placement, isMinimized, position, size })
    }
}

fn parsePair(text: &str) -> Option<(f32, f32)> {
    let mut parts = text.split(',');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// 对齐 KMP `DialogState`：对话框默认 400×300 居中。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogState {
    pub position: WindowPosition,
    pub size: (f32, f32),
}

impl Default for DialogState {
    fn default() -> Self {
        Self { position: WindowPosition::center(), size: (400.0, 300.0) }
    }
}

/// 对齐 KMP `DialogModalityType`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogModalityType {
    Modeless,
    DocumentModal,
    ApplicationModal,
}

impl DialogModalityType {
    pub fn isModal(self) -> bool {
        !matches!(self, DialogModalityType::Modeless)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_insets_consume_and_apply() {
        let insets = WindowInsets::new(1, 2, 3, 4);
        assert_eq!(insets.consume(WindowInsetsSides::horizontal()), WindowInsets::new(0, 2, 0, 4));
        assert_eq!(
            insets.applyToRect(IntRect::new(0, 0, 100, 100)),
            IntRect::new(1, 2, 97, 96)
        );
    }

    #[test]
    fn window_state_saver_roundtrips() {
        let state = WindowState {
            placement: WindowPlacement::Maximized,
            isMinimized: true,
            position: WindowPosition::Absolute(120.0, 80.0),
            size: (900.0, 600.0),
        };
        let restored = WindowState::restore(&state.save()).unwrap();
        assert_eq!(restored, state);
        assert!(state.sizeIsSpecified());
        assert!(!WindowPosition::PlatformDefault.isSpecified());
    }

    #[test]
    fn dialog_defaults_match_kmp() {
        let dialog = DialogState::default();
        assert_eq!(dialog.size, (400.0, 300.0));
        assert_eq!(dialog.position, WindowPosition::center());
        assert!(DialogModalityType::ApplicationModal.isModal());
        assert!(!DialogModalityType::Modeless.isModal());
        let properties = DialogProperties::default();
        assert!(properties.dismissOnBackPress && properties.dismissOnClickOutside);
    }
}
