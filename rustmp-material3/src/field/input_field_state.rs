//! 文本输入状态持有者：文本、光标、选择区与焦点收进一个可跨组合存活的句柄。
//!
//! 参照 `OtpInputState`：句柄本身 `Copy`，组合外创建一次传入控件；控件内部登记
//! 点击抢焦点 / 定位光标与键盘输入，闭包捕获句柄直接写状态。焦点用共享的
//! `MutableState<usize>`（0 表示无焦点）实现同页互斥；剪贴板经 runtime 桥接槽
//! 与宿主对接，保持 material3 平台无关。

use rustmp_runtime::prelude::*;

/// 选择区：字符下标区间 `[start, end)`；`None` 表示无选择。
pub type SelectionRange = Option<(usize, usize)>;

/// 一个可输入字段的状态句柄。
#[derive(Clone, Copy, Debug)]
pub struct InputFieldState {
    text: MutableState<String>,
    cursor: MutableState<usize>,
    /// 选择锚点：Some(字符下标) 表示正在选择，配合 cursor 构成区间。
    anchor: MutableState<Option<usize>>,
    /// 光标闪烁可见性（由控件帧回调翻转）。
    blink: MutableState<bool>,
    /// 输入法组合中的预编辑文本（未提交，绘制时临时显示）。
    preedit: MutableState<String>,
    /// 当前焦点字段 id；0 表示无焦点。同一页面所有输入框共享此状态。
    focusedId: MutableState<usize>,
    /// 本字段 id（非 0），由调用方分配。
    id: usize,
}

impl InputFieldState {
    /// 创建一个字段状态。`focusedId` 为同组共享焦点槽，`id` 须唯一且非 0。
    pub fn new(text: MutableState<String>, focusedId: MutableState<usize>, id: usize) -> Self {
        Self {
            text,
            cursor: mutableStateOf(0),
            anchor: mutableStateOf(None),
            blink: mutableStateOf(true),
            preedit: mutableStateOf(String::new()),
            focusedId,
            id: id.max(1),
        }
    }

    /// 当前文本快照。
    pub fn text(&self) -> String {
        self.text.get()
    }

    /// 文本状态句柄（供外部读取，如搜索过滤）。
    pub fn value(&self) -> MutableState<String> {
        self.text
    }

    /// 当前光标位置（字符下标，非字节）。
    pub fn cursor(&self) -> usize {
        self.cursor.get().min(self.chars().len())
    }

    /// 光标闪烁可见性状态句柄（控件读取它登记依赖，帧回调翻转）。
    pub fn blink(&self) -> MutableState<bool> {
        self.blink
    }

    /// effect keys 用的稳定 id 信号。
    pub fn idSignal(&self) -> u64 {
        self.id as u64
    }

    /// 当前预编辑文本（未提交）。
    pub fn preedit(&self) -> String {
        self.preedit.get()
    }

    /// 更新预编辑文本（组合中）。
    fn setPreedit(&self, text: &str) {
        self.preedit.set(text.to_string());
        self.blink.set(true);
    }

    fn chars(&self) -> Vec<char> {
        self.text.get().chars().collect()
    }

    /// 当前选择区（已归一化为 start <= end）。
    pub fn selection(&self) -> SelectionRange {
        let anchor = self.anchor.get()?;
        let cursor = self.cursor();
        Some((anchor.min(cursor), anchor.max(cursor)))
    }

    /// 是否有非空选择区。
    pub fn hasSelection(&self) -> bool {
        self.selection().is_some_and(|(s, e)| e > s)
    }

    /// 本字段是否持有焦点。
    pub fn isFocused(&self) -> bool {
        self.focusedId.get() == self.id
    }

    /// 抢占焦点，清空选择并把光标移到文本末尾。
    pub fn focus(&self) {
        self.focusedId.set(self.id);
        let end = self.chars().len();
        self.anchor.set(None);
        self.cursor.set(end);
        self.blink.set(true);
        self.preedit.set(String::new());
    }

    /// 以字符下标定位光标（点击定位用），清空选择。
    pub fn placeCursor(&self, index: usize) {
        self.anchor.set(None);
        self.cursor.set(index.min(self.chars().len()));
        self.blink.set(true);
    }

    /// 开始一次选择：锚点固定到 `index`，光标也移到该处。
    pub fn beginSelection(&self, index: usize) {
        let at = index.min(self.chars().len());
        self.anchor.set(Some(at));
        self.cursor.set(at);
    }

    /// 拖动更新选择端点（锚点不变）。
    pub fn extendSelectionTo(&self, index: usize) {
        if self.anchor.get().is_some() {
            self.cursor.set(index.min(self.chars().len()));
        }
    }

    /// 主动释放焦点（仅当焦点在本字段）。
    pub fn blur(&self) {
        if self.isFocused() {
            self.focusedId.set(0);
        }
    }

    /// 光标 / 选择区整体左移一格（不越过开头）。
    pub fn moveLeft(&self) {
        let at = self.cursor();
        self.cursor.set(at.saturating_sub(1));
        self.anchor.set(None);
    }

