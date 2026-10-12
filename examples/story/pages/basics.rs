//! Basics 组：按钮 / 选择 / 滑杆与进度 / 输入外观 / 芯片。
//!
//! 每页在「文档」面板内容矩形内用现有 material3 控件排版；展示态取自 `PageEnv`
//! 的稳定句柄（`sampleOn` / `sampleOff` / `triState`）。带文字标签的选择控件点击热区
//! 覆盖到标签；Slider 的拖动 / 点击设值由控件内部自登记。

use crate::common::*;
use crate::prelude::*;
use examples::story_i18n::tr;

// ══════════════════════════ Buttons ══════════════════════════

#[composable]
pub(crate) fn page_buttons(env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let actionCount = env.actionCount;
    let sampleOn = remember(|| mutableStateOf(true));
    let sampleOff = remember(|| mutableStateOf(false));
    let src = || pointerInteraction(false, false);

    groupBox(x, y, w, 132.0, "Action buttons");
    let r1 = y + 46.0;
    FilledButton(Modifier::new().click(move || StoryActions::bump(actionCount)).then(Modifier::new().offset(x + 16.0, r1).size(118.0, 40.0)), "Filled".into(), true, src());
    OutlinedButton(Modifier::new().click(move || StoryActions::bump(actionCount)).then(Modifier::new().offset(x + 146.0, r1).size(118.0, 40.0)), "Outlined".into(), true, src());
    TextButton(Modifier::new().click(move || StoryActions::bump(actionCount)).then(Modifier::new().offset(x + 276.0, r1).size(96.0, 40.0)), "Text".into(), true, src());
    IconButton(Modifier::new().click(move || StoryActions::bump(actionCount)).then(Modifier::new().offset(x + 384.0, r1).size(40.0, 40.0)), "＋".into(), true, src());
    FloatingActionButton(Modifier::new().click(move || StoryActions::bump(actionCount)).then(Modifier::new().offset(x + 436.0, r1 - 4.0).size(48.0, 48.0)), "★".into(), true, src());
    let r2 = y + 92.0;
    FilledButton(Modifier::new().click(move || StoryActions::bump(actionCount)).then(Modifier::new().offset(x + 16.0, r2).size(118.0, 34.0)), "Hover".into(), true, pointerInteraction(true, false));
    FilledButton(Modifier::new().click(move || StoryActions::bump(actionCount)).then(Modifier::new().offset(x + 146.0, r2).size(118.0, 34.0)), "Pressed".into(), true, pointerInteraction(false, true));
    FilledButton(Modifier::default().then(Modifier::new().offset(x + 276.0, r2).size(118.0, 34.0)), "Disabled".into(), false, src());

    groupBox(x, y + 148.0, w, 108.0, "Selection buttons");
    let yy = y + 148.0 + 46.0;
    // 选择控件的点击 / 状态写入已内聚在 material3 控件内部，外壳只传 state 句柄。
    ToggleButton(Modifier::default().then(Modifier::new().offset(x + 16.0, yy).size(104.0, 40.0)), "Wi-Fi".into(), sampleOn, true, src());
    ToggleButton(Modifier::default().then(Modifier::new().offset(x + 128.0, yy).size(104.0, 40.0)), "Sync".into(), sampleOff, true, src());
    Checkbox(Modifier::default().then(Modifier::new().offset(x + 248.0, yy + 6.0).size(26.0, 26.0)), sampleOn, true, src());
    Checkbox(Modifier::default().then(Modifier::new().offset(x + 288.0, yy + 6.0).size(26.0, 26.0)), sampleOff, true, src());
    RadioButton(Modifier::new().click(move || StoryActions::setBool(sampleOn, true)).then(Modifier::new().offset(x + 332.0, yy + 6.0).size(26.0, 26.0)), sampleOn, true, src());
    RadioButton(Modifier::new().click(move || StoryActions::setBool(sampleOff, true)).then(Modifier::new().offset(x + 372.0, yy + 6.0).size(26.0, 26.0)), sampleOff, true, src());
    Switch(Modifier::default().then(Modifier::new().offset(x + 416.0, yy + 8.0).size(50.0, 26.0)), sampleOn, true, src());
    Switch(Modifier::default().then(Modifier::new().offset(x + 476.0, yy + 8.0).size(50.0, 26.0)), sampleOff, true, src());
}

