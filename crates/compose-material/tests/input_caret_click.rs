//! 回归用例：输入框点击可定位光标到任意字符位置。

use std::time::{Duration, Instant};

use compose::foundation::{Color, Constraints};
use compose::layout::{
    Alignment, DrawCmd, Modifier, create_root_node, dispatch_click_at, draw_tree, hit_test,
    perform_layout,
};
use compose::material::{ColorScheme, MaterialTheme};
use compose::runtime::{Composer, Composition, Recomposer, advance_frame, mutable_state_of};
use compose_material::{InputBackspace, InputChar, TextField};

fn setup(
    text: &str,
) -> (
    compose::layout::NodeRef,
    compose::runtime::MutableState<String>,
) {
    let root = create_root_node(Alignment::TopStart);
    let value = mutable_state_of(text.to_string());
    let comp = Composition::new(root.clone());
    let v2 = value;
    comp.set_content(move || {
        MaterialTheme(ColorScheme::light(), move || {
            TextField(v2, "type…", Modifier::new().fill_max_width());
        });
    });
    perform_layout(root.clone(), Constraints::tight(400.0, 200.0));
    (root, value)
}

/// 光标竖线（2 宽、primary 色）的 x；530ms 闪烁，轮询一个周期。
///
/// 每轮先 `advance_frame` 泵帧驱动：聚焦字段的 `caret_blink_driver` 会把该节点连同祖先链
/// 标为绘制失效，绘制闭包才会重跑并重新采样闪烁相位——与生产帧循环同一通路。无头测试若
/// 不泵帧，增量绘制缓存会把首帧采到的相位冻结（亮/灭全看第一次采样撞到哪一半）。
fn caret_x(root: compose::layout::NodeRef, primary: Color) -> Option<f32> {
    let deadline = Instant::now() + Duration::from_millis(1300);
    loop {
        advance_frame(1.0 / 60.0);
        Recomposer::recompose_pending();
        perform_layout(root.clone(), Constraints::tight(400.0, 200.0));
        for c in draw_tree(root.clone()) {
            if let DrawCmd::FillRect { x, w, h, color, .. } = c {
                if (w - 2.0).abs() < 0.01 && h > 5.0 && color == primary {
                    return Some(x);
                }
            }
        }
        if Instant::now() > deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
}

fn click_at(root: compose::layout::NodeRef, x: f32) {
    // TextField 将 400ms 内的连续点击视为双击；光标定位用例必须排除全选替换。
    std::thread::sleep(Duration::from_millis(410));
    let (t, _, _) = hit_test(root.clone(), x, 22.0).expect("应命中输入框");
    assert!(dispatch_click_at(t, x, 22.0), "点击应被消费");
    Recomposer::recompose_pending();
    perform_layout(root, Constraints::tight(400.0, 200.0));
}

#[test]
fn click_positions_caret_between_chars() {
    let (root, value) = setup("abcd");
    let primary = ColorScheme::light().primary;

    // 点击最左（'a' 之前）→ 光标索引 0
    click_at(root.clone(), 14.0);
    let at0 = caret_x(root.clone(), primary);
    // 点击靠右（末尾）→ 光标索引 4
    click_at(root.clone(), 200.0);
    let at_end = caret_x(root.clone(), primary);
    println!("caret@0={at0:?} caret@end={at_end:?}");
    assert!(at0.is_some() && at_end.is_some(), "两处都应显示光标");
    assert!(
        at0.unwrap() < at_end.unwrap() - 8.0,
        "点击左侧时光标应更靠左"
    );

    // 点击中间（约第 2 个字符后）→ 输入应插入该处而非末尾
    // 16dp 左内边距 + `body_large` 16px（启发式字宽 ≈ 8.8）⇒ 第 2 字边界落在 ~33.6
    click_at(root, 34.0);
    InputChar('X');
    Recomposer::recompose_pending();
    let s = value.read_clone();
    println!("after insert: {s:?}");
    assert_ne!(s, "abcd_x", "不应追加到末尾");
    assert!(
        s.starts_with("ab") && s.contains('X'),
        "X 应插在点击处：{s:?}"
    );

    // 退格删除光标前一位（即刚插入的 X）
    InputBackspace();
    Recomposer::recompose_pending();
    assert_eq!(value.read_clone(), "abcd", "退格应删除光标前一位");
}

fn fast_click(root: compose::layout::NodeRef, x: f32) {
    let (t, _, _) = hit_test(root.clone(), x, 22.0).expect("应命中输入框");
    assert!(dispatch_click_at(t, x, 22.0), "点击应被消费");
    Recomposer::recompose_pending();
    perform_layout(root, Constraints::tight(400.0, 200.0));
}

/// 选区高亮矩形 `(x, w)`；非重命名字段用 primary 28% alpha。
fn selection_rect(root: compose::layout::NodeRef) -> Option<(f32, f32)> {
    let hl = ColorScheme::light().primary.with_alpha(0.28);
    draw_tree(root).into_iter().find_map(|c| match c {
        DrawCmd::FillRect { x, w, color, .. } if color == hl => Some((x, w)),
        _ => None,
    })
}

/// 连续双击在「全选」与「选中词」之间切换。
#[test]
fn double_click_toggles_select_all_and_word() {
    let (root, _) = setup("hello world");

    // 首次点击聚焦（单击），其后 400ms 内每次点击都是双击。
    fast_click(root.clone(), 40.0);
    fast_click(root.clone(), 40.0);
    let all = selection_rect(root.clone()).expect("首次双击应全选");
    assert!(all.1 > 30.0, "全选高亮应覆盖整串，实际 {all:?}");

    // 第二次双击：切到选中词（点击处落在 'hello' 内）。
    fast_click(root.clone(), 40.0);
    let word = selection_rect(root.clone()).expect("再次双击应选词");
    assert!(
        word.1 < all.1 && word.1 > 0.0,
        "选词高亮应窄于全选：word={word:?} all={all:?}"
    );

    // 第三次双击：回到全选。
    fast_click(root.clone(), 40.0);
    let all_again = selection_rect(root).expect("第三次双击应回到全选");
    assert!(
        (all_again.1 - all.1).abs() < 1.0,
        "再次切换应恢复全选宽度：{all_again:?} vs {all:?}"
    );
}
