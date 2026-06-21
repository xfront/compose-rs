//! `InputField` / `SearchInput`：专业文本输入框。
//!
//! 绘制与交互全部内聚在控件内部：点击定位光标 / 拖动选择、键盘写入与扩选、
//! 选择高亮、闪烁光标、组合键复制剪切粘贴（剪贴板经 runtime 桥接槽对接宿主）。

use rustmp_animation::driver::{onAnimationFrame, AnimationHandle, requestAnimFrameAfter};
use rustmp_runtime::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use crate::common::drawRRect;
use crate::theme::{currentColorScheme, currentTypography};

use super::input_field_state::InputFieldState;

/// 前缀宽度（前 `count` 个字符的总宽 = 光标位于第 count 字符之后的 x）。
/// `offsets[count]` 即该位置；光标画在这里，输入字符才落在光标左边、光标跟到其后。
fn prefixWidth(text: &str, count: usize, size: f32) -> f32 {
    let metrics = measureText(text, size);
    metrics.offsets.get(count.min(metrics.offsets.len().saturating_sub(1)))
        .copied()
        .unwrap_or(metrics.width)
}

/// 整段文本宽度（宿主真实度量）。
fn textWidth(text: &str, size: f32) -> f32 {
    measureText(text, size).width
}

/// 由 x 坐标反解字符下标（点击定位）：offsets[i]/offsets[i+1] 是第 i 字符的左右边缘，
/// 指针越过其中点则光标落到该字符之后（i+1），否则落在其前（i）。
fn indexAtX(text: &str, targetX: f32, size: f32) -> usize {
    let metrics = measureText(text, size);
    let count = text.chars().count();
    for i in 0..count {
        let left = metrics.offsets[i];
        let right = metrics.offsets.get(i + 1).copied().unwrap_or(metrics.width);
        if targetX < (left + right) * 0.5 {
            return i;
        }
    }
    count
}

/// 文本框绘制 / 交互实现。
pub struct InputFieldImpl {
    state: InputFieldState,
    label: String,
    placeholder: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    /// true = 搜索框（放大镜 + 全圆角），false = 普通填充/轮廓输入框。
    search: bool,
    outlined: bool,
}

