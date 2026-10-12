//! story 的平台无关 AppRoot：状态、主题根、组合根与整棵停靠内容树。
//! desktop / web / Android / iOS / OHOS 都调用这里，原生窗口逻辑留在各自入口。

use rustmp::extra::{
    DockState, DockTheme, DockingTheme, MockVideoBackend, NavBackStack, NavUi, VideoPlayerController,
    VideoUi,
};
use rustmp::material3::prelude::{MaterialTheme, Shapes, Typography};
use rustmp::material3::theme::{liquidGlassState, schemeForPreset};
use rustmp::platform::AppRoot;
use rustmp::runtime::prelude::{
    MutableState, WindowId, composable, mutableStateOf, rustmp_call,
};

use crate::common::{DesktopHostActions, DockSession, PageEnv, Route};
use crate::pages::indexByName;
use crate::shell::{Shell, rememberStoryDockState};

/// story 组合期/事件期共享句柄；窗口状态也是普通 `MutableState`，不绑定桌面宿主。
#[derive(Clone)]
pub struct App {
    pub env: PageEnv,
    /// 组合期由 `rememberStoryDockState` 记住并注入的停靠会话；事件期从同一状态读取。
    pub dockSession: MutableState<Option<DockSession>>,
    pub openMenu: MutableState<i8>,
    pub mainWindow: MutableState<Option<WindowId>>,
    pub modalWindow: MutableState<Option<WindowId>>,
    pub modalCloseHovered: MutableState<bool>,
    pub modalClosePressed: MutableState<bool>,
    pub navCounter: MutableState<u32>,
    /// desktop 原生窗口动作表；非 desktop 平台保持 `None`。
    pub hostActions: MutableState<Option<DesktopHostActions>>,
    /// 主窗口最大化状态（标题栏最大化/还原图标随它切换）。
    pub maximized: MutableState<bool>,
    pub videoPage: usize,
    pub navPage: usize,
}

impl App {
    /// 组合期记住的停靠会话（事件期读取；首帧组合前为 `None`）。
    pub fn dockSession(&self) -> Option<DockSession> {
        self.dockSession.get()
    }
}

/// 应用初始状态配置：平台入口只给差异项（明暗主题、窗口尺寸）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StoryAppConfig {
    pub dark: bool,
    pub windowSize: (f32, f32),
}

impl Default for StoryAppConfig {
    fn default() -> Self {
        Self { dark: false, windowSize: (1200.0, 800.0) }
    }
}

/// 平台无关应用根；`content()` 由各平台宿主在自己的 composer 上下文中调用。
#[derive(Clone)]
pub struct StoryAppRoot {
    pub app: App,
}

impl AppRoot for StoryAppRoot {
    fn content(&self) {
        let app = self.app.clone();
        rustmp_call!(StoryRoot, app);
    }
}

/// 主题根：按预设色板 + 明暗派生 scheme，包裹内容闭包。
#[composable]
pub fn ThemeRoot(palette: usize, dark: bool, content: impl FnOnce()) {
    let scheme = schemeForPreset(palette, dark);
    rustmp_call!(MaterialTheme, scheme, Typography::default(), Shapes::default(), content);
}

/// 所有 Story 窗口共用的主题入口：读同一组亮暗 / 色板 / 玻璃状态，
/// 因此子窗口与主窗口始终同色同材质；状态写入会触发所有窗口重组。
/// `dockState == None` 用于组合根尚未记忆出停靠会话的窗口（只套 Material 主题）。
#[composable]
pub fn StoryWindowTheme(app: App, dockState: Option<DockState>, content: impl FnOnce()) {
    let dark = composer.read(app.env.dark);
    let palette = composer.read(app.env.palette);
    let _glass = composer.read(liquidGlassState());
    let scheme = schemeForPreset(palette, dark);
    let dock_theme = DockingTheme::standard()
        .withDark(dark)
        .with_accent(scheme.primary, scheme.primaryContainer);
    // 停靠主题由祖先提供：DockArea 组合期从 local 读取，无需回写状态。
    let themeRoot = move || rustmp_call!(ThemeRoot, palette, dark, content);
    match dockState {
        Some(state) => rustmp_call!(DockTheme, state, dock_theme, themeRoot),
        None => themeRoot(),
    }
}

/// 主窗口根组合：记忆停靠会话后，在主题内绘制整棵停靠外壳。
#[composable]
pub fn StoryRoot(app: App) {
    let env = app.env.clone();
    let openMenu = app.openMenu;
    // 停靠会话由组合树记忆（面板注册 + 布局位置），事件期经 app.dockSession 读同一份。
    let dockState = rememberStoryDockState(&env, app.dockSession);
    rustmp_call!(StoryWindowTheme, app, Some(dockState.clone()), move || {
        Shell(env, dockState, openMenu);
    });
}

/// 创建 Story 应用状态句柄。调用方必须先创建平台宿主（宿主会重置状态 arena）。
pub fn createApp(config: StoryAppConfig) -> App {
    // 默认打开 Animation 演示页（便于直测动画）。
    let page = mutableStateOf(indexByName("Animation"));
    let windowSize = mutableStateOf(config.windowSize);
    let dark = mutableStateOf(config.dark);
    let palette = mutableStateOf(0_usize);
    let actionCount = mutableStateOf(0_u32);
    let openMenu = mutableStateOf(-1_i8);
    let mainWindow = mutableStateOf(None::<WindowId>);
    let modalWindow = mutableStateOf(None::<WindowId>);
    let modalCloseHovered = mutableStateOf(false);
    let modalClosePressed = mutableStateOf(false);
    let navCounter = mutableStateOf(0_u32);
    let hostActions = mutableStateOf(None::<DesktopHostActions>);
    let maximized = mutableStateOf(false);

    let navStack = NavBackStack::new(vec![Route::Home]);
    let video = VideoPlayerController::withBackend(Box::new(MockVideoBackend::new(
        480, 270, 20_000_000, 600,
    )));
    video.initialize();
    video.play();
    let videoUi = VideoUi::new(video);
    let navUi = NavUi::new();

    let env = PageEnv {
        page,
        windowSize,
        dark,
        palette,
        actionCount,
        video: videoUi.clone(),
        nav: navUi.clone(),
        navStack,
    };

    let dockSession = mutableStateOf(None::<DockSession>);
    let app = App {
        env,
        dockSession,
        openMenu,
        mainWindow,
        modalWindow,
        modalCloseHovered,
        modalClosePressed,
        navCounter,
        hostActions,
        maximized,
        videoPage: indexByName("Video"),
        navPage: indexByName("Navigation 3"),
    };
    app
}

/// 创建默认配置的平台无关应用根。
pub fn createAppRoot() -> StoryAppRoot {
    StoryAppRoot { app: createApp(StoryAppConfig::default()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_root_creates_shared_handles() {
        let root = createAppRoot();
        // 默认页 = Animation 演示页（便于直测动画）。
        assert_eq!(root.app.env.page.get(), indexByName("Animation"));
        assert_eq!(root.app.env.actionCount.get(), 0);
    }

    #[test]
    fn app_config_controls_initial_theme_and_size() {
        let app = createApp(StoryAppConfig { dark: true, windowSize: (1080.0, 760.0) });
        assert!(app.env.dark.get());
        assert_eq!(app.env.windowSize.get(), (1080.0, 760.0));
        assert_eq!(app.videoPage, indexByName("Video"));
        assert_eq!(app.navPage, indexByName("Navigation 3"));
    }
}
