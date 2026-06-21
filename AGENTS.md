# rustmp 工程约定（供 AI 助手与新人参考）

## 项目定位

用 Rust 重写 Kotlin Multiplatform Compose 核心（对齐 Jetpack Compose 架构），
渲染栈为 **winit 0.30 + valo 0.27（类 Impeller）+ wgpu 30**。

- Kotlin 参照：`/work/opensrc/compose-multiplatform-core`
- Rust 参照：`/work/study/compose-rs`

## Workspace

| Crate | 职责 |
| --- | --- |
| `rustmp-runtime`（lib `rustmp_runtime`） | 运行时：`Composer` / `Changed` / restart group / Slot / 状态 / Effects / CompositionLocal / Composition+Recomposer / `DrawCmd` |
| `rustmp-foundation`（lib `rustmp_foundation`） | Foundation 算法层：snap / velocity / mutator / interval / pager / scroll / shape / border / modifier / interaction / lazy_layout |
| `rustmp-macros`（lib `rustmp_macros`） | `#[composable]`、`rustmp_call!`、`rustmp_call_default!`、`Compose!`、`stable!`、`#[derive(Stable)]` |
| `rustmp-ui`（lib `rustmp_ui`） | compose/ui 基础 API：unit/geometry/graphics/text/layout/semantics/pointer/focus/window/backhandler/modifier-node + `InputActions` 输入事件模型 |
| `rustmp-animation`（lib `rustmp_animation`） | 动画层：`core`（easing/spec/vector/vectorized/spring/spline/decay/animation/animatable/transition/animateAsState/infinite）+ `driver`（帧驱动）+ 组合层（EnterExitTransition / AnimatedVisibility / Crossfade / AnimatedContent / bounds / fling / shared_transition） |
| `rustmp-material3`（lib `rustmp_material3`） | Material3：ColorScheme/Typography/Shapes 主题、Text/Button/Card/Surface/选择/进度/输入/导航/反馈/数据控件；`charts` 统一图表层；`material2` 兼容 M2 独有控件 |
| `rustmp-platform`（lib `rustmp_platform`） | 跨平台渲染 / 帧驱动 / 单 Surface 宿主：winit 适配、字体与图像缓存、`WebBridge` / 原生入口 |
| `rustmp-desktop`（lib `rustmp_desktop`） | desktop 模板：winit 事件循环、多系统窗口、模态/非模态对话框、系统托盘（左键打开主窗、右键菜单）、valo 渲染 |
| `examples` | `story`：39 页 / 8 分组的 VS2022 停靠工作区示例（多窗口、模态、MVI、i18n、headless、platform_story） |

对外引用统一走门面：`rustmp::ui` / `rustmp::material3` / `rustmp::animation` / `rustmp::desktop`；不要在消费方直接写
`rustmp_ui` / `rustmp_material3` / `rustmp_animation` / `rustmp_desktop`。组件统一走 `rustmp::material3`。

## 命名约定（强约束）

- **对外 public 的名字采用 Java 命名**：
  - 类 / 类型 / 枚举 / trait：UpperCamelCase（`MutableState` / `Composer` / `WindowConfig`）。
  - 方法 / 函数 / 字段：lowerCamelCase（`composer.read(...)` / `sideEffect(...)` /
    `mutableStateOf(...)` / `windowConfig.title`）。
  - 常量：UPPER_SNAKE_CASE（`Changed::NONE` / `Changed::UNKNOWN`）。
  - Compose 组合函数沿用 Jetpack Compose 约定保留 PascalCase（`Text` / `Panel` /
    `TextField` / `CompositionLocalProvider` / `Root`）。
- 私有实现细节、局部变量、模块名沿用 Rust 的 snake_case。
- 外部 crate 的 API（std / syn / winit / valo / proc-macro2）保留原生名称，不做转换。
- 各库 crate 顶部保留 `#![allow(non_snake_case)]`（组合函数/类型用 Pascal）。
- 宏名保持 snake_case：`rustmp_call!` / `rustmp_call_default!` / `stable!`；块宏为 `Compose!` / `ComposeWith!`。

## 宏模型