// ══════════════════════════ Toggles ══════════════════════════

#[composable]
pub(crate) fn page_toggles(env: &PageEnv, rect: DockRect) {
    let sampleOn = remember(|| mutableStateOf(true));
    let sampleOff = remember(|| mutableStateOf(false));
    let triState = remember(|| mutableStateOf(CheckboxState::Indeterminate));
    let radioChoice = remember(|| mutableStateOf(0_usize));
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();
    let src = || pointerInteraction(false, false);
    let labelSize = 12.5;
    let rowLabel = |text: &str, cx: f32, cy: f32| {
        drawText(text, cx, cy, labelSize, scheme.onSurfaceVariant);
    };
    groupBox(x, y, w, 92.0, "Checkbox · Tri-state");
    let yy = y + 46.0;
    // 复选框 / 三态框的点击与状态推进已内聚在控件内部。
    Checkbox(Modifier::default().then(Modifier::new().offset(x + 16.0, yy).size(26.0, 26.0)), sampleOn, true, src());
    rowLabel("checked", x + 50.0, yy + 6.0);
    Checkbox(Modifier::default().then(Modifier::new().offset(x + 132.0, yy).size(26.0, 26.0)), sampleOff, true, src());
    rowLabel("unchecked", x + 166.0, yy + 6.0);
    TriStateCheckbox(Modifier::default().then(Modifier::new().offset(x + 264.0, yy).size(26.0, 26.0)), triState, true, src());
    rowLabel("indeterminate", x + 298.0, yy + 6.0);

    groupBox(x, y + 108.0, w, 92.0, "Radio group (single choice)");
    let ry = y + 108.0 + 46.0;
    let group = RadioGroupState::new(radioChoice);
    let labels = ["Option A", "Option B", "Option C"]
        .iter()
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    // 单选组内部绘制并互斥登记点击，外壳不再逐项登记。
    rustmp_call!(RadioGroup, Modifier::new().offset(x + 16.0, ry).size(26.0, 26.0), group, labels.as_slice(), 108.0, true, src());

    groupBox(x, y + 216.0, w, 92.0, "Switch");
    let sy = y + 216.0 + 44.0;
    Switch(Modifier::default().then(Modifier::new().offset(x + 16.0, sy).size(52.0, 28.0)), sampleOn, true, src());
    rowLabel("on", x + 78.0, sy + 6.0);
    Switch(Modifier::default().then(Modifier::new().offset(x + 132.0, sy).size(52.0, 28.0)), sampleOff, true, src());
    rowLabel("off", x + 194.0, sy + 6.0);
    Switch(Modifier::default().then(Modifier::new().offset(x + 248.0, sy).size(52.0, 28.0)), sampleOn, false, src());
    rowLabel("disabled", x + 310.0, sy + 6.0);
}

// ══════════════════════════ Slider & Progress ══════════════════════════

#[composable]
pub(crate) fn page_slider_progress(env: &PageEnv, rect: DockRect) {
    let slider = remember(|| mutableStateOf(0.42_f32));
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();
    let src = || pointerInteraction(false, false);
    let value = slider.get().clamp(0.0, 1.0);

    groupBox(x, y, w, 104.0, "Slider");
    drawText(&format!("value  {:.0}%", value * 100.0), x + 16.0, y + 44.0, 12.5, scheme.onSurface);
    // 拖动大圆 / 点轨道设值由 Slider 控件内部自登记；外壳不再重复登记点击。
    Slider(Modifier::new().offset(x + 16.0, y + 68.0).width(w - 32.0), slider, (0.0, 1.0), true, src());

    groupBox(x, y + 120.0, w, 128.0, "Progress indicators");
    LinearProgressIndicator(Modifier::new().offset(x + 16.0, y + 168.0).width(w - 32.0), Some(value));
    drawText(&tr("determinate"), x + 16.0, y + 188.0, 11.5, scheme.onSurfaceVariant);
    LinearProgressIndicator(Modifier::new().offset(x + 16.0, y + 212.0).width(w - 32.0), None);
    drawText(&tr("indeterminate"), x + 16.0, y + 232.0, 11.5, scheme.onSurfaceVariant);
    CircularProgressIndicator(Modifier::new().offset(x + 360.0, y + 168.0).size(48.0, 48.0), Some(value));
    CircularProgressIndicator(Modifier::new().offset(x + 432.0, y + 168.0).size(48.0, 48.0), None);
}

