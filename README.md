# rustmp

用 Rust 重新实现 Kotlin Multiplatform Compose 核心（严格对齐 Jetpack Compose 架构），
渲染栈：**winit 0.30 + valo 0.27（类 Impeller 引擎）+ wgpu 30**。

参考实现：

- Kotlin：`/work/opensrc/compose-multiplatform-core`
- Rust 参照：`/work/study/compose-rs`

## 截图预览

story 示例（VS2022 停靠工作区，39 页 / 8 分组）的三种主题外观：

**亮色**

![light](screen/light.png)

**暗色**

![dark](screen/dark.png)

**液态玻璃**

![glass](screen/glass.png)

> 运行 `cargo run -p examples --example story` 可实时体验：左侧「解决方案资源管理器」
> 切页、拖标签停靠、双击标签最大化、右键标签打开菜单、标题栏外观按钮切换主题。

## Workspace

| Crate | 职责 |
| --- | --- |
| `rustmp-runtime` (lib `rustmp_runtime`) | 运行时：`Composer` / `Changed` / restart group / Slot / 状态 / Effects / CompositionLocal / Composition+Recomposer / DrawCmd |
| `rustmp-foundation` (lib `rustmp_foundation`) | Foundation 算法层：snap / velocity / mutator / interval / pager / scroll / shape / border / modifier / interaction / lazy_layout |
| `rustmp-macros` (lib `rustmp_macros`) | `#[composable]`、`rustmp_call!`、`rustmp_call_default!`、`Compose!`、`stable!`、`#[derive(Stable)]` |
| `rustmp-ui` (lib `rustmp_ui`) | compose/ui 基础 API（unit/geometry/graphics/text/layout/semantics/pointer/focus/window/backhandler/modifier-node）与 `InputActions` 输入事件模型 |
| `rustmp-animation` (lib `rustmp_animation`) | 动画层：`animation.core`（easing / spec / vectorized / spring / decay / Animatable / Transition / animate*AsState）+ `AnimatedVisibility` / `Crossfade` / `AnimatedContent` / `animateContentSize` / `SharedTransition` |
| `rustmp-material3` (lib `rustmp_material3`) | Material3 主题（ColorScheme/Typography/Shapes）与组件层（Text/Button/Card/选择/进度/输入/导航/反馈/数据控件）、`charts` 统一图表层、`material2` 兼容控件 |
| `rustmp-platform` (lib `rustmp_platform`) | 跨平台渲染 / 帧驱动 / 单 Surface 宿主（winit 适配、字体与图像缓存） |
| `rustmp-desktop` (lib `rustmp_desktop`) | desktop 模板：winit 事件循环、多系统窗口、模态/非模态对话框、valo 渲染 |
| `examples` | `story`：39 页 / 8 分组的 VS2022 停靠工作区示例（多窗口、模态、MVI、i18n、headless） |

对外统一通过 `rustmp` 门面引用各层：`rustmp::ui`、`rustmp::material3`、`rustmp::animation`、`rustmp::desktop`
（不再直接写 `rustmp_ui` / `rustmp_material3` / `rustmp_animation` / `rustmp_desktop`）。

## 命名约定（Java 命名）

- 类 / 类型 / 枚举 / trait：**UpperCamelCase**（`MutableState` / `Composer` / `ComposeContext` / `WindowConfig`）。
- 方法 / 函数 / 字段：**lowerCamelCase**（`composer.read(...)` / `mutableStateOf(...)` /
  `sideEffect(...)` / `windowConfig.title`）。
- 常量：**UPPER_SNAKE_CASE**（`Changed::NONE` / `Changed::UNKNOWN`）。
- Compose 组合函数沿用 Jetpack Compose 约定保留 PascalCase（`Text` / `Panel` / `TextField` /
  `CompositionLocalProvider` / `Root`）。
- 私有实现细节、局部变量、模块名沿用 Rust 的 snake_case；外部 crate API 保留原生名称。

## 宏模型（调用方不写 composer）

- `#[composable]`：给组合函数注入隐藏的 `Composer` / `Changed`；`content` 必须是**最后一个参数**。
  宏禁止多个 `impl Fn*()` 参数：多槽位控件用 `Box<dyn FnOnce()>` 表达非末尾槽位
  （闭包捕获局部变量需 `move`）。
- 组合函数的**调用方不需要传 composer**：