- `#[composable]` 给组合函数注入隐藏的 `Composer` / `Changed`，并生成 `__rustmp_call` 隐藏入口。
- **调用方不传 composer**：当前实现从隐式运行时上下文取当前 Composer；去全局化目标是把该上下文显式挂到 `ComposeContext` / 宿主状态容器，不再依赖任何 `thread_local` 或全局变量。
- **`content` 必须是最后一个参数**：宏层编译期校验（`rustmp-macros` 内有对应单测）。
- 宏层同时禁止**多个** `impl Fn*()` 参数：任何闭包型参数都必须是唯一且位于最后。
  多槽位控件（Scaffold / BackdropScaffold / HoverCard 等）把非末尾槽位写成
  `Box<dyn FnOnce()>`，最后一个仍用 `impl FnOnce()`。`Box<dyn FnOnce()>` 默认 `'static`，
  捕获坐标等局部变量时必须 `move`。
- 组合函数允许无参（如 `#[composable] fn Marker()`）；公开组合函数 `X` 只做参数转发，实现落在 `XxxImpl`。
- 块级组合 `Compose! { ... }` 自动改写为 `rustmp_call!`。

## 运行时模型

- 唯一保留的 `thread_local` 是基础设施 `RUNTIME`（承载 `RuntimeData` 与各扩展槽），多窗口按 `WindowId` 隔离；业务/控件状态不得再声明 thread_local 或全局静态变量。去全局化下一阶段目标是把该容器并入 `ComposeContext` / 宿主状态容器。
- `Composer` 是 Copy 句柄；`currentComposer()` 取当前组合上下文。
- **restart group**：身份为 `(窗口, 作用域, 调用点)`；组内捕获节点、绘制命令、
  remember 槽与状态读取依赖；`Changed == 0` 且未失效时跳过函数体并回放。
- 状态读写：`MutableState::get/set/update`；读取登记当前 restart group 为读者，
  写入只标脏读者并沿父链向上传播（祖先必须重跑才能抵达子组）。
- `MutableState::setIfChanged`（`T: Clone + PartialEq`）：等值写入跳过标脏。**组合期回填
  测量值 / 几何快照必须走它**，否则形成「重组 → 写状态 → 再重组」自持循环（曾导致
  release 空闲 CPU 满载、RSS 每秒增长数百 MB）。
- remember 槽：全局 `remember` / `rememberWithKeys`，按 `(窗口, 作用域, 位置)` 存储。
- Effects：`sideEffect`（重组后执行）、`disposableEffect` / `disposableEffectUnit`
  （keys 变化或作用域销毁时清理）、`launchedEffect`（keys 绑定的任务，keys 变化时取消旧任务）。
- CompositionLocal：`compositionLocalOf`（动态，可被 provider 覆盖）/ `staticCompositionLocalOf`
  （静态，不可覆盖）/ `currentLocal`（读取）/ `CompositionLocalProvider`（提供）。
- Composition/Recomposer：`Composition` 持有窗口内容，`Recomposer` 按失效状态驱动定向重组；
  desktop 模板内部已持有 `Recomposer`。
- Foundation（`rustmp-foundation/src`）：对齐 `androidx.compose.foundation` 的纯算法层，
  含 `snap` / `velocity` / `mutator` / `interval` / `pager` / `scroll` 六个基础子模块；
  状态用 `MutableState`，不含协程/平台 UI 依赖。对外通过 `rustmp_foundation::*` 引用。
- Runtime 扩展（`rustmp-runtime/src/runtime/`）：`derived`（派生状态）、`collections`（集合状态）、
  `applier`（节点树变更）、`slot_table`（分组槽位）、`keys`（显式 key）、
  `snapshots`（单线程 Snapshot 事务）、`produce_state`（同步 producer 状态）；
  CompositionLocal 前值按调用点存储以支持嵌套 provider。以上均从 prelude 导出。
- Foundation 扩展（`rustmp-foundation/src/`）：`shape`（角尺寸/圆角 outline）、
  `border`（stroke 几何）、`modifier`（Modifier 链与 padding/size/background/border 解析）、
  `interaction`（InteractionSource 事件模型与 collectIsXxxAsState 同步近似）、
  `lazy_layout`（LazyListLayoutInfo / LazyListItemInfo 的纯计算布局器）。
- Material3（`rustmp-material3/src/`）：`theme`（ColorScheme/Typography/Shapes/MaterialTheme
  与 CompositionLocal）、`text`、`buttons`、`containers`、`selection`、`progress`、
  `field`（TextField/TextFieldHost，`InputActions` re-export `rustmp_ui`）、`feedback`、
  `navigation`、`data`、`basic`、`ribbon`、`scrollbar`；组件签名统一 `(…, enabled, interactionSource)`，
  配色取 `currentColorScheme()`，交互态经事件流近似；
  交互态来自 `rustmp_foundation::MutableInteractionSource`，外观由 DrawCmd 近似。
