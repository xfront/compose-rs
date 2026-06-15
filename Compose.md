# Jetpack Compose 模块分层深度拆解

> 从「7 个 Maven 组」到「每层内部核心机制」的完整关系图与原理说明
> 依据：Android 官方架构层文档、阶段文档、API 参考及社区深度剖析整理

---

## 0. 一句话总览

Compose **不是单体框架**，而是一个**自下而上的分层堆栈**：上层基于下层公共 API 构建，下层绝不反向依赖上层。你可以随时「降级」到更低的层换取更大的控制力。

```
┌──────────────────────────────────────────────────────────┐
│  ④ material3 / material    设计系统组件（长什么样）          │
├──────────────────────────────────────────────────────────┤
│  ③ foundation              基础构建块（布局 / 交互）         │
├──────────────────────────────────────────────────────────┤
│  ② ui                      设备交互（测量 / 绘制 / 输入）     │
├──────────────────────────────────────────────────────────┤
│  ① runtime                 编程模型 & 状态（重组核心）        │
└──────────────────────────────────────────────────────────┘
   横切：animation（动画） · compiler（编译期插件，不进运行时树）
```

**依赖铁律**：`material3 → material → foundation → ui → runtime`，只能向下依赖。

---

## 1. 分层依赖关系图（含内部子模块）

```
                          ┌─────────────────────────────┐
                          │      compose.compiler        │  编译期插件
                          │  (改写 @Composable / 优化)    │  ── 不进运行时依赖树
                          └─────────────────────────────┘

 material3 ─────► material ─────► foundation ─────► ui ─────► runtime
    │                │                │              │            │
    │                │                │              │            └─ snapshot / slot table / recomposer
    │                │                │              └─ text / graphics / input / platform / tooling
    │                │                └─ layout / gesture / lazy / shape / contentScale
    │                └─ M2 组件 + M2 Theme
    └─ M3 组件 + M3 Theme + 动态配色

    ◄──────────────  animation（贯穿各层，被 ui/foundation/material 依赖）──────────────►
```

---

## 2. ① Runtime 层——编程模型与状态管理

**职责**：提供 Compose 运行时的基本组件，`remember`、`mutableStateOf`、`@Composable`、`SideEffect`。若你只需要「树管理」而不需要 UI，可直接基于这一层构建。

### 2.1 内部核心子系统

```
runtime
├── Snapshot 状态系统        ← 变更检测的核心
│   ├── SnapshotMutableState（value 的 get/set 挂钩读写记录）
│   ├── StateRecord 链表     （多版本并发读，写时复制）
│   └── 全局写计数 / 读集合   （记录"谁读了哪个 state"）
├── Slot Table 槽位表         ← 组合的"记忆"
│   ├── 以"组(group)"为单位存储每个 Composable 的参数/remember 值
│   └── 重组时做新旧参数比对，决定是否跳过
├── Recomposer 重组调度器     ← 决定"何时、重组谁"
│   ├── 收集 InvalidationScope（失效作用域）
│   ├── 同帧多次变更 → 合并(Coalescing)
│   └── 等待下一帧 → 执行重组
├── Composer / Applier       ← 把组合结果应用到节点树
│   └── AbstractApplier 把变更写入 LayoutNode 树
└── CompositionLocal         ← 隐式向下传值（主题、Context 等）
```

### 2.2 关键机制：一次状态变更如何走到 UI 更新

```
State 变更 (mutableStateOf.value = x)
   │
   ▼
Snapshot 检测：recordReadOf / recordWriteOf 记录读写
   │
   ▼
标记 InvalidationScope（编译器生成的"最小重组范围"）
   │
   ▼
Recomposer 调度
   ├── 同一帧内多次变更 ──► 合并(Coalescing) ──► 回到检测
   ▼
等待下一帧（Frame Synchronization）
   │
   ▼
执行 Recomposition
   ├── 遍历失效的 Scope
   ├── 重新执行 @Composable 函数
   ├── 更新 Slot Table（新旧参数比对）
   └── Applier 应用变更到 Node Tree
   │
   ▼
UI 渲染（进入 ui 层的 measure/layout/draw）
```

### 2.3 重组范围最小化原则

- **能被标记为 Invalid 的代码块**：必须是**非 inline、无返回值（返回 Unit）** 的 `@Composable` function/lambda。
- **为什么**：inline 会在编译期展开到调用处，找不到独立重组入口；有返回值的函数其返回值影响调用方，必须连同调用方一起重组。
- **范围最小化**：只有真正读取了 state 的代码块才参与重组，不依赖 state 的代码被跳过。
- 注意：参数表达式在调用处求值，所以最小重组范围常是「调用该 Composable 的 lambda」，而非 Composable 内部。