    /// 光标 / 选择区整体右移一格（不越过末尾）。
    pub fn moveRight(&self) {
        let at = self.cursor().min(self.chars().len());
        self.cursor.set((at + 1).min(self.chars().len()));
        self.anchor.set(None);
    }

    pub fn moveHome(&self) {
        self.cursor.set(0);
        self.anchor.set(None);
    }

    pub fn moveEnd(&self) {
        self.cursor.set(self.chars().len());
        self.anchor.set(None);
    }

    /// Shift+方向：从锚点扩展选择（首次以当前光标为锚点）。
    pub fn selectBy(&self, delta: isize, toEdge: bool) {
        let len = self.chars().len();
        let cursor = self.cursor();
        let anchor = self.anchor.get().unwrap_or(cursor);
        let target = if toEdge {
            if delta < 0 { 0 } else { len }
        } else {
            (cursor as isize + delta).clamp(0, len as isize) as usize
        };
        self.anchor.set(Some(anchor));
        self.cursor.set(target);
    }

    /// 全选。
    pub fn selectAll(&self) {
        let len = self.chars().len();
        self.anchor.set(Some(0));
        self.cursor.set(len);
    }

    /// 删除选择区（若有）并把光标置于区间起点；返回是否实际删除。
    fn removeSelection(&self) -> bool {
        let Some((start, end)) = self.selection() else { return false };
        if end <= start {
            self.anchor.set(None);
            return false;
        }
        let mut chars = self.chars();
        chars.drain(start..end);
        self.text.set(chars.into_iter().collect());
        self.cursor.set(start);
        self.anchor.set(None);
        true
    }

    /// 在当前光标处插入一段文本（先消费选择区），返回是否实际写入。
    pub fn insertText(&self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        self.removeSelection();
        let mut chars = self.chars();
        let at = self.cursor().min(chars.len());
        let count = text.chars().count();
        for (offset, ch) in text.chars().enumerate() {
            chars.insert(at + offset, ch);
        }
        self.text.set(chars.into_iter().collect());
        self.cursor.set(at + count);
        self.blink.set(true);
        true
    }

    /// 在当前光标处插入单个字符（兼容旧接口）。
    pub fn insert(&self, ch: char) -> bool {
        self.insertText(&ch.to_string())
    }

    /// 删除光标前一个字符；若有选择区则先删除选择区。
    pub fn backspace(&self) -> bool {
        if self.hasSelection() {
            return self.removeSelection();
        }
        let mut chars = self.chars();
        let at = self.cursor();
        if at == 0 {
            return false;
        }
        chars.remove(at - 1);
        self.text.set(chars.into_iter().collect());
        self.cursor.set(at - 1);
        true
    }

    /// 删除光标所在字符；若有选择区则先删除选择区。
    pub fn delete(&self) -> bool {
        if self.hasSelection() {
            return self.removeSelection();
        }
        let mut chars = self.chars();
        let at = self.cursor();
        if at >= chars.len() {
            return false;
        }
        chars.remove(at);
        self.text.set(chars.into_iter().collect());
        self.cursor.set(at);
        true
    }

    /// 选中文本（供 Copy / Cut）；无选择返回 None。
    pub fn selectedText(&self) -> Option<String> {
        let (start, end) = self.selection()?;
        if end <= start {
            return None;
        }
        Some(self.chars()[start..end].iter().collect())
    }

    /// 剪切：复制选区到剪贴板桥接槽并删除选区。
    pub fn cut(&self) -> bool {
        let Some(text) = self.selectedText() else { return false };
        offerCopy(text);
        self.removeSelection()
    }

    /// 复制：把选区写入剪贴板桥接槽。
    pub fn copy(&self) -> bool {
        let Some(text) = self.selectedText() else { return false };
        offerCopy(text);
        true
    }

    /// 粘贴：从桥接槽取文本插入。
    pub fn paste(&self) -> bool {
        let Some(text) = takePaste() else { return false };
        self.insertText(&text)
    }

