# rustmp

A Rust re-implementation of the Kotlin Multiplatform Compose core,
aligned with the Jetpack Compose architecture. Rendering stack:
**winit 0.30 + valo 0.27 (Impeller-like) + wgpu 30**.

References:

- Kotlin: `/work/opensrc/compose-multiplatform-core`
- Rust: `/work/study/compose-rs`

## Screenshots

Three theme variants of the story demo (VS2022-style dockable workspace, 39 pages / 8 groups):

**Light**

![light](screen/light.png)

**Dark**

![dark](screen/dark.png)

**Liquid Glass**

![glass](screen/glass.png)

> Run `cargo run -p examples --example story` to try it live: page switching in the
> Solution Explorer, docking by dragging tabs, double-click to maximize, right-click
> tab menu, and theme switching from the title bar.

## Workspace

| Crate | Responsibility |
| --- | --- |
| `rustmp-runtime` (lib `rustmp_runtime`) | Runtime: `Composer` / `Changed` / restart groups / slots / state / Effects / CompositionLocal / Composition + Recomposer / `DrawCmd` |
| `rustmp-foundation` (lib `rustmp_foundation`) | Foundation algorithms: snap / velocity / mutator / interval / pager / scroll / shape / border / modifier / interaction / lazy_layout |
| `rustmp-macros` (lib `rustmp_macros`) | `#[composable]`, `rustmp_call!`, `rustmp_call_default!`, `Compose!`, `stable!`, `#[derive(Stable)]` |
| `rustmp-ui` (lib `rustmp_ui`) | compose/ui base APIs (unit/geometry/graphics/text/layout/semantics/pointer/focus/window/backhandler/modifier-node) and the `InputActions` input event model |
| `rustmp-animation` (lib `rustmp_animation`) | Animation: `animation.core` (easing / spec / vectorized / spring / decay / Animatable / Transition / animate*AsState) plus `AnimatedVisibility` / `Crossfade` / `AnimatedContent` / `animateContentSize` / `SharedTransition` |
| `rustmp-material3` (lib `rustmp_material3`) | Material3 theme (ColorScheme/Typography/Shapes) and widgets (Text/Button/Card/selection/progress/input/navigation/feedback/data), the unified `charts` layer, and `material2` compatibility widgets |
| `rustmp-platform` (lib `rustmp_platform`) | Cross-platform rendering / frame driving / single-surface host (winit adapter, font and image caches) |
| `rustmp-desktop` (lib `rustmp_desktop`) | winit event loop, multi-window, modal / non-modal system dialogs, valo rendering |
| `examples` | `story`: a 39-page, 8-group VS2022-style docking workspace (multi-window, modal dialogs, MVI, i18n, headless) |

Consumers import the layers through the facade: `rustmp::ui`, `rustmp::material3`, `rustmp::animation` and
`rustmp::desktop` (not `rustmp_ui` / `rustmp_material3` / `rustmp_animation` / `rustmp_desktop` directly).

## Naming convention (Java style)

- Classes / types / enums / traits: **UpperCamelCase** (`MutableState`, `Composer`,
  `ComposeContext`, `WindowConfig`).
- Methods / functions / fields: **lowerCamelCase** (`composer.read(...)`,
  `mutableStateOf(...)`, `sideEffect(...)`, `windowConfig.title`).
- Constants: **UPPER_SNAKE_CASE** (`Changed::NONE`, `Changed::UNKNOWN`).
- Compose functions keep the Jetpack Compose PascalCase convention (`Text`, `Panel`,
  `TextField`, `CompositionLocalProvider`, `Root`).
- Private implementation details, local variables and module names stay snake_case;
  external crate APIs keep their native names.

## Macro model (callers never pass a composer)

- `#[composable]` injects a hidden `Composer` / `Changed` into the function;
  a parameter named `content` **must be the last parameter** (compile-time checked).
  Multiple `impl Fn*()` parameters are rejected: widgets with several slots declare the
  non-final ones as `Box<dyn FnOnce()>` (use `move` when capturing local values).