### 2.4 稳定性（Stability）与跳过

- 现代 Compose 默认开启 **Strong Skipping Mode**：
  - **不稳定参数** → 用实例相等 `===`（O(1) 指针比较），天然容易跳过；
  - **稳定参数**（基本类型、`@Stable`/`@Immutable`、全稳定属性类）→ 用结构相等 `.equals()`。
- **误区**：并非越多 `@Stable`/`@Immutable` 越好。对大集合/深嵌套模型强制结构比较，深 `equals()` 可能比重组函数体本身更慢。
- 诊断：`composer.changed(param)` 生成的 `$dirty` 决定是否 `skipToGroupEnd()`。

### 2.5 副作用 API（SideEffect 家族）

| API | 触发时机 | 用途 |
|---|---|---|
| `SideEffect` | 每次成功重组后 | 把 Compose 状态同步给外部对象 |
| `DisposableEffect` | 进入/离开组合 | 需要 `onDispose` 清理的副作用（生命周期） |
| `LaunchedEffect` | 进入组合时启协程 | 挂起任务、一次性协程 |
| `rememberUpdatedState` | — | 在长生命周期副作用里拿到最新值 |
| `derivedStateOf` / `computedStateOf` | 依赖变化时 | 派生状态，避免下游无效重组 |

---

## 3. ② UI 层——与设备交互的基础

**职责**：与设备交互所需的 Compose UI 基本组件，包括布局、绘制、输入。由多个子模块组成：`ui-text`、`ui-graphics`、`ui-tooling`、`ui-geometry`、`ui-platform` 等。核心概念：`LayoutNode`、`Modifier`、输入处理、自定义布局与绘制。

### 3.1 内部子模块

```
ui
├── ui-core / LayoutNode        ← 节点树的核心数据结构
│   ├── MeasurePolicy           （测量策略：measure + layout）
│   ├── Placeable / Measurable  （测量/放置抽象）
│   └── NodeChain               （Modifier 节点链）
├── ui-graphics                 ← 绘制
│   ├── Canvas / DrawScope
│   └── 图形、画笔、路径、颜色
├── ui-text                     ← 文本排版渲染（多行、选择、输入法）
├── ui-input                    ← 指针/手势/键盘/焦点输入处理
├── ui-platform                 ← Android 平台桥接（AndroidComposeView 等）
├── ui-tooling / ui-tooling-preview ← 预览与工具支持
└── ui-geometry / ui-unit       ← 几何与单位（IntOffset、Dp、Constraints）
```

### 3.2 UI 三阶段（渲染管线）

Compose 把一帧的 UI 生成严格拆成 3 个阶段，**状态在哪一阶段被读取，就只失效那一阶段**，从而跳过无关工作：

```
① Composition（组合）        执行 @Composable，构建/更新 LayoutNode 树
        │
        ▼
② Layout（布局）             2A 测量(measure) → 定尺寸
        │                    2B 放置(place)   → 定 (x,y) 坐标
        ▼
③ Draw（绘制）               实际把像素画到 Canvas
```

各阶段「状态读取 → 失效范围」对照：

| 阶段 | 触发条件 | 典型 API |
|---|---|---|
| Composition | 组合期读取的 state 变化 | `Text(text=...)`、`Modifier.padding(padding)` |
| Layout-测量 | 尺寸/约束相关的 state 变化 | `Modifier.layout { }` 中 `layout()` 前、`Layout` 测量 lambda |
| Layout-放置 | 仅位置相关的 state 变化 | `Modifier.offset { }`、`layout() { place() }` 块 |
| Draw | 绘制相关的 state 变化 | `Canvas`、`Modifier.drawBehind`、`drawWithContent` |

> 若内容不变且尺寸/位置未变，Compose 会**跳过**布局甚至绘制阶段。

### 3.3 Modifier 的本质

- Modifier 调用链 → 编译后生成一条**单向的节点链（Modifier.Node）**，挂在 LayoutNode 树上；被修饰的 Composable 成为这条链的叶子。
- 链上每个 ModifierNode 可参与深度遍历的测量/布局/绘制，在叶子渲染前调整约束与外观。
- **顺序敏感**：`Modifier.clip().size().padding()` 与 `padding().size().clip()` 效果不同，因为链顺序决定了约束传递与绘制顺序。
- 常见分类：
  - **组合期**：`composed { }`
  - **布局-测量**：`layout { }`、`size`、`fillMaxSize`、`wrapContentSize`
  - **布局-放置**：`offset { }`、`onPlaced`、`onSizeChanged`、`onGloballyPositioned`
  - **绘制**：`background`、`border`、`shadow`、`clip`、`blur`、`drawBehind`

