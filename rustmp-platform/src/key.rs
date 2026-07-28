//! 平台无关按键归一：各平台桥只需提供规范化的 `KeyEvent` 字符串，
//! 控件层只消费 runtime 的 `InteractionKey`。

use rustmp_runtime::prelude::InteractionKey;

/// 组合键修饰位（Ctrl 与 ⌘ 统一为 `ctrl`，Windows 键为 `meta`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyModifiers {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

impl KeyModifiers {
    pub fn command(self) -> bool {
        self.ctrl || self.meta
    }
}

/// 把规范化键名 + 修饰位映射为交互语义键。
pub fn interactionKeyFromName(name: &str, modifiers: KeyModifiers) -> InteractionKey {
    let ctrl = modifiers.command() && !modifiers.alt;
    if ctrl {
        match name.to_ascii_lowercase().as_str() {
            "c" => return InteractionKey::Copy,
            "v" => return InteractionKey::Paste,
            "x" => return InteractionKey::Cut,
            "a" => return InteractionKey::SelectAll,
            _ => {}
        }
    }
    match name {
        "Back" | "Escape" => InteractionKey::Escape,
        "Enter" | "Return" => InteractionKey::Enter,
        "Tab" => InteractionKey::Tab,
        "Backspace" | "Delete" => {
            if name == "Backspace" { InteractionKey::Backspace } else { InteractionKey::Delete }
        }
        "ArrowLeft" | "Left" => {
            if modifiers.shift { InteractionKey::SelectLeft } else { InteractionKey::ArrowLeft }
        }
        "ArrowRight" | "Right" => {
            if modifiers.shift { InteractionKey::SelectRight } else { InteractionKey::ArrowRight }
        }
        "ArrowUp" | "Up" => {
            if modifiers.shift { InteractionKey::SelectUp } else { InteractionKey::ArrowUp }
        }
        "ArrowDown" | "Down" => {
            if modifiers.shift { InteractionKey::SelectDown } else { InteractionKey::ArrowDown }
        }
        "Home" => {
            if modifiers.shift { InteractionKey::SelectHome } else { InteractionKey::Home }
        }
        "End" => {
            if modifiers.shift { InteractionKey::SelectEnd } else { InteractionKey::End }
        }
        " " | "Space" => InteractionKey::Character(' '),
        _ => {
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => InteractionKey::Character(c),
                _ => InteractionKey::Other,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_platform_key_names_to_interaction_keys() {
        assert_eq!(interactionKeyFromName("Escape", KeyModifiers::default()), InteractionKey::Escape);
        assert_eq!(interactionKeyFromName("Back", KeyModifiers::default()), InteractionKey::Escape);
        assert_eq!(interactionKeyFromName("a", KeyModifiers::default()), InteractionKey::Character('a'));
        assert_eq!(interactionKeyFromName("ArrowLeft", KeyModifiers::default()), InteractionKey::ArrowLeft);
        let shift = KeyModifiers { shift: true, ..Default::default() };
        assert_eq!(interactionKeyFromName("ArrowLeft", shift), InteractionKey::SelectLeft);
    }

    #[test]
    fn maps_shortcut_modifiers() {
        let ctrl = KeyModifiers { ctrl: true, ..Default::default() };
        assert_eq!(interactionKeyFromName("c", ctrl), InteractionKey::Copy);
        let meta = KeyModifiers { meta: true, ..Default::default() };
        assert_eq!(interactionKeyFromName("v", meta), InteractionKey::Paste);
    }
}