// ══════════════════════════ Text Field ══════════════════════════

#[composable]
pub(crate) fn page_text_field(env: &PageEnv, rect: DockRect) {
    let fieldFocus = remember(|| mutableStateOf(0_usize));
    let searchField = remember(|| InputFieldState::new(mutableStateOf(String::new()), fieldFocus, 1));
    let filledField = remember(|| InputFieldState::new(mutableStateOf("hello@rustmp.dev".to_string()), fieldFocus, 2));
    let outlinedField = remember(|| InputFieldState::new(mutableStateOf(String::new()), fieldFocus, 3));
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();
    let fw = w - 32.0;

    groupBox(x, y, w, 104.0, "Search bar");
    rustmp_call!(SearchInput, Modifier::new().offset(x + 16.0, y + 48.0).size(fw, 40.0), searchField, "Search components…".into());

    groupBox(x, y + 120.0, w, 196.0, "Text fields（点击输入，可退格 / 方向键 / 空格 / 中文）");
    // 填充式输入框：控件内部自绘文本与光标，点击聚焦后键盘输入。
    rustmp_call!(InputField, Modifier::new().offset(x + 16.0, y + 168.0).size(fw, 52.0), filledField, "Label".into(), "Email".into(), false);
    // 轮廓式输入框（含上下边线）。
    rustmp_call!(InputField, Modifier::new().offset(x + 16.0, y + 232.0).size(fw, 52.0), outlinedField, "Outline".into(), "Placeholder text…".into(), true);
    drawText(
        "焦点字段独占键盘；Esc / Enter 失焦后恢复全局快捷键",
        x + 16.0, y + 296.0, 11.0, scheme.onSurfaceVariant,
    );
}

// ══════════════════════════ Chips ══════════════════════════

#[composable]
pub(crate) fn page_chips(env: &PageEnv, rect: DockRect) {
    let filterChip = remember(|| mutableStateOf(false));
    let (x, y, w, _h) = rect;
    let actionCount = env.actionCount;
    let sampleOn = remember(|| mutableStateOf(true));
    let sampleOff = remember(|| mutableStateOf(false));
    let scheme = currentColorScheme();

    groupBox(x, y, w, 120.0, "Chip variants");
    let cy = y + 48.0;
    AssistChip(Modifier::new().offset(x + 16.0, cy).height(34.0), "Assist".into(), "✦".into());
    rustmp_call!(Clickable, Modifier::new().click(move || StoryActions::bump(actionCount)).then(Modifier::new().offset(x + 16.0, cy).size(92.0, 34.0)), || {});
    Chip(Modifier::new().offset(x + 128.0, cy).height(34.0), "Input".into(), Some("◎".into()));
    rustmp_call!(Clickable, Modifier::new().click(move || StoryActions::bump(actionCount)).then(Modifier::new().offset(x + 128.0, cy).size(82.0, 34.0)), || {});
    // 芯片的点击与选中态由控件内部自登记；第二枚展示取反态（纯外观）。
    FilterChipWithState(Modifier::default().then(Modifier::new().offset(x + 232.0, cy).size(92.0, 34.0)), filterChip, "Filter".into());
    FilterChip(Modifier::new().offset(x + 352.0, cy).height(34.0), "Unfiltered".into(), !filterChip.get());
    Badge(Modifier::new().offset(x + 16.0, cy + 44.0).height(22.0), "3 new".into(), scheme.error, scheme.onError);

    groupBox(x, y + 136.0, w, 104.0, "Avatar");
    let ay = y + 136.0 + 46.0;
    Avatar(Modifier::new().offset(x + 16.0, ay).size(40.0, 40.0), "RM".into());
    Avatar(Modifier::new().offset(x + 68.0, ay).size(40.0, 40.0), "JS".into());
    Avatar(Modifier::new().offset(x + 120.0, ay).size(40.0, 40.0), "✓".into());
    drawText(&tr("initial / glyph"), x + 176.0, ay + 12.0, 12.5, scheme.onSurfaceVariant);
}