### 3.4 Constraints（约束）传递

父 → 子传递宽高上下限，子在该范围内决定自身尺寸：

| 类型 | 含义 |
|---|---|
| Bounded（有界） | 有明确 min/max 宽高 |
| Unbounded（无界） | max 为 Infinity（如滚动容器内） |
| Exact（精确） | min == max，强制尺寸 |
| 组合 | 上述组合 |

`fillMaxSize` → 把 min 拉到 max；`size(50)` → 把 min=max=50（Exact）；`wrapContentSize` → 把 min 回放到 0。

---

## 4. ③ Foundation 层——基础构建块

**职责**：现成可用的构建块来编写 Compose 应用，并可扩展以构建你自己的设计系统元素。它**不含任何 Material 视觉规范**，只提供「与视觉风格无关」的基础能力。命名前缀 `Basic` 通常表示「设计系统中立的组件，Material/Material3 里有更定制的版本」。

### 4.1 内部子模块

```
foundation
├── layout                ← Row / Column / Box / Spacer / BoxWithConstraints
│                           Arrangement / Alignment / PaddingValues
├── lazy                  ← LazyColumn / LazyRow / LazyVerticalGrid / LazyHorizontalGrid
│                           LazyListState / LazyGridState / Pager / item key & contentType
├── gesture               ← clickable / scrollable / draggable / transformer / 手势检测
├── shape                 ← RectangleShape / CircleShape / RoundedCornerShape / GenericShape
├── text (BasicText)      ← 设计系统中立的文本（BasicText，非 Material Text）
├── image (BasicImage)    ← 设计系统中立的图片
└── canvas / draw         ← 基础绘制封装、ContentScale
```

### 4.2 Lazy 布局的 SlotTable 复用

- 未设 `key` 时：默认按**列表索引**关联组合槽位。头部插入一条数据 → 后续所有索引错位 → 整屏重组。
- 设 `key = { it.id }`：槽位跟随业务唯一标识，插入/排序不触发全量重组。
- 设 `contentType = { it.cardType }`：不同结构卡片不互相抢占槽位，避免整棵子树销毁重建。

```kotlin
LazyColumn {
    items(
        items = feedList,
        key = { it.id },              // 稳定身份，避免索引错位
        contentType = { it.cardType } // 异构卡片不互占槽位
    ) { item -> FeedItemCard(item) }
}
```

### 4.3 Foundation vs Material 的边界

| 能力 | Foundation（中立） | Material / M3（有视觉规范） |
|---|---|---|
| 文本 | `BasicText` | `Text` |
| 图片 | `Image`（Basic） | `Icon` |
| 列表 | `LazyColumn` | 同（Lazy 属 foundation） |
| 点击 | `Modifier.clickable` | `Button`（自带样式） |
| 形状 | `RoundedCornerShape` | `MaterialTheme.shapes.*` |

> 想做**完全自定义设计系统** → 跳过 material，直接基于 foundation。

---

## 5. ④ Material / Material3 层——设计系统

**职责**：使用现成的 Material Design 组件构建 UI。两个组**同层平行**：

- `compose.material` → Material Design 2（旧）
- `compose.material3` → Material Design 3（Material You，Android 12+ 视觉、动态配色）

新项目直接用 **material3**，不要混用。

### 5.1 内部结构（以 M3 为例）

```
material3
├── Theme                 ← MaterialTheme（colorScheme / typography / shapes）
│   ├── ColorScheme       （primary / secondary / tertiary / error / surface...）
│   ├── Typography        （M3 Typescale：Display/Headline/Title/Body/Label）
│   └── Shapes            （extraSmall…extraLarge 形状比例）
├── 组件
│   ├── Button / IconButton / Filled* / Outlined* / TextButton
│   ├── Card / ElevatedCard / OutlinedCard
│   ├── TopAppBar / BottomAppBar / NavigationBar / NavigationRail
│   ├── FloatingActionButton / ExtendedFAB
│   ├── TextField / SearchBar
│   ├── ModalBottomSheet / AlertDialog / Surface / Scaffold
│   ├── Switch / Checkbox / RadioButton / Slider / ProgressIndicator
│   └── ListItem / Divider / Badge / Chip / Tab / Snackbar / DatePicker ...
└── 动态配色 (Dynamic Color) ← Android 12+ 从壁纸取色（Material You）
```