- `charts/` 是统一图表层：`data`（图型 / 数据 / 选项）、`scales`（比例尺与刻度）、
  `chart`（`Chart` 绘制引擎）、`bar_chart`（轻量 `BarChart`）；`BarChart` 不再放 `data/`。
- `material2/` 补齐 M2 有而 M3 无的控件与状态机：`SwipeableState` / `ThresholdConfig` /
  `ResistanceConfig`、`BottomNavigation`、`ModalDrawer` / `BottomDrawer`、
  `ModalBottomSheetLayout` / `BottomSheetScaffold`、`Scaffold` / `BackdropScaffold`、
  `SwipeToDismiss`、`PullRefreshIndicator`、`BadgedBox`、`DropdownMenu` 及 M2 形态差异项。
  **主题一律复用 material3 的 `ColorScheme` / `Typography` / `Shapes`**，不移植 M2 的
  `Colors` / 内容强调 alpha（ContentAlpha）/ elevation overlay 体系。
- 通用控件对齐 compose-rs：新增控件放进对应功能模块的独立文件并在该模块 `mod.rs` 导出；
  根 `lib.rs` 与 `prelude` 已扁平导出各模块，无需为同名控件改门面。
  交互由控件内部经 `EventModifier::clickable/hoverable/pointerInput` 或
  `Composer::registerPointer` 自登记；需要时钟的控件（Spinner / Shimmer）接外部 `phase`，不自建时钟。
- UI 基础层（`rustmp-ui/src/`）：`unit` / `geometry` / `graphics` / `text` / `layout` /
  `modifier`（UiModifier + Modifier.Node）/ `semantics` / `pointer` / `focus` / `window` /
  `backhandler`，统一从 `rustmp::ui::prelude` 导出；Canvas/Path/协程挂起 API 不在本层实现。
- Animation（`rustmp-animation/src/`）：`core` 对齐 `androidx.compose.animation.core`（纯算法 +
  规格 + 可动画状态机），顶层对齐 `androidx.compose.animation`（进出过渡、`AnimatedVisibility` /
  `Crossfade` / `AnimatedContent` / `animateContentSize` / `SharedTransition` 近似层）；
  对外统一从 `rustmp_animation::prelude`（即 `rustmp::animation::prelude`）导出。
- 帧驱动：不引入协程/内部时钟，等价于 Kotlin 的 `MonotonicFrameClock`。渲染循环每帧调用一次
  `driver::animationFrame(nanos)`，动画通过 `onAnimationFrame` / `advanceFrames` 注册逐帧推进；
  `Animatable::animateTo` / `animate*AsState` / `Transition` / `InfiniteTransition` 均靠该入口推进。
  时间基准受 `setDurationScale` 影响（测试里设为 1.0）。
- 帧计数约定：首帧只用于确定动画起始时间（playTime == 0），因此连续 `n` 帧后的播放时间为
  `(n - 1) * 帧步长`；测试里按此断言插值比例。
- 槽位隔离：`#[composable]` 在**有返回值**时不新建 restart group，故动画层的多条目与宿主共用一维
  扁平 remember/effect 游标。`rustmp-animation/src/slots.rs` 的 `inSlotScope(key, body)`（基于
  `Composer::childScope`）为每个条目派生独立作用域；新增「条目数量可变」的组合层 API 时必须套用。

## 其它约定
- 除非是 Composable 函数，尽可能不要出现全局函数；不要出现业务/控件层 thread_local 或全局变量。
  跨组合共享数据挂运行时状态容器（`MutableState` / `CompositionLocal` / `runtime::extension` 槽），
  按 KMP 方式通过组合上下文传递；不要用全局 setter 覆盖来绕过失效 / 传播问题。
  已取消 `ExtCell` / `ExtRefCell` 及所有上层静态单元；唯一基础设施例外是 `RUNTIME`。
- `CompositionLocal` 的分配每次都产生新句柄，句柄必须缓存；主题 / 语义 local 句柄以
  `Default + extension::<T>()` 形式挂在 `RuntimeData.extensions`，跨 `ComposeContext::new()` 保留，
  但不再放进 thread_local。