impl InputFieldImpl {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        state: InputFieldState,
        label: String,
        placeholder: String,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        search: bool,
        outlined: bool,
    ) -> Self {
        Self { state, label, placeholder, x, y, width, height, search, outlined }
    }

    pub fn compose(self, composer: &mut Composer) {
        let scheme = currentColorScheme();
        let style = currentTypography().bodyLarge;
        let focused = self.state.isFocused();
        let (text, cursor) = (self.state.text(), self.state.cursor());
        let selection = self.state.selection();
        let preedit = if focused { self.state.preedit() } else { String::new() };
        let blink = if focused { self.state.blink().get() } else { false };

        // 焦点驱动的闪烁：每 500ms 翻转可见性，定点唤醒宿主，失焦自动注销。
        self.setupBlink(focused);

        // 容器：焦点态主色描边，其余用 outlineVariant。
        let container = if self.outlined { scheme.surface } else { scheme.surfaceContainerHighest };
        drawRRect(
            composer, self.x, self.y, self.width, self.height,
            if self.search { self.height / 2.0 } else { 8.0 }, container,
        );
        let stroke = if focused { scheme.primary } else { scheme.outlineVariant };
        if self.outlined {
            composer.draw(DrawCmd::Rect {
                x: self.x, y: self.y, width: self.width, height: 1.0, color: stroke,
            });
            composer.draw(DrawCmd::Rect {
                x: self.x, y: self.y + self.height - 1.0,
                width: self.width, height: 1.0, color: stroke,
            });
        } else if focused {
            composer.draw(DrawCmd::Rect {
                x: self.x, y: self.y, width: self.width, height: 2.0, color: stroke,
            });
        }

        // 搜索框放大镜 / 普通框标签，决定正文起点。
        let textLeft = if self.search {
            composer.draw(DrawCmd::Text {
                x: self.x + 16.0,
                y: self.y + (self.height - style.fontSize) / 2.0,
                text: "⌕".to_string(), size: 20.0, color: scheme.onSurfaceVariant,
            });
            self.x + 44.0
        } else {
            if !self.label.is_empty() {
                composer.draw(DrawCmd::Text {
                    x: self.x + 14.0, y: self.y + 7.0,
                    text: self.label.clone(), size: 11.0,
                    color: if focused { scheme.primary } else { scheme.onSurfaceVariant },
                });
            }
            self.x + 14.0
        };
        let textY = if self.search {
            self.y + (self.height - style.fontSize) / 2.0
        } else {
            self.y + self.height - style.fontSize - 6.0
        };

        // 选择高亮（半透明主色），绘制在文本之前。
        if let Some((start, end)) = selection {
            if end > start {
                let sx = textLeft + prefixWidth(&text, start, style.fontSize);
                let sw = prefixWidth(&text, end, style.fontSize) - prefixWidth(&text, start, style.fontSize);
                composer.draw(DrawCmd::Rect {
                    x: sx, y: textY, width: sw.max(2.0), height: style.fontSize,
                    color: [scheme.primary[0], scheme.primary[1], scheme.primary[2], 0.35],
                });
            }
        }

        // 正文与光标定位：无组合态时完整绘制文本，光标按真实前缀宽度定位；
        // 有组合态时把 preedit 就地插在光标处（分段绘制 + 下划线）。
        let composing = !preedit.is_empty();
        let beforeW = prefixWidth(&text, cursor, style.fontSize);
        let mut caretX = textLeft + beforeW;

        if text.is_empty() && !composing {
            composer.draw(DrawCmd::Text {
                x: textLeft, y: textY,
                text: self.placeholder.clone(), size: style.fontSize, color: scheme.onSurfaceVariant,
            });
        } else if !composing {
            composer.draw(DrawCmd::Text {
                x: textLeft, y: textY,
                text: text.clone(), size: style.fontSize, color: scheme.onSurface,
            });
        } else {
            // 组合态：光标前文本 + 预编辑文本（主色 + 下划线）+ 光标后文本。
            let before: String = text.chars().take(cursor).collect();
            let after: String = text.chars().skip(cursor).collect();
            if !before.is_empty() {
                composer.draw(DrawCmd::Text {
                    x: textLeft, y: textY, text: before, size: style.fontSize, color: scheme.onSurface,
                });
            }
            composer.draw(DrawCmd::Text {
                x: caretX, y: textY,
                text: preedit.clone(), size: style.fontSize, color: scheme.primary,
            });
            let pw = textWidth(&preedit, style.fontSize);
            composer.draw(DrawCmd::Rect {
                x: caretX, y: textY + style.fontSize - 1.0,
                width: pw.max(2.0), height: 1.0, color: scheme.primary,
            });
            caretX += pw;
            if !after.is_empty() {
                composer.draw(DrawCmd::Text {
                    x: caretX, y: textY, text: after, size: style.fontSize, color: scheme.onSurface,
                });
            }
        }

        // 闪烁光标：焦点 + 可见 + 无选择区时绘制。
        if focused && blink && !self.state.hasSelection() {
            composer.draw(DrawCmd::Rect {
                x: caretX, y: textY + 1.0, width: 2.0, height: style.fontSize - 2.0,
                color: scheme.primary,
            });
        }

        // 交互登记：点击定位 / 拖动选择 + 键盘输入。
        self.registerInteraction(textLeft, textY, style.fontSize);
    }

    /// 注册指针交互：Down 定位光标并开始选择捕获，Move 扩展选择，Up 结束。
    fn registerInteraction(&self, textLeft: f32, textY: f32, font: f32) {
        let state = self.state;
        let text_len = state.text().chars().count();
        let _ = (text_len, textY); // 文本在闭包内实时读取，这里仅占位保持一致
        let x = self.x;
        let y = self.y;
        let w = self.width;
        let h = self.height;
        let font = font;
        let left = textLeft;
        composer_register_pointer(x, y, w, h, move |event| {
            match event.phase {
                PointerPhase::Down => {
                    if !state.isFocused() {
                        state.focus();
                    }
                    let text = state.text();
                    let idx = indexAtX(&text, event.x - left, font);
                    state.beginSelection(idx);
                    true
                }
                PointerPhase::Move => {
                    let text = state.text();
                    let idx = indexAtX(&text, event.x - left, font);
                    state.extendSelectionTo(idx);
                    true
                }
                _ => true,
            }
        });
        // 键盘输入：焦点字段消费语义键（含组合键），非焦点返回 false 让出快捷键。
        let state = self.state;
        currentComposer().registerKey(move |key| state.handleKey(key));
    }

    /// 焦点驱动的 500ms 光标闪烁：用 disposableEffect 绑定 [focused, id]，
    /// 单个持久帧回调按帧时间翻转可见性并请求定点唤醒，失焦 / 注销时 cancel。
    fn setupBlink(&self, focused: bool) {
        let state = self.state;
        let blink = self.blinkHandle();
        disposableEffect(
            &[if focused { 1 } else { 0 }, state.idSignal()],
            move || {
                if !focused {
                    return Box::new(|| {});
                }
                let handle: Rc<RefCell<Option<AnimationHandle>>> = Rc::new(RefCell::new(None));
                let last = Rc::new(RefCell::new(0_i64));
                let h = onAnimationFrame(move |now| {
                    let mut last = last.borrow_mut();
                    if *last == 0 {
                        *last = now;
                        return;
                    }
                    if now - *last >= 500_000_000 {
                        *last = now;
                        let next = !state.blink().get();
                        state.blink().set(next);
                    }
                    requestAnimFrameAfter(0.02);
                });
                *handle.borrow_mut() = Some(h);
                requestAnimFrameAfter(0.02);
                let handle = handle.clone();
                Box::new(move || {
                    if let Some(h) = handle.borrow_mut().take() {
                        h.cancel();
                    }
                })
            },
        );
        let _ = blink;
    }

    fn blinkHandle(&self) -> MutableState<bool> {
        self.state.blink()
    }
}