// ══════════════════════════ Buttons Plus ══════════════════════════

#[composable]
pub(crate) fn page_buttons_plus(env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let actionCount = env.actionCount;
    let sampleOn = remember(|| mutableStateOf(true));
    let sampleOff = remember(|| mutableStateOf(false));
    let scheme = currentColorScheme();
    let src = || pointerInteraction(false, false);

    groupBox(x, y, w, 130.0, "Elevated · Tonal · Extended FAB");
    let r1 = y + 46.0;
    ElevatedButton(Modifier::new().click(move || StoryActions::bump(actionCount)).then(Modifier::new().offset(x + 16.0, r1).size(130.0, 42.0)), "Elevated".into(), true, src());
    FilledTonalButton(Modifier::new().click(move || StoryActions::bump(actionCount)).then(Modifier::new().offset(x + 158.0, r1).size(130.0, 42.0)), "Tonal".into(), true, src());
    ExtendedFloatingActionButton(Modifier::new().click(move || StoryActions::bump(actionCount)).then(Modifier::new().offset(x + 300.0, r1).size(156.0, 48.0)), "✦  Compose".into(), true, src());
    FilledTonalButton(Modifier::default().then(Modifier::new().offset(x + 468.0, r1).size(110.0, 42.0)), "Disabled".into(), false, src());

    groupBox(x, y + 146.0, w, 130.0, "Button · ButtonWithLabel（自定义色与形状）");
    let r2 = y + 146.0 + 46.0;
    ButtonWithLabel(Modifier::new().click(move || StoryActions::bump(actionCount)).then(Modifier::new().offset(x + 16.0, r2).size(150.0, 44.0)), "Filled".into(), ButtonDefaults::filledColors(&scheme), MaterialShape::Large, true, src());
    ButtonWithLabel(Modifier::new().click(move || StoryActions::bump(actionCount)).then(Modifier::new().offset(x + 178.0, r2).size(150.0, 44.0)), "Pill".into(), ButtonDefaults::outlinedColors(&scheme), MaterialShape::Full, true, src());
    // 自定义 Button：内容闭包自绘图标 + 文本。
    let cx = x + 340.0;
    Button(Modifier::new().click(move || StoryActions::bump(actionCount)).then(Modifier::new().offset(cx, r2).size(176.0, 44.0)), ButtonDefaults::tonalColors(&scheme), MaterialShape::Medium, true, src(), || {
            drawText("✦", cx + 20.0, r2 + 14.0, 15.0, scheme.onSecondaryContainer);
            drawText(&tr("Custom content"), cx + 46.0, r2 + 15.0, 13.5, scheme.onSecondaryContainer);
        });
}

// ══════════════════════════ Typography ══════════════════════════

pub(crate) fn page_typography(_env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();
    let t = currentTypography();
    groupBox(x, y, w, 52.0 + 7.0 * 44.0, "Material 3 type scale");
    let rows: [(&str, f32); 7] = [
        ("Display Small", t.displaySmall.fontSize),
        ("Headline Medium", t.headlineMedium.fontSize),
        ("Title Large", t.titleLarge.fontSize),
        ("Body Large", t.bodyLarge.fontSize),
        ("Label Large", t.labelLarge.fontSize),
        ("Label Medium", t.labelMedium.fontSize),
        ("Label Small", t.labelSmall.fontSize),
    ];
    let mut ry = y + 46.0;
    for (name, size) in rows.iter() {
        drawText(*name, x + 16.0, ry + 8.0, 10.5, scheme.onSurfaceVariant);
        drawText(&format!("rustmp {name}"), x + 180.0, ry, *size * 0.62, scheme.onSurface);
        ry += 44.0;
    }
}