```rust
#[composable]
fn Counter(label: &'static str, count: MutableState<i32>) {
    let n = composer.read(count);             // composer 由宏注入
    rustmp_call!(Label, format!("{label}:{n}")); // 调用点也不用传 composer
}

#[composable]
fn Panel(content: impl FnOnce()) {            // content 永远在最后
    content();
}
```

- 块级组合：`Compose! { Counter("count", state); }` 自动改写为 `rustmp_call!`。
- 稳定值参与 changed 比较：`rustmp_call!(Foo, stable!(value), other)`。
- 尾部默认参数：`#[composable(default(count = 1))]` + `rustmp_call_default!(Foo, ...)`。

## 运行时

- runtime 状态位于 `thread_local`，多窗口状态按 `WindowId` 隔离。
- `ComposeContext` 是 runtime 句柄：`createWindow` / `createState` / `createLocal` / `recompose`。
- 重组闭环：`restart group` 捕获并回放节点、绘制命令、remember 槽与状态依赖；
  状态变化只标脏读到它的组。

### 全局 remember

组合函数体内可直接调用全局 `remember`，无需持有 Composer：

```rust
#[composable]
fn Counter(label: &'static str, count: MutableState<i32>) {
    let cached = remember(|| expensive_init());            // 槽位复用，跨重组不重算
    let keyed = rememberWithKeys(&[count.get()], || reinit()); // keys 变化时重新初始化
}
```

- 槽位按 `(窗口, 作用域, 位置)` 存储，跨重组复用、随作用域销毁而释放。
- `rememberWithKeys` 的 keys 变化时该槽位重新初始化（对齐 compose 的 `keyed remember`）。

### Kotlin 风格状态与 Effects

```rust
// 状态：mutableStateOf + get/set/update（读取登记依赖，写入精确标脏）
let count = mutableStateOf(0);
count.set(1);
count.update(|value| *value += 1);

// 副作用：组合体内直接调用，无需持有 Composer
sideEffect(|| log("组合已应用"));
disposableEffect(&[key], || Box::new(move || cleanup()) as Box<dyn FnOnce()>);
let task = launchedEffect(&[key], |task| { /* 任务体，可用 isTaskCancelled(task) */ });
```

- effect 槽位按 `(窗口, 作用域, 调用点, 序号)` 定位，与 compose 的 group key 一致：
  同一组合函数必须从**同一个调用点**进入，否则视为不同 effect 实例。
- keys 不变时复用旧 effect（副作用体不重跑）；keys 变化时先销毁旧 effect
  （执行清理 / 取消任务）再启动新的。
- 被跳过的 restart group（未重跑）里的 effect 仍然存活；窗口销毁时全部清理。

### CompositionLocal

```rust
let local = compositionLocalOf(7);            // 可被局部覆盖
let fixed = staticCompositionLocalOf(1);     // 静态：不可被覆盖

rustmp_call!(CompositionLocalProvider, local, 42, || {
    rustmp_call!(Reader, local);   // 内部 currentLocal(local) 读到 42
});
```

- 动态 local 的读取会登记依赖：provider 的值变化时精确标脏读取它的组。
- 静态 local 的读取不登记依赖，且不会被 provider 覆盖。

### 组件：Button 家族（material3）

`rustmp::material3` 提供主题化组件：配色取自 `MaterialTheme` 的 `ColorScheme`，
交互态经 `MutableInteractionSource` 事件流驱动（注入 hover/press/focus 事件，
组件内以 `collectIsXxxAsState` 同步近似推导 state layer 颜色），文字样式取
`Typography.labelLarge`；外观仍由 `DrawCmd::{RRect, Text}` 组合。

```rust
use rustmp::material3::prelude::*;
use rustmp::material3::foundation::Offset;

let hover = mutableInteractionSourceOf();     // 由事件处理器注入交互事件
hover.enterHover();
FilledButton(10.0, 20.0, 140.0, 44.0, "OK".to_string(), true, hover, Modifier::default());
OutlinedButton(160.0, 20.0, 140.0, 44.0, "Cancel".to_string(), true, mutableInteractionSourceOf(), Modifier::default());
let checked = mutableStateOf(false);          // 由外部事件处理器翻转
Switch(320.0, 20.0, 52.0, 28.0, checked, true, mutableInteractionSourceOf(), Modifier::default());
```

- 动作按钮：`Button`（可配 `ButtonColors` / shape）、`FilledButton`、`FilledTonalButton`、
  `OutlinedButton`、`TextButton`、`ElevatedButton`、`IconButton`、`FloatingActionButton`、
  `ExtendedFloatingActionButton`。