- Callers do not pass a composer — the macro reads the current one from the thread-local runtime:

```rust
#[composable]
fn Counter(label: &'static str, count: MutableState<i32>) {
    let n = composer.read(count);                   // composer injected by the macro
    rustmp_call!(Label, format!("{label}:{n}"));   // call sites do not pass it either
}
```

- Block style: `Compose! { Counter("count", state); }` rewrites to `rustmp_call!`.
- Stable arguments participate in `Changed` comparison: `rustmp_call!(Foo, stable!(value), other)`.
- Trailing defaults: `#[composable(default(count = 1))]` + `rustmp_call_default!(Foo, ...)`.

## Runtime

- Runtime state lives in a `thread_local`; each window is isolated by `WindowId`.
- `ComposeContext` is the runtime handle: `createWindow` / `createState` / `createLocal` / `recompose`.
- Restart groups capture and replay nodes, draw commands, remember slots and state dependencies;
  a state write only invalidates the groups that read it.

### Global remember

Call the global `remember` directly inside a composable:

```rust
#[composable]
fn Counter(label: &'static str, count: MutableState<i32>) {
    let cached = remember(|| expensive_init());                 // reused across recompositions
    let keyed = rememberWithKeys(&[count.get()], || reinit());  // reinitialized when keys change
}
```

Slots are keyed by `(window, scope, position)` and reused across recompositions.

### Kotlin-style state and effects

```rust
let count = mutableStateOf(0);
count.set(1);
count.update(|value| *value += 1);

sideEffect(|| log("composition applied"));
disposableEffect(&[key], || Box::new(move || cleanup()) as Box<dyn FnOnce()>);
let task = launchedEffect(&[key], |task| { /* use isTaskCancelled(task) */ });
```

- Effect slots are keyed by `(window, scope, call site, index)`, matching compose group keys:
  the same composable must be entered from the **same call site**, otherwise it is a new effect.
- Unchanged keys reuse the existing effect; changed keys dispose the old effect first.
- Effects inside skipped restart groups stay alive; destroying a window disposes all of them.

### CompositionLocal

```rust
let local = compositionLocalOf(7);          // can be overridden locally
let fixed = staticCompositionLocalOf(1);    // static: cannot be overridden

rustmp_call!(CompositionLocalProvider, local, 42, || {
    rustmp_call!(Reader, local);           // currentLocal(local) reads 42
});
```

Dynamic locals register dependencies; a provider value change invalidates only its readers.
Static locals do not register dependencies and ignore providers.

### Widgets: Button family (material3)

`rustmp::material3` provides themed widgets: colors come from the `MaterialTheme` `ColorScheme`,
interaction state is driven through the `MutableInteractionSource` event stream (hover/press/focus
events are emitted and mapped to state-layer colors via the synchronous `collectIsXxxAsState`
approximation), and labels use `Typography.labelLarge`. Appearance is still composed from
`DrawCmd::{RRect, Text}`.

```rust
use rustmp::material3::prelude::*;
use rustmp::material3::foundation::Offset;

let hover = mutableInteractionSourceOf();    // the event handler emits interactions
hover.enterHover();
FilledButton(10.0, 20.0, 140.0, 44.0, "OK".to_string(), true, hover, Modifier::default());
OutlinedButton(160.0, 20.0, 140.0, 44.0, "Cancel".to_string(), true, mutableInteractionSourceOf(), Modifier::default());
let checked = mutableStateOf(false);         // toggled by the app's event handler
Switch(320.0, 20.0, 52.0, 28.0, checked, true, mutableInteractionSourceOf(), Modifier::default());
```

- Action buttons: `Button` (with `ButtonColors` / shape), `FilledButton`, `FilledTonalButton`,
  `OutlinedButton`, `TextButton`, `ElevatedButton`, `IconButton`, `FloatingActionButton`,
  `ExtendedFloatingActionButton`.