- 动画帧驱动、时长缩放、图像缓存、快照事务、文本测量器、平台状态 / 工厂、视频后端注册表、
  导航返回栈、story 宿主动作表等进程级状态都统一走 `runtime::extension`；动画子 token 用
  `Rc` 指针身份 / 稳定组合 key 派生，fling 样条表改为编译期 `const`，不再使用全局计数器或 `OnceLock`。
- 交互功能尽可能由控件内部自洽：点击 / 键盘 / 拖拽 / 滚轮在控件内经 `EventModifier`
  或 `Composer::register*` 登记；宿主只转发原始事件与执行原生副作用。
- story 页面由 `examples/story/pages/mod.rs` 的 `PAGES` / `GROUPS` 表驱动：
  新增页要同步更新契约测试（`PAGE_COUNT` / 页名 / 分组）与 `story_i18n`；
  中文原文出现在 `ENTRIES` 时必须在 `EN_OVERRIDES` 里补英文说法。
- story 默认打开页是「Animation」（`indexByName("Animation")`，契约测试锁定 index 37），
  用于 CPU/RSS 基准测试；动画页帧率随显示器刷新率对齐（`driver::setFrameInterval`，
  由 desktop 启动时读 `refresh_rate_millihertz` 设置，上限 1/90），性能优化靠每演示独立
  restart group + Rc<DrawCmd>，不降帧率。

## 已知坑

- effect 槽位按**调用点**定位（与 compose group key 一致）：同一组合函数必须从同一个
  调用点进入，否则视为不同 effect 实例（旧实例会被清理）。
- 被跳过的 restart group（未重跑）里的 effect 仍然存活；窗口销毁时全部清理。
- 静态 local 的 `provide` 会被忽略（保持默认值）。
- 宏层不得改写外部 crate 的 Rust 命名（std/syn/winit/valo 的方法名保持原样）。
- 系统托盘：GTK 后端（Linux / BSD）走 `ksni` / StatusNotifierItem，直接接收左键 `Activate`
  与右键菜单；Windows/macOS 走 `tray-icon`。不要再用 `tray-icon` 在 GTK 后端做托盘，它不发出
  `TrayIconEvent::Click`，左键无法直接打开主窗。托盘不可用时降级为普通窗口。
- 托盘恢复窗口：X11 的 map 是异步的，托盘后台线程里直接 `focus_window()` 会被 WM 忽略；
  必须 `set_visible(true)` 后延迟到下一轮事件再发送 EWMH `_NET_ACTIVE_WINDOW`（`x11rb`），
  同时 `invalidateAll(id)` 强制整窗重组、并调用   `GpuRenderer::invalidateFrameCache()` 清掉
  命令指纹缓存（surface 重建后缓存命中会跳过提交，显示旧帧 / 背景应用）。Wayland 仍用 winit 聚焦。
  托盘隐藏/恢复作用于**所有**窗口：`trayHidden` 标志让隐藏期间新建的窗口也保持隐藏，恢复时全部显示；
  只有主窗口参与置前/聚焦；模态/子窗口始终保持普通层级，不得使用 `WindowLevel::AlwaysOnTop`。
  恢复后必须重新配置已有 surface（`surface.resize`）、清渲染帧缓存、
  连续多帧强制提交（每个 `RedrawRequested` 都提交一次），否则 X11 下窗口虽映射在最上层但像素仍是后面的应用；
  恢复帧结束后全部窗口回到普通层级。必要时用 wmctrl/xdotool 补一次 WM 认可的激活。
  模态窗口在 X11 下同步 `WM_TRANSIENT_FOR` / `_NET_WM_STATE_MODAL`，父窗口暂时 `SKIP_TASKBAR`；
  模态关闭后由 `syncModalTaskbarState()` 恢复父窗口任务栏状态。
- 子作用域（`Composer::childScope`）的 `remember` 条目不会随该作用域离开组合而回收
  （`effects::end_pass` 只回收 effect）；这是可接受的内存增长，但不要用随机/无界 key 派生子作用域。
- `childScope` 同时改变 `scope` 与 `site`，因此 `effects::end_pass` 必须沿 `scope_owners` 父链
  回溯判断宿主 restart group 是否被跳过，否则被跳过组内的子作用域 effect 会被误 dispose。
- 跨重组存活的共享对象（如 `SharedTransitionScope`）不能在复用时 `dispose()`，只在整个作用域
  离开组合时一次性释清；条目/站点的增删由各自的 `DisposableEffect` 负责。