// ══════════════════════════ Indicators ══════════════════════════

pub(crate) fn page_indicators(_env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();

    groupBox(x, y, w, 130.0, "StatusDot · Kbd · Link");
    let r1 = y + 50.0;
    StatusDot(Modifier::new().offset(x + 16.0, r1), scheme.primary, Some("Primary".into()));
    StatusDot(Modifier::new().offset(x + 160.0, r1), [0.16, 0.62, 0.32, 1.0], Some("Online".into()));
    StatusDot(Modifier::new().offset(x + 304.0, r1), [0.85, 0.30, 0.25, 1.0], Some("Offline".into()));
    Kbd(Modifier::new().offset(x + 16.0, r1 + 44.0), &["Ctrl".into(), "K".into()]);
    Link(Modifier::new().offset(x + 190.0, r1 + 44.0), "rustmp.dev".into());

    groupBox(x, y + 146.0, w, 110.0, "VerticalDivider");
    let r2 = y + 146.0 + 52.0;
    drawText(&tr("Save"), x + 16.0, r2, 13.5, scheme.onSurface);
    VerticalDivider(Modifier::new().offset(x + 68.0, r2 - 8.0).height(26.0), 1.0, scheme.outlineVariant);
    drawText(&tr("Export"), x + 84.0, r2, 13.5, scheme.onSurface);
    VerticalDivider(Modifier::new().offset(x + 150.0, r2 - 8.0).height(26.0), 1.0, scheme.outlineVariant);
    drawText(&tr("Share"), x + 166.0, r2, 13.5, scheme.onSurface);
}

// ══════════════════════════ ButtonGroup / ComboBox / OtpInput ══════════════════════════

#[composable]
pub(crate) fn page_button_group(env: &PageEnv, rect: DockRect) {
    let tabChoice = remember(|| mutableStateOf(0_usize));
    let (x, y, w, _h) = rect;
    groupBox(x, y, w, 148.0, "ButtonGroup");
    let labels = ["Day", "Week", "Month"].iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // 分段绘制与点击写入已内聚到 extra 标准控件。
    rustmp_call!(ButtonGroup, Modifier::new().offset(x, y + 54.0).size(w, 44.0), tabChoice, labels.as_slice());
}

#[composable]
pub(crate) fn page_combo_box(env: &PageEnv, rect: DockRect) {
    let tabChoice = remember(|| mutableStateOf(0_usize));
    let comboOpen = remember(|| mutableStateOf(false));
    let (x, y, w, _h) = rect;
    groupBox(x, y, w, 236.0, "ComboBox");
    let options = ["Kotlin", "Rust", "Swift", "ArkTS"].iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let state = ComboBoxState::from_states(tabChoice, comboOpen);
    // 下拉展开 / 选项写入全部由控件内部自登记。
    rustmp_call!(ComboBox, Modifier::new().offset(x + 16.0, y + 48.0).width(w - 32.0), state, options.as_slice());
}

#[composable]
pub(crate) fn page_otp_input(env: &PageEnv, rect: DockRect) {
    let otpState = remember(|| OtpInputState::fromValue(['\0'; 4], 0));
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();
    groupBox(x, y, w, 144.0, "OtpInput");
    // 绘制与全部交互（点击聚焦 / 键盘输入）由 OtpInput 控件内部登记完成。
    let boxW = 52.0f32.min((w - 64.0) / 4.0);
    rustmp_call!(OtpInput, Modifier::new().offset(x + 20.0, y + 54.0), otpState.clone(), boxW);
    drawText(
        "Tap a cell, then type digits / arrow keys / Backspace",
        x + 20.0, y + 122.0, 11.5, scheme.onSurfaceVariant,
    );
}
