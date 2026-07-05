//! OTP 输入控件：把「绘制 + 状态逻辑 + 点击/键盘交互」全部内聚在控件内部。
//!
//! 对齐 Compose 的自定义可组合控件：`OtpInputState` 是控件状态持有者（宿主创建一次，
//! 跨重组复用），`OtpInput` 是公开组合入口，`OtpInputImpl` 持有实现代码。
//! 交互通过 runtime 的控件自登记机制完成——控件自己在组合期登记命中矩形与键盘处理器，
//! 事件层只做通用路由，不再依赖 example 层的 `Click` 枚举与特判分支。

use rustmp_ui::Modifier;
use rustmp_runtime::prelude::*;

use crate::common::drawRRect;
use crate::currentColorScheme;
use crate::estimateTextWidth;

/// OTP 格子数量。
const SLOT_COUNT: usize = 4;

/// OTP 输入状态持有者：数字与焦点下标，以及全部输入逻辑（控件的真源）。
#[derive(Clone, Debug, PartialEq)]
pub struct OtpInputState {
    digits: MutableState<[char; SLOT_COUNT]>,
    focus: MutableState<usize>,
}

impl OtpInputState {
    pub fn new(digits: MutableState<[char; SLOT_COUNT]>, focus: MutableState<usize>) -> Self {
        Self { digits, focus }
    }

    /// 由一组初值创建（便捷构造，宿主在组合外调用）。
    pub fn fromValue(digits: [char; SLOT_COUNT], focus: usize) -> Self {
        Self::new(mutableStateOf(digits), mutableStateOf(focus))
    }

    pub fn digits(&self) -> MutableState<[char; SLOT_COUNT]> {
        self.digits
    }

    pub fn focus(&self) -> MutableState<usize> {
        self.focus
    }

    pub fn currentDigits(&self) -> [char; SLOT_COUNT] {
        self.digits.get()
    }

    pub fn currentFocus(&self) -> usize {
        self.focus.get().min(SLOT_COUNT - 1)
    }

    /// 聚焦指定格。
    pub fn focusAt(&self, index: usize) {
        self.focus.set(index.min(SLOT_COUNT - 1));
    }

    /// 写入数字并前进到相邻下一格（末格停在末格，覆盖写）。
    pub fn write(&self, digit: char) {
        let mut next = self.digits.get();
        let at = self.currentFocus();
        next[at] = digit;
        self.digits.set(next);
        self.focus.set((at + 1).min(SLOT_COUNT - 1));
    }

    /// 退格：当前格非空则清空；已空则回退一格并清空。
    pub fn backspace(&self) {
        let mut next = self.digits.get();
        let at = self.currentFocus();
        if next[at] != '\0' {
            next[at] = '\0';
            self.digits.set(next);
        } else if at > 0 {
            next[at - 1] = '\0';
            self.digits.set(next);
            self.focus.set(at - 1);
        }
    }

    pub fn focusLeft(&self) {
        let at = self.currentFocus();
        self.focus.set(at.saturating_sub(1));
    }

    pub fn focusRight(&self) {
        let at = self.currentFocus();
        self.focus.set((at + 1).min(SLOT_COUNT - 1));
    }

    /// 消费一个语义按键：数字/退格/左右方向被处理返回 true，其余返回 false 交给全局快捷键。
    pub fn handleKey(&self, key: &InteractionKey) -> bool {
        match key {
            InteractionKey::Character(c) if c.is_ascii_digit() => {
                self.write(*c);
                true
            }
            InteractionKey::Backspace | InteractionKey::Delete => {
                self.backspace();
                true
            }
            InteractionKey::ArrowLeft => {
                self.focusLeft();
                true
            }
            InteractionKey::ArrowRight => {
                self.focusRight();
                true
            }
            _ => false,
        }
    }
}

/// 记住一个 OTP 状态持有者（初值全空，焦点在首格）。
pub fn rememberOtpInputState() -> OtpInputState {
    OtpInputState::fromValue(['\0'; SLOT_COUNT], 0)
}

/// OTP 输入实现：持有全部绘制与交互登记代码。
pub struct OtpInputImpl {
    state: OtpInputState,
    x: f32,
    y: f32,
    boxW: f32,
}

impl OtpInputImpl {
    pub fn new(state: OtpInputState, x: f32, y: f32, boxW: f32) -> Self {
        Self { state, x, y, boxW }
    }

    /// 格子尺寸：高 56，间距 12。
    fn cellGeometry(&self, index: usize) -> (f32, f32, f32, f32) {
        let bx = self.x + index as f32 * (self.boxW + 12.0);
        (bx, self.y, self.boxW, 56.0)
    }

