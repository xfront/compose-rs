//! 文本测量桥接：让平台无关的控件能拿到宿主真实字体的字形宽度。
//!
//! 控件（如 `InputField`）的光标 / 选择高亮必须与文本渲染用同一套字体度量，
//! 否则会错位。宿主（desktop）在初始化时用真实字体（valo Paragraph）注册一个
//! 测量闭包；未注册时回退到字符分类估算，保证无宿主的单元测试仍可运行。
//!
//! 状态挂在运行时扩展槽，无新增 thread_local / 全局静态单元。

use crate::runtime::extension;
use std::cell::RefCell;
use std::rc::Rc;

/// 测量结果：整段宽度 + 每个字符边界处的 x 偏移（相对起点）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextMetrics {
    pub width: f32,
    /// 段落行高（含 ascent + descent），供控件做垂直居中；未注册真实测量器时为近似值。
    pub height: f32,
    /// 长度为 `text.chars().count() + 1`；`offsets[i]` 是第 i 个字符的**左边缘**，
    /// `offsets[n]`（末尾）等于前 n 个字符的总宽，即光标位于第 n 个字符之后的 x。
    /// 与 valo `caret_for_offset` 对齐（UTF-8 字节下标换算为字符下标后）。
    pub offsets: Vec<f32>,
}

/// 宿主注册的测量函数类型：给定文本与字号，返回真实排版度量。
pub type MeasureTextFn = dyn Fn(&str, f32) -> TextMetrics;

fn default_measure(text: &str, size: f32) -> TextMetrics {
    // offsets[0] = 0（第 0 字符左边缘），后续逐字符累加，末尾 = 总宽。
    let mut offsets = Vec::with_capacity(text.chars().count() + 1);
    offsets.push(0.0);
    let mut acc = 0.0_f32;
    for ch in text.chars() {
        acc += if ch.is_ascii() {
            size * 0.55
        } else {
            size
        };
        offsets.push(acc);
    }
    TextMetrics { width: acc, height: size * 1.2, offsets }
}

#[derive(Clone)]
struct TextMeasurer(Rc<MeasureTextFn>);

impl Default for TextMeasurer {
    fn default() -> Self {
        Self(Rc::new(default_measure))
    }
}

fn measureSlot() -> Rc<RefCell<TextMeasurer>> {
    extension::<TextMeasurer>()
}

/// 宿主注册真实字体测量闭包。
pub fn provideTextMeasurer(measure: Rc<MeasureTextFn>) {
    measureSlot().borrow_mut().0 = measure;
}

/// 恢复默认估算测量器（测试 / 无宿主环境用）。
pub fn resetTextMeasurer() {
    *measureSlot().borrow_mut() = TextMeasurer::default();
}

/// 用当前测量器测量文本；永远返回度量（未注册时为估算）。
pub fn measureText(text: &str, size: f32) -> TextMetrics {
    (measureSlot().borrow().0)(text, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_measure_returns_char_boundaries() {
        let m = measureText("ab中", 10.0);
        // offsets[i] = 第 i 字符左边缘；末尾 offsets[3] = 总宽。
        assert_eq!(m.offsets.len(), 4);
        assert!((m.offsets[0] - 0.0).abs() < 0.001);
        assert!((m.offsets[1] - 5.5).abs() < 0.001);
        assert!((m.offsets[2] - 11.0).abs() < 0.001);
        assert!((m.offsets[3] - 21.0).abs() < 0.001);
        assert!((m.width - 21.0).abs() < 0.001);
    }
}