- 选择按钮：`ToggleButton`、`Checkbox`、`RadioButton`、`Switch`（选中态由外部 `MutableState<bool>` 持有）。
- 文本/面板/输入：`Text(text, x, y, TextStyle)`、`Panel`（Surface 的参数式近似）、
  `TextField` / `TextFieldHost`（输入收敛为 `InputActions`）。
- 阶段 18 起组件层归位 material3：`rustmp::ui` 只保留 compose/ui 基础 API；
  旧参数式 `ButtonInteraction` / `ButtonStyle` / `hitTest` 已删除。
- story 的按钮 / 菜单点击经 `EventModifier` 自登记，业务动作通过 `postAppAction`
  投递到 desktop 宿主；键盘走 MVI `Intent → reduce → 状态补丁 + 副作用`。
- 按 `4` 可在 story 示例的 Buttons 页查看所有变体与交互态；`Showcase` 分组展示
  参考 compose-rs 补齐的控件与 `material2` 控件。

### 组件目录与新增控件

`rustmp::material3::prelude::*` 是消费方唯一入口。除上表的基础控件外，按功能目录组织：

- `basic`：`InkWell`、`Label` / `CenteredLabel`、`RichText` / `TextSpan`、`CodeBlock`、
  `SettingsSection` / `SettingsItem`、`Chip` 族、`Avatar` 族、`Kbd`、`Link`、`SearchBar` 等。
- `feedback` / `navigation` / `data`：`Tooltip`、`Popover`、`HoverCard`、`Spinner`、
  `ShimmerPlaceholder`、`Carousel` / `PageIndicator`、`ExpansionTile`、`SearchableList`、
  `DataTable`、`TreeView`、`Stepper` 等。
- `charts`：统一图表层（`data` / `scales` / `chart` / `bar_chart`），`Chart` 支持 21 种图型，
  轻量 `BarChart` 也归在此层。
- `material2`：M2 有而 M3 无的控件（`SwipeableState` 家族、`BottomNavigation`、`ModalDrawer` /
  `BottomDrawer`、`ModalBottomSheetLayout` / `BottomSheetScaffold`、`Scaffold` /
  `BackdropScaffold`、`SwipeToDismiss`、`PullRefreshIndicator`、`BadgedBox`、`DropdownMenu` 等）。
  **主题统一复用 material3 的 `ColorScheme` / `Typography` / `Shapes`**，不引入 M2 的
  `Colors` / 内容强调 alpha / elevation overlay 体系。

新建控件放进对应功能目录的独立文件，并在该目录 `mod.rs` 导出；根 `lib.rs` 与 `prelude`
已扁平导出各目录。点击 / 悬停 / 拖拽等交互由控件内部经 `EventModifier` 或
`Composer::register*` 自登记，宿主只转发原始事件。

### Composition + Recomposer

```rust
let mut recomposer = Recomposer::new(context);
recomposer.compose(window, || { Compose! { Counter(count); } });

state.set(1);                      // 写入精确标脏读到它的组
recomposer.hasPendingWork();       // true
recomposer.recomposePending();     // 重组失效窗口，返回重组数量
```

- 失效沿 restart group 父链向上传播：祖先必须重跑才能再次抵达子组。
- desktop 模板内部已持有 `Recomposer`：窗口内容由 `Composition` 管理，
  `RedrawRequested` 时重组对应窗口。

## 动画层

对齐 `compose/animation`，**不引入协程**：渲染循环每帧调用一次 `driver::animationFrame(nanos)`，
在飞动画由该入口逐帧推进。

```rust
use rustmp::animation::prelude::*;
use rustmp::prelude::{composable, rustmp_call};

#[composable]
fn Demo(visible: bool, page: i32, natural: IntSize) {
    // 1) 组合期动画：目标变化即自动启动，由 animationFrame 逐帧推进
    let alpha = animateFloatAsState(1.0);                    // 默认弹簧
    let size = animateIntSizeAsStateWith(
        natural,
        tween::<IntSize>(500, 0, LINEAR_EASING),
        "size",
        None,
    );

    // 2) 进出过渡：内容闭包拿到 scope 与 handle，handle 产出本帧变换数据
    AnimatedVisibilityOf(
        visible,
        fadeIn(tween(500, 0, LINEAR_EASING), 0.0),
        fadeOut(tween(500, 0, LINEAR_EASING), 0.0),
        "vis",
        |scope, handle| {
            let transform = handle.transform(size.value(), None); // alpha/scale/offset/clip
            let _ = scope;
            rustmp_call!(Label, format!("alpha {}", transform.alpha));
        },
    );

    // 3) 交叉淡入淡出：读取每个在册状态的本帧 alpha，由消费方叠加渲染
    let crossfade = Crossfade(page, tween::<f32>(500, 0, LINEAR_EASING), "cross");
    for entry in crossfade.entries() {
        let _ = (entry.key, entry.alpha);
    }
}

// 4) 帧驱动：渲染循环每帧调一次；测试里手动推进
setDurationScale(1.0);
animationFrame(1_000_000_000);
```

