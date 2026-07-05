//! `TextField` 家族共享的状态与装饰类型。

use rustmp_runtime::prelude::*;

/// 输入动作收敛入口：ui 基础层事件模型（`pointer::pointerEventToActions` 产出，
/// TextField 消费），经 re-export 保持 `rustmp::material3::InputActions` 门面不变。
pub use rustmp_ui::InputActions;

/// 控件私有状态类。
#[derive(Clone, Debug, PartialEq)]
pub struct TextFieldState {
    value: MutableState<String>,
    focused: bool,
    shift: bool,
}

impl TextFieldState {
    pub fn new(value: MutableState<String>) -> Self {
        Self {
            value,
            focused: false,
            shift: false,
        }
    }

    pub fn value(&self) -> MutableState<String> {
        self.value
    }

    pub(crate) fn apply(&mut self, composer: &mut Composer, action: &InputActions) {
        match action {
            InputActions::char(ch) => {
                let mut text = composer.read(self.value);
                if self.shift {
                    text.push(ch.to_ascii_uppercase());
                } else {
                    text.push(*ch);
                }
                composer.write(self.value, text);
            }
            InputActions::backspace => {
                let mut text = composer.read(self.value);
                text.pop();
                composer.write(self.value, text);
            }
            InputActions::commit(pending) | InputActions::preedit(pending) => {
                let mut text = composer.read(self.value);
                text.push_str(pending);
                composer.write(self.value, text);
            }
            InputActions::focused(focused) => self.focused = *focused,
            InputActions::set_shift(shift) => self.shift = *shift,
            _ => {}
        }
    }
}

/// 交互状态（对应 Compose 的 MutableInteractionSource 语义）。
#[derive(Clone, Debug, PartialEq)]
pub struct FieldInteractionState {
    hovered: bool,
    pub(crate) focused: bool,
}

impl Default for FieldInteractionState {
    fn default() -> Self {
        Self {
            hovered: false,
            focused: false,
        }
    }
}

/// 装饰/容器。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldContainer {
    pub(crate) padding: f32,
}

impl Default for FieldContainer {
    fn default() -> Self {
        Self { padding: 8.0 }
    }
}

/// 指示线。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IndicatorLine {
    pub(crate) active: bool,
}