### 5.2 M2 vs M3 关键差异

| 维度 | Material 2 | Material 3 |
|---|---|---|
| 主题 | `MaterialTheme(colors, typography, shapes)` | `MaterialTheme(colorScheme, typography, shapes)` |
| 色彩角色 | Primary/Secondary/Error + Surface | 增加 Tertiary + 各 *Container 角色 |
| 字体比例 | H1~H6 / Subtitle / Body / Button / Caption / Overline | Display / Headline / Title / Body / Label（S/M/L） |
| 动态配色 | 无 | 支持（Android 12+） |
| 组件命名 | `Button`、`Surface` | 同名但新增大量变体（Filled/Outlined/Elevated） |

---

## 6. 横切关注点

### 6.1 compose.animation（动画）

贯穿各层，被 ui / foundation / material 依赖。核心 API：

- `animate*AsState`：单值动画
- `AnimatedVisibility` / `AnimatedContent`：可见性与内容切换
- `updateTransition`：多属性协同过渡
- `InfiniteTransition`：无限循环动画
- `Animatable` / `AnimationState`：底层动画控制

### 6.2 compose.compiler（编译期插件）

- **不进入运行时依赖树**，但缺它 `@Composable` 无法编译。
- 职责：改写 `@Composable` 函数，注入 `Composer`、`$changed` 参数，生成可重启/可跳过的包装代码。
- 产物示例（简化）：

```kotlin
// 你写的
@Composable fun ContactCell(contact: Contact) { /* body */ }

// 编译器生成（简化）
@Composable fun ContactCell(contact: Contact, $composer: Composer?, $changed: Int) {
    val $dirty = $changed or $composer.changed(contact)
    if ($dirty) { /* body */ } else { $composer.skipToGroupEnd() }
}
```

---

## 7. 完整依赖与数据流总图

```
        ┌───────────────────────────────────────────────────────┐
        │                    compose.compiler                     │
        │               (编译期：改写 @Composable)                 │
        └───────────────────────────────────────────────────────┘
                                 │ 生成可重启/可跳过代码
                                 ▼
  ┌──────────────────────────────────────────────────────────────┐
  │ material3 / material   组件 + Theme（ColorScheme/Typography/Shapes）│
  └──────────────────────────────────────────────────────────────┘
                                 │ 基于
                                 ▼
  ┌──────────────────────────────────────────────────────────────┐
  │ foundation             Row/Column/Box · Lazy* · 手势 · 形状 · BasicText│
  └──────────────────────────────────────────────────────────────┘
                                 │ 基于
                                 ▼
  ┌──────────────────────────────────────────────────────────────┐
  │ ui                     LayoutNode · Modifier · 三阶段(组合/布局/绘制) │
  │                        ui-text · ui-graphics · ui-input · platform  │
  └──────────────────────────────────────────────────────────────┘
                                 │ 基于
                                 ▼
  ┌──────────────────────────────────────────────────────────────┐
  │ runtime                Snapshot · SlotTable · Recomposer · Applier │
  │                        remember / mutableStateOf / @Composable      │
  └──────────────────────────────────────────────────────────────┘

  ◄─────────────── animation（动画，贯穿各层）───────────────►
```

**数据流（状态 → 像素）**：

```
State 变更 → Snapshot 记录读写 → 标记 InvalidationScope → Recomposer 调度(同帧合并)
   → 下一帧执行重组 → 更新 SlotTable → Applier 应用到 LayoutNode 树
   → ui 三阶段(Composition → Layout → Draw) → 像素上屏
```

---

## 8. 速查：该用哪一层？

| 你的需求 | 直接用哪层 | 说明 |
|---|---|---|
| 快速搭标准 Material 风格界面 | material3 | 最省事，组件齐全 |
| 自己定义一套设计规范 | foundation | 跳过 material，用 Basic* + 基础能力 |
| 只要测量/绘制/输入的原语 | ui | 自定义 Layout、Canvas |
| 只要状态管理与树、不要 UI | runtime | 纯逻辑/无渲染的 Compose 宿主 |
| 加动画 | animation | 贯穿各层 |
| 定制编译行为/了解生成代码 | compiler | 编译期，不进运行时 |

---

## 9. 记忆口诀

- **Runtime 管「状态与重组」，UI 管「测量与绘制」，Foundation 管「布局与交互」，Material 管「长什么样」。**
- **越上层越省心但越不自由；越下层越自由但要自己写更多。**
- **状态在哪阶段被读，就只失效哪阶段**——这是 Compose 高性能的关键。