    pub fn compose(self, composer: &mut Composer) {
        let scheme = currentColorScheme();
        let digits = self.state.currentDigits();
        let focus = self.state.currentFocus();

        for index in 0..SLOT_COUNT {
            let (bx, by, bw, bh) = self.cellGeometry(index);
            let selected = index == focus;
            // 容器：焦点格用次色填充 + 主色描边，其余用高容器色。
            drawRRect(
                composer, bx, by, bw, bh, 8.0,
                if selected { scheme.secondaryContainer } else { scheme.surfaceContainerHigh },
            );
            if selected {
                composer.draw(DrawCmd::Rect {
                    x: bx, y: by, width: bw, height: 2.0, color: scheme.primary,
                });
                composer.draw(DrawCmd::Rect {
                    x: bx, y: by + bh - 2.0, width: bw, height: 2.0, color: scheme.primary,
                });
                composer.draw(DrawCmd::Rect {
                    x: bx, y: by, width: 2.0, height: bh, color: scheme.primary,
                });
                composer.draw(DrawCmd::Rect {
                    x: bx + bw - 2.0, y: by, width: 2.0, height: bh, color: scheme.primary,
                });
            }
            // 字形：空格显示居中点，有值显示数字。
            let empty = digits[index] == '\0';
            let glyph = if empty { "·".to_string() } else { digits[index].to_string() };
            let glyph_w = estimateTextWidth(&glyph, 20.0);
            composer.draw(DrawCmd::Text {
                x: bx + bw * 0.5 - glyph_w * 0.5,
                y: by + 14.0,
                text: glyph,
                size: 20.0,
                color: if empty { scheme.onSurfaceVariant } else { scheme.onSurface },
            });

            // 控件内部登记点击：聚焦该格（闭包捕获 Copy 状态句柄，直接写）。
            let state = self.state.clone();
            composer.registerHit(bx, by - 4.0, bw, bh + 8.0, move || state.focusAt(index));
        }

        // 控件内部登记键盘处理器：只消费输入键，其余返回 false 交给全局快捷键。
        let state = self.state.clone();
        composer.registerKey(move |key| state.handleKey(key));
    }
}

/// OTP 输入组合入口：公开函数只做参数转发，实现落在 `OtpInputImpl`。
#[allow(non_snake_case)]
#[composable]
pub fn OtpInput(modifier: Modifier, state: OtpInputState, boxW: f32) {
    let (x, y) = modifier.offsetValue();

    OtpInputImpl::new(state, x, y, boxW).compose(&mut composer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn otp_state_write_backspace_and_focus_stay_internal() {
        let state = OtpInputState::fromValue(['\0'; 4], 0);
        state.write('1');
        assert_eq!(state.currentDigits(), ['1', '\0', '\0', '\0']);
        assert_eq!(state.currentFocus(), 1);
        state.write('2');
        state.write('3');
        state.write('4');
        assert_eq!(state.currentDigits(), ['1', '2', '3', '4']);
        assert_eq!(state.currentFocus(), 3, "写满后焦点停在末格");

        // 写满后重新聚焦首格输入：前进到相邻下一格，不是末格。
        state.focusAt(0);
        state.write('9');
        assert_eq!(state.currentDigits(), ['9', '2', '3', '4']);
        assert_eq!(state.currentFocus(), 1);

        // 退格：当前格非空只清当前格；空则回退一格并清空。
        state.focusAt(3);
        state.backspace();
        assert_eq!(state.currentDigits(), ['9', '2', '3', '\0']);
        assert_eq!(state.currentFocus(), 3);
        state.backspace();
        assert_eq!(state.currentDigits(), ['9', '2', '\0', '\0']);
        assert_eq!(state.currentFocus(), 2);
    }

    #[test]
    fn otp_state_handle_key_consumes_only_input_keys() {
        let state = OtpInputState::fromValue(['\0'; 4], 0);
        assert!(state.handleKey(&InteractionKey::Character('7')));
        assert_eq!(state.currentDigits(), ['7', '\0', '\0', '\0']);
        assert!(state.handleKey(&InteractionKey::Backspace));
        assert_eq!(state.currentDigits(), ['\0', '\0', '\0', '\0']);
        assert!(state.handleKey(&InteractionKey::ArrowLeft));
        assert!(state.handleKey(&InteractionKey::ArrowRight));
        // Escape / 字母键让给全局快捷键。
        assert!(!state.handleKey(&InteractionKey::Escape));
        assert!(!state.handleKey(&InteractionKey::Character('a')));
    }

    #[test]
    fn otp_control_draws_and_registers_interaction() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let state = OtpInputState::fromValue(['\0'; 4], 1);
        beginInteractionWindow(window);
        context.recompose(window, |_| {
            rustmp_call!(OtpInput, Modifier::new().offset(20.0_f32, 54.0_f32), state.clone(), 52.0_f32);
        });

        // 控件内部发出 4 个圆角容器 + 焦点格描边 + 4 段文本。
        let commands = context.drawCommands(window);
        let rr_count = commands
            .iter()
            .filter(|c| matches!(c, DrawCmd::RRect { radius: 8.0, .. }))
            .count();
        assert_eq!(rr_count, 4, "四格容器由控件内部绘制");

        // 控件内部登记点击（聚焦某格）与键盘处理器。
        assert!(containsHit(window, 20.0 + 52.0 + 6.0 + 10.0, 60.0), "第 2 格命中区");
        state.focusAt(0);
        assert!(hitInteraction(window, 20.0 + 10.0, 60.0), "点击首格");
        assert_eq!(state.currentFocus(), 0, "点击由控件闭包聚焦对应格");
        assert!(dispatchInteractionKey(window, &InteractionKey::Character('5')));
        assert_eq!(state.currentDigits(), ['5', '\0', '\0', '\0'], "键盘由控件内部消费");
    }
}
