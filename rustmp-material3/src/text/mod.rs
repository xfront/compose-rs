//! Material3 `Text` 控件族（每个控件独立文件）。
//!
//! * [`Text`]：读取 `LocalContentColor` 发射文本；
//! * [`TextWithCurrentStyle`]：使用当前 `LocalTextStyle` 的便捷入口；
//! * [`estimateTextWidth`]：无字体度量 API 时的近似宽度（供本 crate 各控件复用）。

mod common;
mod text;
mod text_with_current_style;

pub use common::estimateTextWidth;
pub use text::Text;
pub use text_with_current_style::TextWithCurrentStyle;