- Selection buttons: `ToggleButton`, `Checkbox`, `RadioButton`, `Switch` (checked state held
  in an external `MutableState<bool>`).
- Text / panel / input: `Text(text, x, y, TextStyle)`, `Panel` (a parameter-style stand-in for
  Surface), `TextField` / `TextFieldHost` (input events converge into `InputActions`).
- Since stage 18 the widget layer lives in material3: `rustmp::ui` keeps only the compose/ui
  base APIs; the parameter-style `ButtonInteraction` / `ButtonStyle` / `hitTest` were removed.
- Story clicks register through `EventModifier`; business actions are posted to the
  desktop host via `postAppAction`. Keyboard input follows MVI
  `Intent → reduce → state patch + effect`.
- Press `4` for the Buttons page (all variants and interaction states); the `Showcase`
  group demonstrates the widgets ported from compose-rs and the `material2` widgets.

### Widget directories

`rustmp::material3::prelude::*` is the single import surface for consumers. Widgets are
organized by feature directories:

- `basic`: `InkWell`, `Label` / `CenteredLabel`, `RichText` / `TextSpan`, `CodeBlock`,
  `SettingsSection` / `SettingsItem`, the Chip / Avatar families, `Kbd`, `Link`, `SearchBar`, …
- `feedback`, `navigation`, `data`: `Tooltip`, `Popover`, `HoverCard`, `Spinner`,
  `ShimmerPlaceholder`, `Carousel` / `PageIndicator`, `ExpansionTile`, `SearchableList`,
  `DataTable`, `TreeView`, `Stepper`, …
- `charts`: unified chart layer (`data` / `scales` / `chart` / `bar_chart`); `Chart` covers
  21 chart types and the lightweight `BarChart` belongs here too.
- `material2`: widgets/state holders that exist in Material 2 but not Material 3
  (`SwipeableState`, `BottomNavigation`, `ModalDrawer` / `BottomDrawer`,
  `ModalBottomSheetLayout` / `BottomSheetScaffold`, `Scaffold` / `BackdropScaffold`,
  `SwipeToDismiss`, `PullRefreshIndicator`, `BadgedBox`, `DropdownMenu`, …).
  **Theming always reuses material3 `ColorScheme` / `Typography` / `Shapes`** — the M2
  `Colors` / content-alpha / elevation-overlay system is deliberately not ported.

Add a new widget as its own file in the matching feature directory and export it from that
directory's `mod.rs`; the crate root and `prelude` already re-export every directory.
Click / hover / drag interaction is registered inside the widget via `EventModifier` or
`Composer::register*`; the host only forwards raw events.

### Composition + Recomposer

```rust
let mut recomposer = Recomposer::new(context);
recomposer.compose(window, || { Compose! { Counter(count); } });

state.set(1);                  // invalidates the groups that read it
recomposer.hasPendingWork();   // true
recomposer.recomposePending(); // recomposes invalidated windows
```

Invalidation propagates up the restart-group parent chain. The desktop template already
owns a `Recomposer`: window contents are managed by `Composition` and recomposed on
`RedrawRequested`.

## Animation layer

Ports `compose/animation` **without coroutines**: the render loop calls
`driver::animationFrame(nanos)` once per frame, and every in-flight animation advances
through that entry point.

```rust
use rustmp::animation::prelude::*;
use rustmp::prelude::{composable, rustmp_call};

#[composable]
fn Demo(visible: bool, page: i32, natural: IntSize) {
    // 1) composition-time animation: a new target starts the animation automatically
    let alpha = animateFloatAsState(1.0);                    // default spring
    let size = animateIntSizeAsStateWith(
        natural,
        tween::<IntSize>(500, 0, LINEAR_EASING),
        "size",
        None,
    );

    // 2) enter / exit transition: the content closure gets a scope and a per-frame handle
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

    // 3) crossfade: read the per-state alpha of every entry still in the tree
    let crossfade = Crossfade(page, tween::<f32>(500, 0, LINEAR_EASING), "cross");
    for entry in crossfade.entries() {
        let _ = (entry.key, entry.alpha);
    }
}

// 4) frame driving: one call per frame from the render loop (or manually in tests)
setDurationScale(1.0);
animationFrame(1_000_000_000);
```

