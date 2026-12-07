# Jetpack Compose（compose-rs 实现）类图与架构图

> 图中类型与调用关系按本仓库当前代码绘制；Mermaid 源码可直接粘贴到支持 Mermaid 的 Markdown 渲染器。

## 1. 类图

```mermaid
class_diagram
direction TB

%% ===== 应用 / 内核 / 渲染 =====
class App {
  <<trait>>
  +content()
  +theme() ColorScheme
}
class UserApp
class Kernel {
  -root: NodeRef
  -composition: Composition
  -renderer: GpuRenderer
  +frame(delta)
  +pointer_down(x, y)
  +key(k)
}
class WindowConfig
class WindowHandle
class GpuRenderer {
  +render_frame(display_list, background)
}
class TextContext
class DisplayList

App <|.. UserApp
UserApp --> Kernel : content() / theme()
UserApp *-- Application : 全局状态
UserApp --> LocalApplication : provides
WindowConfig --> Kernel : new_sized
Kernel *-- Composition
Kernel *-- NodeRef : root
Kernel --> GpuRenderer : render_frame
Kernel --> TextContext : 文本测量
Kernel --> DisplayList : build / record

%% ===== 组合 / 运行时 =====
class RuntimeData {
  -scopes: Vec~ScopeData~
  -states: Vec~StateSlot~
  -readers: 读者表
  -pending: ScopeId 集合
  -semantics_tree: SemanticsTree
}
class ScopeData {
  -slots: SlotTable
  -locals: TypeId 到 Any
}
class ScopeId
class StateId
class TaskId
class StateSlot
class Composition {
  -root_scope: ScopeId
  -root_node: NodeRef
  +set_content(content)
}
class Composer
class Recomposer {
  +recompose_pending()
}
class MutableState {
  +get() T
  +set(v T)
}
class CompositionLocal {
  +provides(v, content)
  +current() T
}
class Application {
  +with(fn)
  +with_mut(fn)
  +set_global(app)
}
class LocalApplication {
  +provides(app, content)
  +current() Application
}
class SlotTable
class Anchor
class GroupKey
class Snapshot {
  +snapshot()
  +apply_with()
}

RuntimeData *-- ScopeData
ScopeData *-- SlotTable
SlotTable o-- Anchor
SlotTable o-- GroupKey
RuntimeData *-- StateSlot
RuntimeData *-- SemanticsTree
RuntimeData o-- CompositionLocal : TypeId 索引
Composition *-- ScopeId
Composition *-- NodeRef
Composition --> Recomposer : 调度
Composition --> RuntimeData : run_scope
Recomposer --> ScopeId : pending
Composer --> RuntimeData : 零大小句柄
MutableState --> StateId
MutableState ..> RuntimeData : 读注册 / 写失效
Snapshot ..> StateSlot : 版本化隔离写
CompositionLocal --> RuntimeData : 沿作用域栈查找
LocalApplication ..> CompositionLocal : provides / current
LocalApplication ..> Application : try_global 回退
Application ..> RuntimeData : 可选全局注册表

%% ===== 节点 / 布局 / 绘制 =====
class NodeApplier {
  <<interface>>
  +insert_bottom_up()
  +remove()
  +clear()
}
class TreeApplier
class NodeRef {
  +identity: Rc → RefCell → Node
}
class Node {
  -parent: NodeRef
  -children: Vec~NodeRef~
  -modifier: Modifier
  -policy: MeasurePolicy
  -draw_cache: FrameDraw
}
class Modifier
class MeasurePolicy
class MeasureCtx
class Placeable
class MeasureResult
class DrawBuilder
class DrawCmd
class FrameDraw

NodeApplier <|.. TreeApplier
NodeApplier --> NodeRef : 写 parent/children
NodeRef o-- Node : Rc/RefCell 句柄
Node *-- Modifier
Node --> MeasurePolicy
MeasurePolicy --> MeasureCtx
MeasureCtx --> Placeable
MeasureCtx --> MeasureResult
DrawBuilder *-- DrawCmd
Node --> DrawBuilder : draw_tree
DrawCmd --> FrameDraw
FrameDraw --> DisplayList : build_display_list

%% ===== 主题 / 控件 / 导航 =====
class MaterialTheme
class LocalTheme
class MaterialThemeData
class ColorScheme
class LocalContentColor
class Text
class Button
class TextField
class NavBackStack
class NavEntry
class EntryProvider
class NavDisplayBuilder
class Scene
class SceneStrategy

MaterialTheme --> LocalTheme : provides
MaterialTheme --> RuntimeData : CURRENT_COLORS 镜像
LocalTheme --> MaterialThemeData
MaterialThemeData *-- ColorScheme
Text ..> LocalContentColor : 取色
Button ..> MaterialThemeData : 取色
TextField ..> MutableState : 输入状态
NavDisplayBuilder *-- NavBackStack
NavBackStack *-- MutableState : Vec~NavKey~
EntryProvider ..> NavEntry : 提供
SceneStrategy --> Scene : 计算
NavDisplayBuilder --> Scene

%% ===== 动画 / 语义 =====
class Animatable
class AnimSpec {
  <<interface>>
}
class Tween
class Spring
class Keyframes
class Infinite
class Transition
class SemanticsTree
class SemanticsNode

Animatable *-- MutableState
Animatable --> AnimSpec
AnimSpec <|.. Tween
AnimSpec <|.. Spring
AnimSpec <|.. Keyframes
AnimSpec <|.. Infinite
Animatable --> Transition
SemanticsTree *-- SemanticsNode
SemanticsNode --> NodeRef : source
```

