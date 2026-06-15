# rustmp

A Rust re-implementation of the Kotlin Multiplatform Compose core,
aligned with the Jetpack Compose architecture. Rendering stack:
**winit 0.30 + valo 0.27 (Impeller-like) + wgpu 30**.

References:

- Kotlin: `/work/opensrc/compose-multiplatform-core`
- Rust: `/work/study/compose-rs`

## Workspace

| Crate | Responsibility |
| --- | --- |
| `rustmp-runtime` (lib `rustmp_runtime`) | Runtime: `Composer` / `Changed` / restart groups / slots / state / Effects / CompositionLocal / Composition + Recomposer / `DrawCmd` |
| `rustmp-foundation` (lib `rustmp_foundation`) | Foundation algorithms: snap / velocity / mutator / interval / pager / scroll / shape / border / modifier / interaction / lazy_layout |
| `rustmp-macros` (lib `rustmp_macros`) | `#[composable]`, `rustmp_call!`, `rustmp_call_default!`, `Compose!`, `stable!`, `#[derive(Stable)]` |
| `rustmp-ui` (lib `rustmp_ui`) | compose/ui base APIs (unit/geometry/graphics/text/layout/semantics/pointer/focus/window/backhandler/modifier-node) and the `InputActions` input event model |
| `rustmp-animation` (lib `rustmp_animation`) | Animation: `animation.core` (easing / spec / vectorized / spring / decay / Animatable / Transition / animate*AsState) plus `AnimatedVisibility` / `Crossfade` / `AnimatedContent` / `animateContentSize` / `SharedTransition` |
| `rustmp-material3` (lib `rustmp_material3`) | Material3 theme (ColorScheme/Typography/Shapes) and the widget layer (Text/Panel/TextField/Button/Card/selection controls/progress/app bars) |
| `rustmp-desktop` (lib `rustmp_desktop`) | winit event loop, multi-window, modal / non-modal system dialogs, valo rendering |
| `examples` | `story` (Hello world / multi-window / modal dialog), `desktop_dialog`, `stage7` |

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

FilledButton(10.0, 20.0, 140.0, 44.0, "OK".to_string(), true, mutableInteractionSourceOf());
let hover = mutableInteractionSourceOf();    // the event handler emits interactions
hover.enterHover();
OutlinedButton(160.0, 20.0, 140.0, 44.0, "Cancel".to_string(), true, hover);
let checked = mutableStateOf(false);         // toggled by the app's event handler
Switch(320.0, 20.0, 52.0, 28.0, checked, true, mutableInteractionSourceOf());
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
- The story main window is now button-operated: the control bar
  `Hello / Multi / Modal / Buttons / New window / Close` maps to `StoryIntent`,
  and the modal dialog has a `Close` button; keyboard shortcuts still work.
- Press `4` in the story example to view every button variant and interaction state.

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

let main = app.openWindowWithEvents(
    WindowConfig::new("rustmp story").size(880, 560),
    move |app, _id, event| { /* keyboard events */ },
    move || {
        Compose! {
            StoryPage(page, counter);
        }
    },
);

app.openDialog(main, WindowConfig::dialog("dialog", main), content);
// modal system dialog: blocks input to the parent window while open.
app.openModalDialog(main, WindowConfig::modal("modal", main), content);
```

Draw pipeline: `composition → DrawCmd → valo DisplayList → wgpu surface`.

## run the story example

```bash
cargo run -p story --example story
# Open extra/modal windows directly (useful for screenshots):
RUSTMP_STORY_EXTRA=1 RUSTMP_STORY_MODAL=1 cargo run -p story --example story
```

Shortcuts: `1` Hello, `2` multi-window, `3` modal dialog, `N` new window,
`M` open modal dialog, `Esc` close.

## Verification

```bash
cargo build --workspace            # zero warnings
cargo test --workspace --tests
cargo check -p story --story
```

See `Steps.md` for the stage-by-stage implementation history and `AGENTS.md`
for the project conventions used by AI assistants.