- `core` 与 Kotlin 同名对齐：`Easing` / `tween` / `spring` / `keyframes` / `repeatable` /
  `VectorizedAnimationSpec` / `SpringSimulation` / `Animatable` / `Transition` /
  `MutableTransitionState` / `InfiniteTransition` / `DeferredTargetAnimation`。
- 组合层入口：`AnimatedVisibility`（含 Row/Column/Transition 变体与 `animateEnterExit`）、
  `Crossfade`、`AnimatedContent` + `ContentTransform` + `togetherWith`、`animateContentSize` /
  `animateBounds`、`SharedTransitionLayout`（近似层）、`splineBasedDecay` / `FlingCalculator`。
- `enter_exit` 产出 `EnterExitTransform` 数据（alpha / scale / offset / clip / veil），由消费方
  自行施加，对应 Kotlin 的 `graphicsLayer` + `LayoutModifierNode`。
- 首帧只用于确定动画起始时间，因此连续 `n` 帧后的播放时间为 `(n - 1) * 帧步长`。

## desktop 模板

> `DesktopApp::new()` 会重置 thread-local runtime（清空状态 arena）。
> 因此 `mutableStateOf` 必须在它**之后**调用，否则返回的状态 ID 会指向已废弃的 arena，
> 在读取时触发 `state id out of range or wrong type` panic。

```rust
let mut app = DesktopApp::new();
let page = mutableStateOf(PAGE_HELLO);
let counter = mutableStateOf(0_u32);

// 事件路由骨架已下沉 desktop：窗口不再传 window_handler，
// 只注册领域事件组件（实现 WindowEventComponent）。
let main = app.openWindow(
    WindowConfig::new("rustmp story").size(880, 560),
    move || {
        Compose! {
            StoryPage(page, counter);
        }
    },
);
app.registerEventComponent(main, Box::new(ShellComponent::new(ctx.clone())));

// 系统窗口：非模态 / 模态，父窗口在模态窗口存在期间不再接收输入
app.openWindow(WindowConfig::dialog("dialog", main).size(460, 300), content);
app.openWindow(WindowConfig::modal("modal", main).size(460, 280), content);
```

绘制链路：`组合 → DrawCmd → valo DisplayList → wgpu surface`。

## 运行 story

```bash
cargo run -p examples --example story
# 无头环境预开附加 / 模态窗口（截图验证）：
RUSTMP_STORY_EXTRA=1 RUSTMP_STORY_MODAL=1 cargo run -p examples --example story
# 不需要窗口的自测：
cargo run -p examples --bin story-headless
```

story 是整窗 VS2022 停靠工作区：左侧「解决方案资源管理器」按 8 个分组列出 39 页，
中间「文档」面板展示选中页，外围工具箱 / 输出 / 错误列表 / 属性面板，顶部标题栏 /
菜单 / ribbon、底部状态栏。`Showcase` 分组集中展示参考 compose-rs 补齐的控件与
`material2` 控件。页面表 `PAGES` / `GROUPS` 是侧栏、View 菜单与状态栏的唯一数据源。

快捷键：数字 `1`–`9` / `0` 切前 10 页 · `N` 新窗口 · `M` 模态 · `Esc` 关菜单 / 退模态 /
取消拖拽 · 上下方向键按侧栏顺序切页；Nav 页内 `D` 推详情、`A` 推对话框。

## 验证

```bash
cargo build --workspace                      # 必须零告警
cargo check --workspace --all-targets        # 全目标零告警
cargo test --workspace --tests               # 全量测试
cargo test -p rustmp-material3 --lib         # 组件层单测
cargo check -p examples --example story      # 示例编译
cargo check -p examples --target aarch64-linux-android  # 移动端交叉检查
```

更详细的工程约定（状态归属、`#[composable]` 限制、已知坑）见 `AGENTS.md`。