## 2. 架构图

```mermaid
flowchart TB
  subgraph HOST["平台宿主"]
    D["desktop / web<br/>winit + render/host.rs"]
    A["android<br/>platform/android.rs"]
    I["ios<br/>platform/ios.rs"]
    O["ohos<br/>platform/ohos.rs"]
  end

  subgraph APP["应用层"]
    UA["用户 App<br/>content() / theme()"]
    MW["compose-material<br/>Text / Button / TextField / Nav3"]
    AG["Application&lt;T&gt;<br/>全局变量"]
  end

  subgraph CORE["compose 核心"]
    K["Kernel<br/>帧管线总控"]
    C["Composition / Composer"]
    R["RuntimeData<br/>thread_local 状态中枢"]
    REC["Recomposer<br/>pending 定向重组"]
    SLOT["ScopeData.slots<br/>SlotTable gap-buffer"]
    LOC["CompositionLocal<br/>LocalTheme / LocalApplication"]
    ST["MutableState / Snapshot"]
    AP["NodeApplier / TreeApplier"]
    NT["NodeRef / Node 树"]
    LAY["MeasurePolicy / MeasureCtx<br/>measure → place"]
    DRAW["DrawBuilder / DrawCmd<br/>draw_tree"]
    SEM["SemanticsTree"]
    ANIM["Animatable / AnimSpec"]
  end

  subgraph RENDER["渲染"]
    TC["TextContext / Fonts"]
    DL["valo DisplayList"]
    GPU["GpuRenderer / wgpu"]
    SURF["Surface / Window"]
  end

  Q1{"scene_is_clean<br/>且尺寸未变?"}
  Q2{"scene_changed<br/>且静态块未变?"}
  SKIP["跳过 draw / build / GPU<br/>空闲 CPU ≈ 0"]

  D -->|窗口 / 事件泵| UA
  A -->|NativeActivity| UA
  I -->|C ABI / CADisplayLink| UA
  O -->|C ABI / NAPI| UA
  UA -->|content() / theme()| K
  UA --> MW
  UA --> AG
  MW --> C
  MW --> ST
  AG -->|provides| LOC
  AG -.->|set_global fallback| LOC

  K -->|advance_frame| ANIM
  ANIM -->|tick 后调度| REC
  K --> REC
  REC -->|run_scope| C
  C -->|emit_scope / add_node| AP
  AP --> NT
  C --> SLOT
  C --> R
  R --> ST
  ST -->|read 注册 / write 失效| REC
  LOC --> R
  LOC -.->|LocalTheme.provides| MW
  LOC -.->|current_colors_global 镜像| DRAW

  K -->|perform_layout| LAY
  LAY --> NT
  NT --> DRAW
  K --> Q1
  Q1 -->|是| SKIP
  Q1 -->|否| DRAW
  DRAW -->|FrameDraw / DrawCmd| Q2
  Q2 -->|否| SKIP
  Q2 -->|是| DL
  TC --> DL
  DL --> GPU
  GPU --> SURF
  K --> SEM

  SURF -.->|输入事件| K
  K -->|hit_test / dispatch_*| NT
  NT -->|handler 回调| ST
  ST -.->|失效 readers| REC
  REC -.->|需要重绘| K
```

## 3. 读图要点

- `RuntimeData` 是 `thread_local` 共享状态中枢；`Composer` 只是零大小句柄，槽位在 `ScopeData.slots`，不在 `Composition` 上。
- `NodeRef` 是 `Rc<RefCell<Node>>` 句柄，不是 arena 下标；arena 下标是 `ScopeId` / `StateId` / `TaskId`。
- `CompositionLocal` 的身份是值类型 `TypeId`，查找沿作用域祖先链；`LocalApplication` 找不到作用域值时回退到 `Application::set_global()`。
- 渲染顺序固定：`advance_frame → Recomposer → perform_layout → draw_tree → build_display_list → render_frame`；两处静止快路径可跳过绘制/上传/GPU。
- `MaterialTheme` 是双通道：作用域内走 `LocalTheme`，组合外（绘制/输入回调）走 `current_colors_global()` 镜像。
