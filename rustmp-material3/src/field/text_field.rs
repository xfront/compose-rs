//! `TextField`：读取 `CompositionLocal` 状态后渲染（无字体后端时的近似实现）。

use rustmp_runtime::prelude::*;

use super::common::{
    FieldContainer, FieldInteractionState, IndicatorLine, InputActions, TextFieldState,
};

/// TextField 实现类：持有该控件的全部状态与实现代码。
pub struct TextFieldImpl {
    local: CompositionLocal<TextFieldState>,
    state: TextFieldState,
    interaction: FieldInteractionState,
    container: FieldContainer,
    indicator: IndicatorLine,
}

impl TextFieldImpl {
    fn new(local: CompositionLocal<TextFieldState>, state: TextFieldState) -> Self {
        Self {
            local,
            state,
            interaction: FieldInteractionState::default(),
            container: FieldContainer::default(),
            indicator: IndicatorLine::default(),
        }
    }

    fn compose(mut self, composer: &mut Composer, actions: InputActions, log: &mut Vec<String>) {
        if let InputActions::focused(focused) = actions {
            self.interaction.focused = focused;
        }
        self.state.apply(composer, &actions);
        self.indicator.active = self.interaction.focused;

        let text = composer.read(self.state.value());
        let _ = composer.addNode("text_field");
        log.push(format!(
            "field[{}]:{}:focused={}:local={}",
            self.container.padding as u32,
            text,
            self.indicator.active,
            self.local.raw()
        ));
    }
}

/// 公开组合函数：只做参数转发。
#[allow(non_snake_case)]
#[composable]
pub fn TextField(
    local: CompositionLocal<TextFieldState>,
    actions: InputActions,
    log: &mut Vec<String>,
) {
    let state = composer.current(local);
    TextFieldImpl::new(local, state).compose(&mut composer, actions, log);
}