/// 通过当前 Composer 登记指针区（拆出以便闭包只捕获必要状态）。
fn composer_register_pointer(
    x: f32, y: f32, width: f32, height: f32,
    action: impl Fn(&PointerInputEvent) -> bool + 'static,
) {
    currentComposer().registerPointer(x, y, width, height, action);
}

/// 普通可输入文本框（填充 / 轮廓由 `outlined` 决定）。
#[allow(non_snake_case)]
#[composable]
pub fn InputField(
    state: InputFieldState,
    label: String,
    placeholder: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    outlined: bool,
) {
    let mut composer = currentComposer();
    InputFieldImpl::new(state, label, placeholder, x, y, width, height, false, outlined)
        .compose(&mut composer);
}

/// 可输入搜索框（放大镜 + 全圆角）。
#[allow(non_snake_case)]
#[composable]
pub fn SearchInput(
    state: InputFieldState,
    placeholder: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) {
    let mut composer = currentComposer();
    InputFieldImpl::new(state, String::new(), placeholder, x, y, width, height, true, false)
        .compose(&mut composer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_width_uses_fallback_estimator() {
        // 未注册宿主测量器时使用默认估算：ASCII ≈ 0.55em，CJK ≈ 1em。
        assert!((prefixWidth("ab", 2, 10.0) - 11.0).abs() < 0.001);
        assert!((prefixWidth("中", 1, 10.0) - 10.0).abs() < 0.001);
        assert_eq!(prefixWidth("中文", 2, 10.0), 20.0);
    }

    #[test]
    fn index_at_x_uses_measured_edges() {
        // 默认估算下 "ab" 每字符 5.5px（size=10）。
        assert_eq!(indexAtX("ab", 2.0, 10.0), 0);
        assert_eq!(indexAtX("ab", 8.0, 10.0), 1);
        assert_eq!(indexAtX("ab", 20.0, 10.0), 2);
    }

    #[test]
    fn caret_sits_after_inserted_char_not_before() {
        // 回归：输入一个字符后，光标必须落在字符右侧。
        // 用每字符 20px 的测量器，清空文本光标在 0，输入 '中' 后 cursor=1、
        // 光标 x 应为 textLeft(14) + offsets[1](20) = 34；若错取 offsets[0]=0 会落在 14。
        provideTextMeasurer(Rc::new(|text: &str, _size: f32| {
            let n = text.chars().count();
            TextMetrics {
                width: (n * 20) as f32,
                offsets: (0..=n).map(|i| (i * 20) as f32).collect(),
            }
        }));
        let context = ComposeContext::new();
        let window = context.createWindow();
        let text = mutableStateOf(String::new());
        let focus = mutableStateOf(0_usize);
        let state = InputFieldState::new(text, focus, 1);
        state.focus();
        state.handleKey(&InteractionKey::Character('中'));
        assert_eq!(state.cursor(), 1, "光标状态应在输入字符之后");
        beginInteractionWindow(window);
        context.recompose(window, |_| {
            rustmp_call!(InputField, state, "L".into(), "h".into(), 0.0_f32, 0.0_f32, 200.0_f32, 52.0_f32, false);
        });
        let cmds = context.drawCommands(window);
        let caretX = cmds.iter().find_map(|c| match c {
            DrawCmd::Rect { x, width: 2.0, height, .. } if *height > 2.0 => Some(*x),
            _ => None,
        });
        assert_eq!(caretX, Some(34.0), "光标应画在输入字符右侧 x=34，而非字符前 x=14");
        resetTextMeasurer();
    }

    #[test]
    fn cursor_uses_host_measurer_when_registered() {
        // 注册一个固定每字符 20px 的测量器，验证光标定位跟随宿主真实度量而非估算。
        provideTextMeasurer(Rc::new(|text: &str, _size: f32| {
            let n = text.chars().count();
            TextMetrics {
                width: (n * 20) as f32,
                offsets: (0..=n).map(|i| (i * 20) as f32).collect(),
            }
        }));
        let context = ComposeContext::new();
        let window = context.createWindow();
        let text = mutableStateOf("abc".to_string());
        let focus = mutableStateOf(0_usize);
        let state = InputFieldState::new(text, focus, 1);
        state.focus();
        state.placeCursor(2);
        beginInteractionWindow(window);
        context.recompose(window, |_| {
            rustmp_call!(InputField, state, "L".into(), "h".into(), 0.0_f32, 0.0_f32, 200.0_f32, 52.0_f32, false);
        });
        // 光标 x = textLeft(14) + 前缀2字符真实宽(40) = 54。
        let cmds = context.drawCommands(window);
        let cursor = cmds.iter().find_map(|c| match c {
            DrawCmd::Rect { x, width: 2.0, .. } if (*x - 54.0).abs() < 0.001 => Some(*x),
            _ => None,
        });
        assert!(cursor.is_some(), "光标应按宿主度量定位在 x=54，而非估算的 x=25");
        resetTextMeasurer();
    }

    #[test]
    fn input_field_draws_text_and_selection() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let text = mutableStateOf("hello".to_string());
        let focus = mutableStateOf(0_usize);
        let state = InputFieldState::new(text, focus, 1);
        state.focus();
        state.beginSelection(0);
        state.extendSelectionTo(3);
        beginInteractionWindow(window);
        context.recompose(window, |_| {
            rustmp_call!(
                InputField, state, "Label".to_string(), "hint".to_string(),
                20.0_f32, 30.0_f32, 200.0_f32, 52.0_f32, false
            );
        });
        let cmds = context.drawCommands(window);
        assert!(cmds.iter().any(|c| matches!(c, DrawCmd::Text { text, .. } if text == "hello")));
        assert!(cmds.iter().any(|c| matches!(c, DrawCmd::Rect { color, .. } if (color[3] - 0.35).abs() < 0.001)),
            "选择高亮矩形");
    }

    #[test]
    fn input_field_click_locates_cursor_and_keyboard_edits() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let text = mutableStateOf(String::new());
        let focus = mutableStateOf(0_usize);
        let state = InputFieldState::new(text, focus, 7);
        beginInteractionWindow(window);
        context.recompose(window, |_| {
            rustmp_call!(SearchInput, state, "Type…".to_string(), 10.0_f32, 10.0_f32, 200.0_f32, 40.0_f32);
        });

        assert!(!state.isFocused());
        assert!(dispatchPointer(window, PointerPhase::Down, 100.0, 30.0));
        assert!(state.isFocused(), "点击定位同时抢焦点");
        assert!(dispatchPointer(window, PointerPhase::Up, 100.0, 30.0));
        assert!(dispatchInteractionKey(window, &InteractionKey::Character('h')));
        assert!(dispatchInteractionKey(window, &InteractionKey::Character('i')));
        assert_eq!(state.text(), "hi");
    }

    #[test]
    fn two_fields_click_focus_is_exclusive_even_with_blink_recompose() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let focus = mutableStateOf(0_usize);
        let aText = mutableStateOf(String::new());
        let bText = mutableStateOf(String::new());
        let a = InputFieldState::new(aText, focus, 1);
        let b = InputFieldState::new(bText, focus, 2);
        beginInteractionWindow(window);
        context.recompose(window, |_| {
            rustmp_call!(InputField, a, "A".into(), "a".into(), 10.0_f32, 10.0_f32, 200.0_f32, 50.0_f32, false);
            rustmp_call!(InputField, b, "B".into(), "b".into(), 10.0_f32, 80.0_f32, 200.0_f32, 50.0_f32, false);
        });

        // 点 A 输入 h：只进 A。
        assert!(dispatchPointer(window, PointerPhase::Down, 100.0, 30.0));
        assert!(dispatchPointer(window, PointerPhase::Up, 100.0, 30.0));
        assert!(dispatchInteractionKey(window, &InteractionKey::Character('h')));
        assert_eq!(a.text(), "h");
        assert_eq!(b.text(), "");

        // 模拟闪烁引发的重组（blink 翻转），再次点 B 输入 i：只进 B。
        a.blink().set(!a.blink().get());
        beginInteractionWindow(window);
        context.recompose(window, |_| {
            rustmp_call!(InputField, a, "A".into(), "a".into(), 10.0_f32, 10.0_f32, 200.0_f32, 50.0_f32, false);
            rustmp_call!(InputField, b, "B".into(), "b".into(), 10.0_f32, 80.0_f32, 200.0_f32, 50.0_f32, false);
        });
        assert!(dispatchPointer(window, PointerPhase::Down, 100.0, 100.0));
        assert!(dispatchPointer(window, PointerPhase::Up, 100.0, 100.0));
        assert!(dispatchInteractionKey(window, &InteractionKey::Character('i')));
        assert_eq!(a.text(), "h", "切到 B 后 A 不再接收");
        assert_eq!(b.text(), "i");
    }
}
