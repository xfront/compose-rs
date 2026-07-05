//! Material3 的参数式 `TextField`（宿主 / 实现分离，每个控件独立文件）。
//!
//! * [`TextFieldHost`]：提供控件私有状态（`CompositionLocal`）；
//! * [`TextField`]：读取状态后渲染，输入事件收敛为 [`InputActions`]；
//! * 共享状态类型见 `common`。

mod common;
mod input_field;
mod input_field_state;
mod otp_input;
mod text_field;
mod text_field_host;

pub use common::{
    FieldContainer, FieldInteractionState, IndicatorLine, InputActions, TextFieldState,
};
pub use input_field::{InputField, InputFieldImpl, SearchInput};
pub use input_field_state::InputFieldState;
pub use otp_input::{
    rememberOtpInputState, OtpInput, OtpInputImpl, OtpInputState,
};
pub use text_field::{TextField, TextFieldImpl};
pub use text_field_host::{TextFieldHost, TextFieldHostImpl};