- `core` mirrors the Kotlin names: `Easing` / `tween` / `spring` / `keyframes` / `repeatable` /
  `VectorizedAnimationSpec` / `SpringSimulation` / `Animatable` / `Transition` /
  `MutableTransitionState` / `InfiniteTransition` / `DeferredTargetAnimation`.
- Composition entries: `AnimatedVisibility` (Row/Column/Transition variants and `animateEnterExit`),
  `Crossfade`, `AnimatedContent` + `ContentTransform` + `togetherWith`, `animateContentSize` /
  `animateBounds`, `SharedTransitionLayout` (approximate layer), `splineBasedDecay` /
  `FlingCalculator`.
- `enter_exit` yields `EnterExitTransform` data (alpha / scale / offset / clip / veil) instead of a
  `Modifier`; the consumer applies it, mirroring Kotlin's `graphicsLayer` + `LayoutModifierNode`.
- The first frame only establishes the start time, so `n` frames mean `(n - 1) * frame step`
  of play time.

## Desktop template

> `DesktopApp::new()` resets the thread-local runtime (clearing the state arena).
> Call `mutableStateOf` **after** it; otherwise the returned state IDs point into a
> discarded arena and panic with `state id out of range or wrong type` on read.

```rust
let mut app = DesktopApp::new();
let page = mutableStateOf(PAGE_HELLO);
let counter = mutableStateOf(0_u32);

// The event-routing skeleton lives in desktop: windows no longer take a handler,
// they only register domain event components (WindowEventComponent).
let main = app.openWindow(
    WindowConfig::new("rustmp story").size(880, 560),
    move || {
        Compose! {
            StoryPage(page, counter);
        }
    },
);
app.registerEventComponent(main, Box::new(ShellComponent::new(ctx.clone())));

// System windows: non-modal / modal (a modal window blocks its parent).
app.openWindow(WindowConfig::dialog("dialog", main).size(460, 300), content);
app.openWindow(WindowConfig::modal("modal", main).size(460, 280), content);
```

Draw pipeline: `composition → DrawCmd → valo DisplayList → wgpu surface`.

## run the story example

```bash
cargo run -p examples --example story
# Pre-open extra/modal windows (useful for screenshots):
RUSTMP_STORY_EXTRA=1 RUSTMP_STORY_MODAL=1 cargo run -p examples --example story
# Window-free self-check:
cargo run -p examples --bin story-headless
```

The story is a full-window VS2022 docking workspace: a Solution Explorer on the left lists
all 39 pages in 8 groups, the center Document panel renders the selected page, and the
Toolbox / Output / Error List / Properties panels surround it, with title bar, menus,
ribbon and status bar. The `Showcase` group demonstrates the widgets ported from
compose-rs and the `material2` widgets. `PAGES` / `GROUPS` in
`examples/story/pages/mod.rs` are the single source of truth for the sidebar, View menu
and status bar.

Shortcuts: digits `1`–`9` / `0` switch the first ten pages · `N` new window · `M` modal ·
`Esc` dismiss menu / modal / drag · Up/Down walk the sidebar order; on the Navigation page
`D` pushes a detail and `A` pushes a dialog.

## Verification

```bash
cargo build --workspace                      # zero warnings required
cargo check --workspace --all-targets        # all targets, zero warnings
cargo test --workspace --tests               # full suite
cargo test -p rustmp-material3 --lib         # widget unit tests
cargo check -p examples --example story      # story example
cargo check -p examples --target aarch64-linux-android  # mobile cross-check
```

See `Steps.md` for the stage-by-stage implementation history and `AGENTS.md`
for the project conventions used by AI assistants.