- 动画层的 `EnterExitTransition` 产出变换数据（`EnterExitTransform`）而非 `Modifier`；渲染需由
  消费方自行施加 alpha/scale/offset。`SharedTransition` 的边界由调用方回报（无 `LayoutCoordinates`）。
- `ComposeContext::new()` 会重置 runtime arena（保留 local id）。**测试里新建 `MutableState` /
  `MutableInteractionSource` 必须在 `new()` 之后**；`render` 辅助函数内部若再 `new()`，
  外部创建的状态句柄会失效并 panic `state id out of range or wrong type`。
  带外部状态 / 命中表的测试用 `renderOn(window, ...)`，不要自建 context。
- 帧循环必须失效驱动：`ControlFlow::Wait` / `WaitUntil`，**不要 `Poll`**；宿主用
  `takeRedrawRequests` / `takeAnimFramesRequest` / `takeWakeDelay` 决定何时重绘。
  valo `surface.acquire()` 返回 `Refused::{Timeout, Occluded, Lost}` 时不得 panic：
  `Timeout/Occluded` 保留未渲染标记等下一次，`Lost` 需重建 surface。
- `GpuRenderer::render` 返回 `Result<(), Refused>`，并做命令指纹缓存
  （`cmdHash` + frame cache）、段落缓存有界（`PARA_CACHE_LIMIT`）；绘制命令取放走
  `takeDrawCommands` / `putDrawCommands` 避免每帧 clone（现为 `Vec<Rc<DrawCmd>>`，组合 /
  GroupCapture / 回放共享 Rc，零深拷贝）。每帧 recompose 会 `node_labels.clear()`（NodeId 保持
  单调递增）；`GpuRenderer::invalidateFrameCache()` 在托盘恢复等场景必须调用。
- 协程（`rustmp-runtime/src/runtime/coroutines.rs`，合并原 tasks/async_rt）：单文件承载
  主线程任务泵（`spawnTask` / `drainTasks` / `LaunchedEffect` 底座）、执行器接入与
  Kotlin 协程面。业务层用 `rememberCoroutineScope()` + `scope.launch(|ctx| async move { … })` /
  `scope.asyncTask(..)`（`deferred.await`，None = 取消）/ `scope.cancel()` 结构化取消；
  协程体内 `ctx.isActive()` 协作式检查取消、`ctx.delay(d).await` 挂起。
  异步执行器 feature：`rustmp-runtime` feature
  `spawnBlockingCancellable` / `CancelToken` / `wakeMain`。
  Future 本体永远只在 GUI 主线程 poll（RUNTIME arena 非 Send）；外部执行器只负责
  「何时就绪」：tokio 定时器在后台 worker 上运行，到期置位完成标志并经 `MainWake`
  waker → `setMainWakeHook`（desktop 注入 `EventLoopProxy::send_event`）→
  `onUserEvent` 泵帧 → `performFrame` 排空任务。后台回投走
  `postMainFromThread`（Send 闭包，线程安全队列 + 唤醒钩子），由 `drainMainTasks`
  在重组前排空。不要在主线程 poll tokio 的 `Sleep` / 不要让 tokio `Runtime` 随
  主线程 TLS 析构 drop（TimerEntry / runtime drop 在 TLS 销毁期会 abort）；
  tokio 句柄挂 runtime 扩展槽并 `mem::forget` runtime（进程级基础设施例外）。
  零依赖默认路径不变：主线程任务池每帧 poll + 墙钟 `registerWake` 定点唤醒。
- `#[composable]` 组合函数不能每帧无条件 `mutableStateOf` 或构造持有状态的
  `XxxState::new(...)`（arena 线性增长）；状态句柄用 `remember(...)` 记住。

## 常用命令

```bash
cargo build --workspace            # 必须零告警
cargo check --workspace --all-targets  # 全目标零告警
cargo test --workspace --tests     # 全量测试
cargo test -p rustmp-material3 --lib  # 组件层单测
cargo test -p rustmp-animation     # 动画层测试（core_specs/animatable_driver/composition_layers/bounds_shared）
cargo check -p examples --example story # 示例编译
cargo check -p examples --target aarch64-linux-android # 移动端交叉检查
cargo run -p examples --bin story-headless  # 无头自测
cargo run -p examples --example story   # 桌面示例（DISPLAY 需可用）
```
