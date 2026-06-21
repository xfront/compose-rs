//! `TextFieldHost`：提供控件私有状态，再转交 [`TextField`]。

use rustmp_runtime::prelude::*;

use super::common::{InputActions, TextFieldState};
use super::text_field::TextField;

/// TextField 宿主实现类：提供控件私有状态，再转交 TextField。
pub struct TextFieldHostImpl {
    local: CompositionLocal<TextFieldState>,
    value: MutableState<String>,
    actions: InputActions,
}

impl TextFieldHostImpl {
    fn new(
        local: CompositionLocal<TextFieldState>,
        value: MutableState<String>,
        actions: InputActions,
    ) -> Self {
        Self {
            local,
            value,
            actions,
        }
    }

    fn compose(self, composer: &mut Composer, log: &mut Vec<String>) {
        let state = TextFieldState::new(self.value);
        composer.provide(self.local, state, || {
            rustmp_call!(TextField, self.local, self.actions.clone(), log);
        });
    }
}

/// 公开宿主组合函数：只做参数转发。
#[allow(non_snake_case)]
#[composable]
pub fn TextFieldHost(
    local: CompositionLocal<TextFieldState>,
    value: MutableState<String>,
    actions: InputActions,
    log: &mut Vec<String>,
) {
    TextFieldHostImpl::new(local, value, actions).compose(&mut composer, log);
}
