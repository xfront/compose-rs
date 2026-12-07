//! Navigation 3 演示：导航栈是普通可观察状态，界面由「栈 → entry → scene」推导。

use std::rc::Rc;

use crate::common::*;
use crate::prelude::*;

use compose::ui::window::DialogProperties;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum Route {
    List,
    Detail(u32),
    Confirm,
}

fn dialog_props() -> DialogProperties {
    // 关闭平台默认宽度：对话框按内容自然宽，避免在演示框里被撑满。
    DialogProperties {
        use_platform_default_width: false,
        ..DialogProperties::default()
    }
}

#[composable]
fn build_entry(key: &Route, stack: NavBackStack<Route>) -> NavEntry<Route> {
    match key {
        Route::List => NavEntry::new(key.clone(), move |_| {
            Column(
                Modifier::new().padding(12.0),
                Arrangement::Start,
                CrossAxisAlignment::Start,
                move || {
                    Text("列表页（栈底）", TextStyle::new().size(14.0).weight(600), Modifier::new());
                    Text(
                        "push 一个新 entry，栈顶换页并播放入场转场。",
                        TextStyle::new().size(11.0).color(theme_colors().on_surface_variant),
                        Modifier::new(),
                    );
                    Spacer(Modifier::new().height(8.0));
                    Button(
                        Modifier::new(),
                        move || stack.push(Route::Detail(1)),
                        || Text("打开详情 #1", TextStyle::new(), Modifier::new()),
                    );
                },
            );
        }),
        Route::Detail(id) => {
            let id = *id;
            NavEntry::new(key.clone(), move |_| {
                Column(
                    Modifier::new().padding(12.0),
                    Arrangement::Start,
                    CrossAxisAlignment::Start,
                    move || {
                        Text(
                            format!("详情页 #{id}"),
                            TextStyle::new().size(14.0).weight(600),
                            Modifier::new(),
                        );
                        Text(
                            "同一路由可带参数重复入栈；返回即弹栈回到上一层。",
                            TextStyle::new().size(11.0).color(theme_colors().on_surface_variant),
                            Modifier::new(),
                        );
                        Spacer(Modifier::new().height(8.0));
                        Row(
                            Modifier::new(),
                            Arrangement::Start,
                            CrossAxisAlignment::Center,
                            move || {
                                Button(
                                    Modifier::new().padding(2.0),
                                    move || stack.push(Route::Detail(id + 1)),
                                    || Text("再深一层", TextStyle::new(), Modifier::new()),
                                );
                                TextButton(
                                    "打开对话框",
                                    Modifier::new(),
                                    move || stack.push(Route::Confirm),
                                );
                            },
                        );
                    },
                );
            })
        }
        Route::Confirm => {
            let props = dialog_props();
            NavEntry::new(key.clone(), move |_| {
                let colors = theme_colors();
                Column(
                    Modifier::new()
                        .background(colors.surface_container_high, 16.0)
                        .border(1.0, colors.outline_variant, 16.0)
                        .padding(16.0),
                    Arrangement::Start,
                    CrossAxisAlignment::Start,
                    move || {
                        Text(
                            "确认对话框",
                            TextStyle::new().size(14.0).weight(600),
                            Modifier::new(),
                        );
                        Text(
                            "由 DialogSceneStrategy 以覆盖层场景渲染；返回键 / 关闭 = 弹栈。",
                            TextStyle::new().size(11.0).color(theme_colors().on_surface_variant),
                            Modifier::new(),
                        );
                        Spacer(Modifier::new().height(8.0));
                        TextButton("关闭", Modifier::new(), || {
                            compose_material::nav3::dispatch_back();
                        });
                    },
                );
            })
            .metadata(dialog_metadata(props))
        }
    }
}

#[composable]
pub(crate) fn page_nav3() {
    let stack = remember(|| NavBackStack::new(vec![Route::List]));
    let s = stack;

    section("Navigation 3（状态驱动导航栈）");
    Text(
        "没有 NavController：栈就是 MutableState<Vec<Key>>，push/pop 即状态变更；\
         SceneStrategy 把 entry 列表推导成场景，装饰器包裹每个 entry，返回键走引擎回退表。",
        TextStyle::new()
            .size(11.0)
            .color(theme_colors().on_surface_variant),
        Modifier::new(),
    );
    Spacer(Modifier::new().height(8.0));

    Row(
        Modifier::new(),
        Arrangement::Start,
        CrossAxisAlignment::Center,
        move || {
            Button(
                Modifier::new().padding(2.0),
                move || s.push(Route::Detail(1)),
                || Text("push 详情", TextStyle::new(), Modifier::new()),
            );
            TextButton(
                "push 对话框",
                Modifier::new().padding(2.0),
                move || s.push(Route::Confirm),
            );
            TextButton(
                "返回（pop）",
                Modifier::new().padding(2.0),
                || {
                    compose_material::nav3::dispatch_back();
                },
            );
            TextButton(
                "重置",
                Modifier::new().padding(2.0),
                move || s.set(vec![Route::List]),
            );
        },
    );

    let depth = stack.len();
    let top = stack.last();
    Text(
        format!("栈深 {depth} · 栈顶 {top:?} · 完整栈 {:?}", stack.entries()),
        TextStyle::new()
            .size(11.0)
            .color(theme_colors().on_surface_variant),
        Modifier::new(),
    );
    Spacer(Modifier::new().height(10.0));

    Box(
        Modifier::new()
            .fill_max_width()
            .height(220.0)
            .border(1.0, theme_colors().outline_variant, 12.0)
            .clip(12.0),
        Alignment::TopStart,
        move || {
            let decorator = NavEntryDecorator::new(
                |entry: &NavEntry<Route>, inner: Rc<dyn Fn()>| {
                    if entry.metadata.get(&DIALOG_KEY).is_some() {
                        // 对话框场景由宿主 Dialog 承载，不再叠加条目标题。
                        inner();
                        return;
                    }
                    let content_key = entry.content_key.clone();
                    let colors = theme_colors();
                    // 不要用 `fill_max_size()` 包装饰器：对话框场景同样经过装饰器，
                    // 撑满窗口的弹层内容会让 `CenterPopupPosition` 算出 (0,0)/负坐标。
                    Column(
                        Modifier::new(),
                        Arrangement::Start,
                        CrossAxisAlignment::Start,
                        move || {
                            Text(
                                format!("entry: {content_key}"),
                                TextStyle::new().size(10.0).color(colors.on_surface_variant),
                                Modifier::new().padding_hv(10.0, 4.0),
                            );
                            inner();
                        },
                    );
                },
            );
            NavDisplay(stack)
                .modifier(Modifier::new().fill_max_size())
                .entry_provider(move |key| build_entry(key, stack))
                .decorators(vec![decorator])
                .scene_strategies(vec![DialogSceneStrategy(), SinglePaneSceneStrategy()])
                .transition(NavTransition::slide_from_end())
                .pop_transition(NavTransition::slide_from_start())
                .show();
        },
    );
    Spacer(Modifier::new().height(8.0));
    Text(
        "Escape 键 = 系统返回：对话框中先关对话框，单页时由 NavDisplay 的 on_back 接管（默认栈深 > 1 才弹栈）。",
        TextStyle::new()
            .size(11.0)
            .color(theme_colors().on_surface_variant),
        Modifier::new(),
    );
}
