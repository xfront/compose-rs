//! Material3 选择控件（每个控件独立文件）。
//!
//! [`Checkbox`] / [`TriStateCheckbox`] / [`RadioButton`] / [`Switch`] / [`Slider`]；
//! 共享的 [`CheckboxState`] / [`SelectionDefaults`] / [`sliderGeometry`] 见 `common`。

mod common;
mod checkbox;
mod tri_state_checkbox;
mod radio_button;
mod spin_box;
mod switch;
mod slider;

pub use common::{CheckboxState, SelectionDefaults, sliderGeometry};
pub use spin_box::SpinBox;
pub use checkbox::Checkbox;
pub use tri_state_checkbox::TriStateCheckbox;
pub use radio_button::{RadioButton, RadioGroup, RadioGroupState};
pub use switch::Switch;
pub use slider::Slider;