    /// 处理控件语义按键。仅当本字段持有焦点时返回 true（消费），
    /// 否则返回 false 让事件继续分发给其它控件 / 全局快捷键。
    pub fn handleKey(&self, key: &InteractionKey) -> bool {
        if !self.isFocused() {
            return false;
        }
        match key {
            InteractionKey::Character(ch) => {
                self.preedit.set(String::new());
                self.insert(*ch)
            }
            InteractionKey::Commit(pending) => {
                self.preedit.set(String::new());
                self.insertText(pending)
            }
            InteractionKey::Preedit(text) => {
                self.setPreedit(text);
                true
            }
            InteractionKey::ImeDisabled => {
                self.preedit.set(String::new());
                true
            }
            InteractionKey::Backspace => self.backspace(),
            InteractionKey::Delete => self.delete(),
            InteractionKey::ArrowLeft => { self.moveLeft(); true }
            InteractionKey::ArrowRight => { self.moveRight(); true }
            InteractionKey::Home => { self.moveHome(); true }
            InteractionKey::End => { self.moveEnd(); true }
            InteractionKey::SelectLeft => { self.selectBy(-1, false); true }
            InteractionKey::SelectRight => { self.selectBy(1, false); true }
            InteractionKey::SelectHome => { self.selectBy(-1, true); true }
            InteractionKey::SelectEnd => { self.selectBy(1, true); true }
            InteractionKey::SelectAll => { self.selectAll(); true }
            InteractionKey::Copy => self.copy(),
            InteractionKey::Cut => self.cut(),
            InteractionKey::Paste => self.paste(),
            InteractionKey::Enter | InteractionKey::Escape => {
                self.blur();
                false
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(initial: &str, id: usize) -> (InputFieldState, MutableState<usize>) {
        let focus = mutableStateOf(0_usize);
        let state = InputFieldState::new(mutableStateOf(initial.to_string()), focus, id);
        (state, focus)
    }

    #[test]
    fn input_field_edits_at_cursor() {
        let (state, _) = field("", 1);
        state.focus();
        assert!(state.handleKey(&InteractionKey::Character('a')));
        assert!(state.handleKey(&InteractionKey::Character(' ')));
        assert!(state.handleKey(&InteractionKey::Character('b')));
        assert_eq!(state.text(), "a b");
        assert_eq!(state.cursor(), 3);

        state.moveLeft();
        state.moveLeft();
        assert_eq!(state.cursor(), 1);
        assert!(state.handleKey(&InteractionKey::Character('X')));
        assert_eq!(state.text(), "aX b");
        assert!(state.handleKey(&InteractionKey::Backspace));
        assert_eq!(state.text(), "a b");
        assert!(state.handleKey(&InteractionKey::Delete));
        assert_eq!(state.text(), "ab");
    }

    #[test]
    fn unfocused_field_does_not_consume_keys() {
        let (a, focus) = field("", 1);
        let b = InputFieldState::new(mutableStateOf(String::new()), focus, 2);
        assert!(!a.handleKey(&InteractionKey::Character('x')), "无焦点不消费");
        b.focus();
        assert!(!a.handleKey(&InteractionKey::Character('x')), "非焦点互斥");
        assert!(b.handleKey(&InteractionKey::Character('x')));
        assert_eq!(b.text(), "x");
        a.focus();
        assert_eq!(b.text(), "x", "抢焦点不改动对方文本");
        assert!(a.handleKey(&InteractionKey::Character('y')));
        assert_eq!(a.text(), "y");
    }

    #[test]
    fn selection_and_select_all() {
        let (state, _) = field("hello world", 1);
        state.focus();
        state.beginSelection(0);
        state.extendSelectionTo(5);
        assert_eq!(state.selection(), Some((0, 5)));
        assert_eq!(state.selectedText().as_deref(), Some("hello"));
        state.selectAll();
        assert_eq!(state.selectedText().as_deref(), Some("hello world"));
        assert!(state.handleKey(&InteractionKey::Backspace));
        assert_eq!(state.text(), "");
    }

    #[test]
    fn copy_cut_paste_through_bridge() {
        clearCopy();
        let _ = takePaste();
        let (state, _) = field("abc def", 1);
        state.focus();
        state.beginSelection(0);
        state.extendSelectionTo(3);

        assert!(state.copy());
        assert_eq!(takeCopy().as_deref(), Some("abc"));
        assert_eq!(state.text(), "abc def", "复制不改动文本");

        state.selectAll();
        assert!(state.cut());
        assert_eq!(takeCopy().as_deref(), Some("abc def"));
        assert_eq!(state.text(), "");

        providePaste("xyz".to_string());
        assert!(state.paste());
        assert_eq!(state.text(), "xyz");
    }

    #[test]
    fn shift_selection_and_typing_replaces_selection() {
        let (state, _) = field("abcd", 1);
        state.focus();
        state.placeCursor(0);
        state.handleKey(&InteractionKey::SelectRight);
        state.handleKey(&InteractionKey::SelectRight);
        assert_eq!(state.selectedText().as_deref(), Some("ab"));
        state.handleKey(&InteractionKey::Character('Z'));
        assert_eq!(state.text(), "Zcd");
        assert!(!state.hasSelection());
    }

    #[test]
    fn ime_preedit_then_commit_chinese() {
        let (state, _) = field("hi", 1);
        state.focus();
        state.placeCursor(2);

        // 组合中：preedit 显示但不写入文本。
        assert!(state.handleKey(&InteractionKey::Preedit("ni".to_string())));
        assert_eq!(state.preedit(), "ni");
        assert_eq!(state.text(), "hi");
        assert!(state.handleKey(&InteractionKey::Preedit("你好".to_string())));
        assert_eq!(state.preedit(), "你好");
        assert_eq!(state.text(), "hi");

        // 提交：preedit 清空，中文写入文本。
        assert!(state.handleKey(&InteractionKey::Commit("你好".to_string())));
        assert_eq!(state.preedit(), "");
        assert_eq!(state.text(), "hi你好");
        assert_eq!(state.cursor(), 4);

        // IME 关闭清除残留 preedit。
        state.handleKey(&InteractionKey::Preedit("x".to_string()));
        state.handleKey(&InteractionKey::ImeDisabled);
        assert_eq!(state.preedit(), "");
    }
}
