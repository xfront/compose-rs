//! 平台输入映射：winit 逻辑键 → `rustmp_platform::KeyEvent` → runtime `InteractionKey`。
//! 语义映射本体在 `rustmp-platform`，Android/iOS/OHOS/Web 与 desktop 共用同一张表。

use crate::winit::keyboard::{Key, ModifiersState, NamedKey};

use rustmp_platform::{interactionKeyFromName, KeyEvent, KeyModifiers};
use rustmp_runtime::prelude::InteractionKey;

fn keyName(key: &Key<&str>) -> Option<String> {
    match key {
        Key::Character(s) => Some((*s).to_string()),
        Key::Named(named) => match *named {
            NamedKey::Space => Some("Space".to_string()),
            NamedKey::Backspace => Some("Backspace".to_string()),
            NamedKey::Delete => Some("Delete".to_string()),
            NamedKey::ArrowLeft => Some("ArrowLeft".to_string()),
            NamedKey::ArrowRight => Some("ArrowRight".to_string()),
            NamedKey::ArrowUp => Some("ArrowUp".to_string()),
            NamedKey::ArrowDown => Some("ArrowDown".to_string()),
            NamedKey::Escape => Some("Escape".to_string()),
            NamedKey::Enter => Some("Enter".to_string()),
            NamedKey::Tab => Some("Tab".to_string()),
            NamedKey::Home => Some("Home".to_string()),
            NamedKey::End => Some("End".to_string()),
            _ => Some(format!("{named:?}")),
        },
        _ => None,
    }
}

fn modifiers(state: ModifiersState) -> KeyModifiers {
    KeyModifiers {
        ctrl: state.control_key(),
        shift: state.shift_key(),
        alt: state.alt_key(),
        meta: state.super_key(),
    }
}

/// 把 winit 逻辑键归一为平台无关键名，再交给公共语义表。
pub fn interactionKeyFrom(key: &Key<&str>) -> InteractionKey {
    match keyName(key) {
        Some(name) => interactionKeyFromName(&name, KeyModifiers::default()),
        None => InteractionKey::Other,
    }
}

/// 带修饰键的组合键归一：Ctrl/⌘+字母 → 编辑语义键，Shift+方向/Home/End → 扩选键。
/// 未命中组合时回落到 [`interactionKeyFrom`]。
pub fn interactionKeyWithModifiers(key: &Key<&str>, state: ModifiersState) -> InteractionKey {
    match keyName(key) {
        Some(name) => {
            let event = KeyEvent::new(name, String::new(), true).withModifiers(modifiers(state));
            interactionKeyFromName(&event.key, event.modifiers)
        }
        None => InteractionKey::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interaction_key_from_winit_covers_input_semantics() {
        assert_eq!(interactionKeyFrom(&Key::Character("7")), InteractionKey::Character('7'));
        assert_eq!(interactionKeyFrom(&Key::Character("a")), InteractionKey::Character('a'));
        assert_eq!(interactionKeyFrom(&Key::Character("ab")), InteractionKey::Other);
        assert_eq!(
            interactionKeyFrom(&Key::Named(NamedKey::Backspace)),
            InteractionKey::Backspace
        );
        assert_eq!(interactionKeyFrom(&Key::Named(NamedKey::Delete)), InteractionKey::Delete);
        assert_eq!(
            interactionKeyFrom(&Key::Named(NamedKey::ArrowLeft)),
            InteractionKey::ArrowLeft
        );
        assert_eq!(
            interactionKeyFrom(&Key::Named(NamedKey::ArrowRight)),
            InteractionKey::ArrowRight
        );
        assert_eq!(interactionKeyFrom(&Key::Named(NamedKey::Escape)), InteractionKey::Escape);
        assert_eq!(interactionKeyFrom(&Key::Named(NamedKey::Enter)), InteractionKey::Enter);
        assert_eq!(interactionKeyFrom(&Key::Named(NamedKey::Tab)), InteractionKey::Tab);
        assert_eq!(interactionKeyFrom(&Key::Named(NamedKey::Space)), InteractionKey::Character(' '));
    }

    #[test]
    fn interaction_key_with_modifiers_maps_editing_shortcuts() {
        let ctrl = ModifiersState::CONTROL;
        let shift = ModifiersState::SHIFT;
        assert_eq!(interactionKeyWithModifiers(&Key::Character("c"), ctrl), InteractionKey::Copy);
        assert_eq!(interactionKeyWithModifiers(&Key::Character("v"), ctrl), InteractionKey::Paste);
        assert_eq!(interactionKeyWithModifiers(&Key::Character("x"), ctrl), InteractionKey::Cut);
        assert_eq!(interactionKeyWithModifiers(&Key::Character("a"), ctrl), InteractionKey::SelectAll);
        assert_eq!(
            interactionKeyWithModifiers(&Key::Named(NamedKey::ArrowLeft), shift),
            InteractionKey::SelectLeft
        );
        assert_eq!(
            interactionKeyWithModifiers(&Key::Character("c"), ModifiersState::empty()),
            InteractionKey::Character('c')
        );
    }
}
