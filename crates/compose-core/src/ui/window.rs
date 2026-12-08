//! Core window-level overlay primitives.
//!
//! `OverlayHost` owns a per-window overlay root. Overlay content lives in detached
//! composition scopes whose composition parent is the caller scope, while their
//! nodes remain ordinary children of the host for layout, drawing and hit testing.
//! This mirrors the Compose UI split between a parent composition context and a
//! platform-owned popup/dialog window without introducing a second render tree.

use crate::foundation::{Offset, Rect, Size};
use crate::layout::{
    Alignment, Modifier, NodeRef, Policy, PopupPosition, add_node, mark_dirty_path,
    with_content_scope,
};
use crate::runtime::{
    ScopeId, create_detached_scope, current_scope_id, detached_scope_node, disposable_effect,
    dispose_scope_pub, emit_scope, remember, run_detached_scope, schedule_scope,
    update_detached_scope_content,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios"),
    not(target_env = "ohos")
))]
use crate::render::{App, WindowConfig, close_window, open_modal_window};

pub use crate::layout::{LayoutDirection, PopupPositionProvider};

#[cfg(any(target_os = "android", target_os = "ios", target_env = "ohos"))]
type WindowKey = ();
#[cfg(not(any(target_os = "android", target_os = "ios", target_env = "ohos")))]
type WindowKey = crate::WindowHandle;

fn cur_win() -> Option<WindowKey> {
    #[cfg(any(target_os = "android", target_os = "ios", target_env = "ohos"))]
    {
        Some(())
    }
    #[cfg(not(any(target_os = "android", target_os = "ios", target_env = "ohos")))]
    {
        crate::current_window()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OverlayHostId(u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PopupProperties {
    pub focusable: bool,
    pub dismiss_on_back_press: bool,
    pub dismiss_on_click_outside: bool,
    pub clipping_enabled: bool,
    pub use_platform_default_width: bool,
}

impl Default for PopupProperties {
    fn default() -> Self {
        Self {
            focusable: false,
            dismiss_on_back_press: true,
            dismiss_on_click_outside: true,
            clipping_enabled: true,
            use_platform_default_width: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DialogProperties {
    pub dismiss_on_back_press: bool,
    pub dismiss_on_click_outside: bool,
    pub use_platform_default_width: bool,
}

impl Default for DialogProperties {
    fn default() -> Self {
        Self {
            dismiss_on_back_press: true,
            dismiss_on_click_outside: true,
            use_platform_default_width: true,
        }
    }
}

fn platform_default_dialog_width() -> f32 {
    #[cfg(any(target_os = "android", target_os = "ios", target_env = "ohos"))]
    {
        280.0
    }
    #[cfg(not(any(target_os = "android", target_os = "ios", target_env = "ohos")))]
    {
        560.0
    }
}

#[derive(Clone)]
struct OverlayEntry {
    key: u64,
    scope: ScopeId,
    node: NodeRef,
    popup: Option<PopupProperties>,
}

struct FocusSession {
    win: Option<WindowKey>,
    key: u64,
    scope: ScopeId,
    previous: Option<ScopeId>,
}

struct HostRecord {
    win: Option<WindowKey>,
    id: OverlayHostId,
    scope: ScopeId,
    node: NodeRef,
    entries: Vec<OverlayEntry>,
}

thread_local! {
    static HOSTS: RefCell<Vec<HostRecord>> = const { RefCell::new(Vec::new()) };
    static HOST_STACK: RefCell<Vec<OverlayHostId>> = const { RefCell::new(Vec::new()) };
    static SCOPE_HOST: RefCell<HashMap<ScopeId, OverlayHostId>> = RefCell::new(HashMap::new());
    static HOST_DEPTH: Cell<usize> = const { Cell::new(0) };
    static HOST_ID_SEED: Cell<u32> = const { Cell::new(1) };
    static KEY_SEED: Cell<u64> = const { Cell::new(0x5A5A_0000) };

    static CONTENT_CB: RefCell<HashMap<u64, Box<dyn Fn()>>> = RefCell::new(HashMap::new());
    static HOST_CONTENT_CB: RefCell<HashMap<OverlayHostId, Box<dyn Fn()>>> =
        RefCell::new(HashMap::new());
    static DISMISS_CB: RefCell<HashMap<u64, Box<dyn Fn()>>> = RefCell::new(HashMap::new());
    static CALLBACK_ACTIVE: RefCell<HashSet<u64>> = RefCell::new(HashSet::new());
    static HOST_ACTIVE: RefCell<HashSet<OverlayHostId>> = RefCell::new(HashSet::new());
    static ANONYMOUS: RefCell<Vec<(Option<WindowKey>, u64)>> = const { RefCell::new(Vec::new()) };
    static FOCUS_SESSIONS: RefCell<Vec<FocusSession>> = const { RefCell::new(Vec::new()) };
}

fn next_host_id() -> OverlayHostId {
    OverlayHostId(HOST_ID_SEED.with(|s| {
        let id = s.get();
        s.set(id.wrapping_add(1));
        id
    }))
}

fn host_index(hosts: &[HostRecord], win: Option<WindowKey>, id: OverlayHostId) -> Option<usize> {
    hosts.iter().position(|h| h.win == win && h.id == id)
}

fn current_host(win: Option<WindowKey>) -> Option<OverlayHostId> {
    if let Some(mut scope) = current_scope_id() {
        loop {
            let mapped = SCOPE_HOST.with(|hosts| hosts.borrow().get(&scope).copied());
            if let Some(id) = mapped {
                if HOSTS.with(|h| h.borrow().iter().any(|r| r.id == id && r.win == win)) {
                    return Some(id);
                }
            }
            let parent = crate::runtime::with_rt(|rt| {
                rt.scopes
                    .get(scope.0 as usize)
                    .and_then(|slot| slot.as_ref())
                    .and_then(|scope| scope.parent_scope)
            });
            match parent {
                Some(parent) => scope = parent,
                None => break,
            }
        }
    }
    if let Some(id) = HOST_STACK.with(|s| s.borrow().last().copied()) {
        if HOSTS.with(|h| h.borrow().iter().any(|r| r.id == id && r.win == win)) {
            return Some(id);
        }
    }
    HOSTS.with(|h| h.borrow().iter().rev().find(|r| r.win == win).map(|r| r.id))
}

fn schedule_host(host: OverlayHostId) {
    if HOST_DEPTH.with(|d| d.get()) != 0 {
        return;
    }
    let sid = HOSTS.with(|h| h.borrow().iter().find(|r| r.id == host).map(|r| r.scope));
    if let Some(sid) = sid {
        schedule_scope(sid);
    }
}

fn register_host(win: Option<WindowKey>, id: OverlayHostId, scope: ScopeId, node: NodeRef) {
    HOSTS.with(|h| {
        let mut hosts = h.borrow_mut();
        if let Some(index) = host_index(&hosts, win, id) {
            hosts[index].scope = scope;
            hosts[index].node = node;
        } else {
            hosts.push(HostRecord {
                win,
                id,
                scope,
                node,
                entries: Vec::new(),
            });
        }
    });
}

fn dispose_host(win: Option<WindowKey>, id: OverlayHostId) {
    let removed = HOSTS.with(|h| {
        let mut hosts = h.borrow_mut();
        host_index(&hosts, win, id).map(|index| hosts.remove(index))
    });
    if let Some(host) = removed {
        for entry in host.entries.into_iter().rev() {
            restore_focus_session(win, entry.key);
            dispose_scope_pub(entry.scope);
            remove_overlay_callbacks(entry.key);
        }
    }
    let anonymous: Vec<u64> = ANONYMOUS.with(|a| {
        let mut anonymous = a.borrow_mut();
        let mut keys = Vec::new();
        anonymous.retain(|(w, key)| {
            if *w == win {
                keys.push(*key);
                false
            } else {
                true
            }
        });
        keys
    });
    for key in anonymous {
        remove_overlay_callbacks(key);
    }
    SCOPE_HOST.with(|hosts| {
        hosts.borrow_mut().retain(|_, host| *host != id);
    });
    HOST_STACK.with(|s| s.borrow_mut().retain(|v| *v != id));
    HOST_CONTENT_CB.with(|m| {
        m.borrow_mut().remove(&id);
    });
    HOST_ACTIVE.with(|a| {
        a.borrow_mut().remove(&id);
    });
}

fn reattach_overlays(win: Option<WindowKey>, id: OverlayHostId) {
    let Some((host_node, nodes)) = HOSTS.with(|h| {
        let hosts = h.borrow();
        let index = host_index(&hosts, win, id)?;
        Some((
            hosts[index].node.clone(),
            hosts[index]
                .entries
                .iter()
                .map(|entry| entry.node.clone())
                .collect::<Vec<_>>(),
        ))
    }) else {
        return;
    };
    crate::runtime::with_rt(|rt| {
        crate::applier::apply(
            |applier, rt| {
                {
                    let __host_handle = rt.node_mut(host_node.clone());
                    let mut host = __host_handle.borrow_mut();
                    host.children.retain(|child| !nodes.contains(&child.id()));
                }
                for node in nodes {
                    applier.insert_bottom_up(rt, host_node.clone().into(), usize::MAX, node.into());
                }
            },
            rt,
        );
        mark_dirty_path(rt, host_node);
    });
}

/// Whether the current composition pass is emitting an `OverlayHost` body.
pub fn in_host_composition() -> bool {
    HOST_DEPTH.with(|d| d.get()) != 0
}

/// Allocate a process-local overlay key.
pub fn NextOverlayKey() -> u64 {
    KEY_SEED.with(|s| {
        let key = s.get();
        s.set(key.wrapping_add(1));
        key
    })
}

/// Remember a stable overlay key in the current composition scope.
pub fn RememberOverlayKey() -> u64 {
    remember(NextOverlayKey)
}

/// Register content invoked later through [`call_overlay_content`].
pub fn PutOverlayContent(key: u64, content: impl Fn() + 'static) {
    CONTENT_CB.with(|m| {
        m.borrow_mut().insert(key, Box::new(content));
    });
    CALLBACK_ACTIVE.with(|a| {
        a.borrow_mut().insert(key);
    });
}

/// Invoke content previously registered with [`PutOverlayContent`].
pub fn call_overlay_content(key: u64) {
    let content = CONTENT_CB.with(|m| m.borrow_mut().remove(&key));
    if let Some(content) = content {
        content();
        if CALLBACK_ACTIVE.with(|a| a.borrow().contains(&key)) {
            CONTENT_CB.with(|m| {
                m.borrow_mut().entry(key).or_insert(content);
            });
        }
    }
}

fn put_host_content(id: OverlayHostId, content: impl Fn() + 'static) {
    HOST_CONTENT_CB.with(|m| {
        m.borrow_mut().insert(id, Box::new(content));
    });
    HOST_ACTIVE.with(|a| {
        a.borrow_mut().insert(id);
    });
}

fn call_host_content(id: OverlayHostId) {
    let content = HOST_CONTENT_CB.with(|m| m.borrow_mut().remove(&id));
    if let Some(content) = content {
        content();
        if HOST_ACTIVE.with(|a| a.borrow().contains(&id)) {
            HOST_CONTENT_CB.with(|m| {
                m.borrow_mut().entry(id).or_insert(content);
            });
        }
    }
}

fn register_anonymous(win: Option<WindowKey>, host: OverlayHostId) {
    let keys: Vec<u64> = ANONYMOUS.with(|a| {
        a.borrow()
            .iter()
            .filter(|(w, _)| *w == win)
            .map(|(_, key)| *key)
            .collect()
    });
    for key in keys {
        if current_host(win) == Some(host) && overlay_scope(key).is_none() {
            register_overlay(key, move || call_overlay_content(key), false);
        }
    }
}

/// Register or update an overlay in the current window's host.
///
/// When called from a composition scope, the registration is disposed with that
/// scope. Calls from event callbacks remain explicit and persist until removed.
pub fn RegisterOverlay(key: u64, content: impl Fn() + 'static) {
    register_overlay(key, content, true);
}

fn register_overlay(key: u64, content: impl Fn() + 'static, scoped: bool) {
    register_popup_overlay(key, content, scoped, None);
}

fn register_popup_overlay(
    key: u64,
    content: impl Fn() + 'static,
    scoped: bool,
    popup: Option<PopupProperties>,
) {
    let win = cur_win();
    let caller = current_scope_id();
    let Some(host_id) = current_host(win) else {
        return;
    };
    if scoped && caller.is_some() {
        disposable_effect(key).on_dispose(move || {
            remove_overlay_in_window(win, key);
        });
    }
    let existing = HOSTS.with(|h| {
        let hosts = h.borrow();
        host_index(&hosts, win, host_id).and_then(|index| {
            hosts[index]
                .entries
                .iter()
                .find(|entry| entry.key == key)
                .map(|entry| entry.scope)
        })
    });
    if let Some(scope) = existing {
        update_detached_scope_content(scope, content);
        return;
    }

    let (host_node, parent_scope) = HOSTS.with(|h| {
        let hosts = h.borrow();
        let index = host_index(&hosts, win, host_id).unwrap();
        (hosts[index].node.clone(), caller.unwrap_or(hosts[index].scope))
    });
    let scope = create_detached_scope(host_node, parent_scope, key, content);
    let Some(node) = detached_scope_node(scope) else {
        dispose_scope_pub(scope);
        return;
    };
    HOSTS.with(|h| {
        let mut hosts = h.borrow_mut();
        if let Some(hosts) = hosts.iter_mut().find(|r| r.win == win && r.id == host_id) {
            hosts.entries.push(OverlayEntry {
                key,
                scope,
                node,
                popup,
            });
        }
    });
    run_detached_scope(scope);
    schedule_host(host_id);
}

fn scope_is_within(scope: ScopeId, ancestor: ScopeId) -> bool {
    let mut current = Some(scope);
    while let Some(id) = current {
        if id == ancestor {
            return true;
        }
        current = crate::runtime::with_rt(|rt| {
            rt.scopes
                .get(id.0 as usize)
                .and_then(|slot| slot.as_ref())
                .and_then(|scope| scope.parent_scope)
        });
    }
    false
}

fn scope_in_window(scope: ScopeId, win: Option<WindowKey>) -> bool {
    #[cfg(any(target_os = "android", target_os = "ios", target_env = "ohos"))]
    {
        let _ = (scope, win);
        true
    }
    #[cfg(not(any(target_os = "android", target_os = "ios", target_env = "ohos")))]
    {
        crate::runtime::scope_window_token(scope) == win.map(|handle| handle.0)
    }
}

fn top_popup(win: Option<WindowKey>, focusable_only: bool) -> Option<(u64, PopupProperties)> {
    HOSTS.with(|hosts| {
        hosts
            .borrow()
            .iter()
            .rev()
            .filter(|host| host.win == win)
            .find_map(|host| {
                host.entries.iter().rev().find_map(|entry| {
                    let properties = entry.popup?;
                    (!focusable_only || properties.focusable).then_some((entry.key, properties))
                })
            })
    })
}

pub(crate) fn focus_allowed(scope: ScopeId) -> bool {
    focus_allowed_in_window(scope, cur_win())
}

fn focus_allowed_in_window(scope: ScopeId, win: Option<WindowKey>) -> bool {
    let top_key = top_popup(win, true).map(|(key, _)| key);
    let top = FOCUS_SESSIONS.with(|sessions| {
        let sessions = sessions.borrow();
        let mut sessions = sessions.iter().rev().filter(|session| session.win == win);
        match top_key {
            Some(key) => sessions
                .find(|session| session.key == key)
                .map(|session| session.scope),
            None => None,
        }
    });
    top.is_none_or(|top| scope_is_within(scope, top))
}

fn begin_focus_session(win: Option<WindowKey>, key: u64, scope: ScopeId) {
    let existing = FOCUS_SESSIONS.with(|sessions| {
        let mut sessions = sessions.borrow_mut();
        if let Some(session) = sessions.iter_mut().find(|session| session.key == key) {
            session.scope = scope;
            return true;
        }
        false
    });
    if existing {
        return;
    }
    let topmost = top_popup(win, true).is_some_and(|(top, _)| top == key);
    let previous = if topmost {
        crate::runtime::focused_scope().filter(|previous| scope_in_window(*previous, win))
    } else {
        let top_key = top_popup(win, true).map(|(top, _)| top);
        FOCUS_SESSIONS.with(|sessions| {
            let sessions = sessions.borrow();
            top_key.and_then(|top_key| {
                sessions
                    .iter()
                    .rev()
                    .find(|session| session.win == win && session.key == top_key)
                    .and_then(|session| session.previous)
            })
        })
    };
    FOCUS_SESSIONS.with(|sessions| {
        let mut sessions = sessions.borrow_mut();
        sessions.retain(|session| session.key != key);
        sessions.push(FocusSession {
            win,
            key,
            scope,
            previous,
        });
    });
}

fn restore_focus_session(win: Option<WindowKey>, key: u64) {
    let session = FOCUS_SESSIONS.with(|sessions| {
        let mut sessions = sessions.borrow_mut();
        let index = sessions
            .iter()
            .position(|session| session.win == win && session.key == key)?;
        Some(sessions.remove(index))
    });
    let Some(session) = session else {
        return;
    };
    if let Some(current_focus) = crate::runtime::focused_scope() {
        if !scope_is_within(current_focus, session.scope) {
            return;
        }
    }
    if let Some(previous) = session.previous {
        if crate::runtime::scope_alive(previous)
            && scope_in_window(previous, win)
            && focus_allowed_in_window(previous, win)
        {
            crate::runtime::set_focus(previous);
        } else {
            crate::runtime::clear_focus();
        }
    } else {
        crate::runtime::clear_focus();
    }
}

fn activate_top_focus_session(win: Option<WindowKey>) {
    let Some((key, _)) = top_popup(win, true) else {
        return;
    };
    let scope = FOCUS_SESSIONS.with(|sessions| {
        sessions
            .borrow()
            .iter()
            .rev()
            .find(|session| session.win == win && session.key == key)
            .map(|session| session.scope)
    });
    if let Some(scope) = scope {
        if !crate::runtime::focused_scope().is_some_and(|focused| scope_is_within(focused, scope)) {
            crate::runtime::set_focus(scope);
        }
    }
}

/// Dismiss the current window's topmost popup when its back policy allows it.
pub fn dispatch_back() -> bool {
    let Some((key, properties)) = top_popup(cur_win(), false) else {
        return false;
    };
    if properties.dismiss_on_back_press {
        run_dismiss(key);
    }
    true
}

fn remove_overlay_callbacks(key: u64) {
    CONTENT_CB.with(|m| {
        m.borrow_mut().remove(&key);
    });
    DISMISS_CB.with(|m| {
        m.borrow_mut().remove(&key);
    });
    CALLBACK_ACTIVE.with(|a| {
        a.borrow_mut().remove(&key);
    });
}

fn forget_anonymous(win: Option<WindowKey>, key: u64) {
    ANONYMOUS.with(|a| a.borrow_mut().retain(|(w, k)| *w != win || *k != key));
    remove_overlay_callbacks(key);
}

fn remove_overlay_in_window(win: Option<WindowKey>, key: u64) -> bool {
    let removed = HOSTS.with(|h| {
        let mut hosts = h.borrow_mut();
        for host in hosts.iter_mut().filter(|host| host.win == win) {
            if let Some(position) = host.entries.iter().position(|entry| entry.key == key) {
                return Some((host.id, host.entries.remove(position)));
            }
        }
        None
    });
    let Some((host_id, entry)) = removed else {
        forget_anonymous(win, key);
        return false;
    };
    restore_focus_session(win, key);
    if win == cur_win() {
        activate_top_focus_session(win);
    }
    dispose_scope_pub(entry.scope);
    forget_anonymous(win, key);
    schedule_host(host_id);
    true
}

/// Remove an overlay by key from the current window.
pub fn RemoveOverlay(key: u64) -> bool {
    remove_overlay_in_window(cur_win(), key)
}

/// Declarative overlay slot. The overlay is retained while `open` is true.
pub fn Overlay(key: u64, open: bool, content: impl Fn() + 'static) {
    let win = cur_win();
    disposable_effect(key).on_dispose(move || {
        remove_overlay_in_window(win, key);
    });
    if open {
        register_overlay(key, content, false);
    } else {
        remove_overlay_in_window(win, key);
    }
}

/// Forwarding overlay slot for content registered by key.
pub fn OverlaySlot(key: u64, open: bool) {
    Overlay(key, open, move || call_overlay_content(key));
}

/// Open an anonymous overlay that persists until explicitly closed.
pub fn open_overlay(content: impl Fn() + 'static) -> u64 {
    let key = NextOverlayKey();
    let win = cur_win();
    PutOverlayContent(key, content);
    ANONYMOUS.with(|a| a.borrow_mut().push((win, key)));
    register_overlay(key, move || call_overlay_content(key), false);
    key
}

/// Close an anonymous or declarative overlay in the current window.
pub fn close_overlay(key: u64) {
    forget_anonymous(cur_win(), key);
    remove_overlay_in_window(cur_win(), key);
}

/// Close the most recently opened anonymous overlay in the current window.
pub fn close_top_overlay() -> bool {
    let win = cur_win();
    let key = ANONYMOUS.with(|a| {
        let mut anonymous = a.borrow_mut();
        let position = anonymous.iter().rposition(|(w, _)| *w == win)?;
        Some(anonymous.remove(position).1)
    });
    if let Some(key) = key {
        close_overlay(key);
        true
    } else {
        false
    }
}

/// Remove every overlay owned by the current window's host.
pub fn ClearOverlays() {
    let win = cur_win();
    let Some(host_id) = current_host(win) else {
        let keys: Vec<u64> = ANONYMOUS.with(|a| {
            let mut anonymous = a.borrow_mut();
            let mut keys = Vec::new();
            anonymous.retain(|(w, key)| {
                if *w == win {
                    keys.push(*key);
                    false
                } else {
                    true
                }
            });
            keys
        });
        for key in keys {
            remove_overlay_callbacks(key);
        }
        return;
    };
    let removed = HOSTS.with(|h| {
        let mut hosts = h.borrow_mut();
        let index = host_index(&hosts, win, host_id).unwrap();
        std::mem::take(&mut hosts[index].entries)
    });
    for entry in removed.into_iter().rev() {
        restore_focus_session(win, entry.key);
        dispose_scope_pub(entry.scope);
        remove_overlay_callbacks(entry.key);
    }
    let keys: Vec<u64> = ANONYMOUS.with(|a| {
        let mut anonymous = a.borrow_mut();
        let mut keys = Vec::new();
        anonymous.retain(|(w, key)| {
            if *w == win {
                keys.push(*key);
                false
            } else {
                true
            }
        });
        keys
    });
    for key in keys {
        remove_overlay_callbacks(key);
    }
    schedule_host(host_id);
}

/// Close all overlays in the current window.
pub fn close_all_overlays() {
    ClearOverlays();
}

/// Node of an overlay currently owned by the current host.
pub fn overlay_node(key: u64) -> Option<NodeRef> {
    let win = cur_win();
    HOSTS.with(|h| {
        h.borrow()
            .iter()
            .filter(|host| host.win == win)
            .flat_map(|host| &host.entries)
            .find(|entry| entry.key == key)
            .map(|entry| entry.node.clone())
    })
}

/// Composition scope of an overlay currently owned by the current host.
pub fn overlay_scope(key: u64) -> Option<ScopeId> {
    let win = cur_win();
    HOSTS.with(|h| {
        h.borrow()
            .iter()
            .filter(|host| host.win == win)
            .flat_map(|host| &host.entries)
            .find(|entry| entry.key == key)
            .map(|entry| entry.scope)
    })
}

/// The top-level host for window-owned overlays.
///
/// Application content is emitted as the first child. Declarative overlays are
/// appended afterwards in stable z-order. Anonymous overlays are re-registered
/// on every host pass until closed.
pub fn OverlayHost(modifier: Modifier, content: impl Fn() + 'static) {
    let id = remember(next_host_id);
    put_host_content(id, content);
    let win = cur_win();
    let node = add_node(Policy::Box(Alignment::TopStart), modifier);
    with_content_scope(node.clone(), move || {
        let scope = current_scope_id().expect("OverlayHost scope");
        disposable_effect(id.0 as u64).on_dispose(move || dispose_host(win, id));
        register_host(win, id, scope, node.clone());
        HOST_STACK.with(|s| s.borrow_mut().push(id));
        HOST_DEPTH.with(|d| d.set(d.get() + 1));
        let content_scope = emit_scope(move || call_host_content(id));
        SCOPE_HOST.with(|hosts| hosts.borrow_mut().insert(content_scope, id));
        register_anonymous(win, id);
        reattach_overlays(win, id);
        HOST_DEPTH.with(|d| d.set(d.get() - 1));
        HOST_STACK.with(|s| {
            s.borrow_mut().pop();
        });
    });
}

fn set_popup_position(key: u64, anchor: NodeRef, provider: Box<dyn PopupPositionProvider>) {
    let Some(node) = overlay_node(key) else {
        return;
    };
    crate::runtime::with_rt(|rt| {
        node.borrow_mut().popup_position = Some(PopupPosition { anchor: anchor.clone(), provider });
        mark_dirty_path(rt, node);
    });
}

fn run_dismiss(key: u64) {
    let callback = DISMISS_CB.with(|m| m.borrow_mut().remove(&key));
    if let Some(callback) = callback {
        callback();
        if CALLBACK_ACTIVE.with(|a| a.borrow().contains(&key)) {
            DISMISS_CB.with(|m| {
                m.borrow_mut().entry(key).or_insert(callback);
            });
        }
    }
}

/// Default popup placement: below the anchor, offset by `PopupPositionProvider`.
#[derive(Clone, Copy, Debug)]
pub struct AnchorPopupPosition {
    pub offset: Offset,
}

impl Default for AnchorPopupPosition {
    fn default() -> Self {
        Self {
            offset: Offset::new(0.0, 0.0),
        }
    }
}

impl PopupPositionProvider for AnchorPopupPosition {
    fn calculate_position(
        &self,
        anchor_bounds: Rect,
        _window_size: Size,
        layout_direction: LayoutDirection,
        popup_content_size: Size,
    ) -> Offset {
        let x = match layout_direction {
            LayoutDirection::Ltr => anchor_bounds.left + self.offset.x,
            LayoutDirection::Rtl => anchor_bounds.right - popup_content_size.width - self.offset.x,
        };
        Offset::new(x, anchor_bounds.bottom + self.offset.y)
    }
}

/// Center popup placement in the window.
#[derive(Clone, Copy, Debug, Default)]
pub struct CenterPopupPosition;

impl PopupPositionProvider for CenterPopupPosition {
    fn calculate_position(
        &self,
        _anchor_bounds: Rect,
        window_size: Size,
        _layout_direction: LayoutDirection,
        popup_content_size: Size,
    ) -> Offset {
        Offset::new(
            (window_size.width - popup_content_size.width) * 0.5,
            (window_size.height - popup_content_size.height) * 0.5,
        )
    }
}

/// Core popup. The call site contributes a zero-size anchor; content is composed
/// in an independent overlay scope owned by the current `OverlayHost`.
pub fn Popup(
    on_dismiss_request: impl Fn() + 'static,
    properties: PopupProperties,
    content: impl Fn() + 'static,
) {
    PopupWithPosition(
        on_dismiss_request,
        properties,
        AnchorPopupPosition::default(),
        content,
    );
}

/// Popup with an explicit position provider, matching Compose UI's
/// `PopupPositionProvider.calculate_position` contract.
pub fn PopupWithPosition(
    on_dismiss_request: impl Fn() + 'static,
    properties: PopupProperties,
    provider: impl PopupPositionProvider + 'static,
    content: impl Fn() + 'static,
) {
    let key = remember(NextOverlayKey);
    let scrim_key = remember(NextOverlayKey);
    let win = cur_win();
    let anchor = add_node(Policy::Box(Alignment::TopStart), Modifier::new());
    PutOverlayContent(key, content);
    disposable_effect(key).on_dispose(move || remove_overlay_callbacks(key));
    DISMISS_CB.with(|m| {
        m.borrow_mut().insert(key, Box::new(on_dismiss_request));
    });
    CALLBACK_ACTIVE.with(|a| {
        a.borrow_mut().insert(key);
    });

    if properties.dismiss_on_click_outside {
        Overlay(scrim_key, true, move || {
            crate::layout::Clickable(
                Modifier::new().fill_max_size().no_indication(),
                move || run_dismiss(key),
                || {},
            );
        });
    } else {
        Overlay(scrim_key, false, || {});
    }

    disposable_effect(key).on_dispose(move || {
        remove_overlay_in_window(win, key);
    });
    register_popup_overlay(
        key,
        move || {
            let content = move || {
                let root = current_scope_id().expect("popup scope");
                if properties.focusable {
                    begin_focus_session(win, key, root);
                    let scope = crate::layout::focusable(
                        Modifier::new(),
                        || {},
                        |_| {},
                        move || call_overlay_content(key),
                    );
                    if !crate::runtime::focused_scope()
                        .is_some_and(|focused| scope_is_within(focused, root))
                    {
                        crate::runtime::set_focus(scope);
                    }
                } else {
                    restore_focus_session(win, key);
                    call_overlay_content(key);
                }
            };
            if properties.use_platform_default_width {
                crate::layout::Box(
                    Modifier::new().width(platform_default_dialog_width()),
                    Alignment::TopStart,
                    content,
                );
            } else {
                content();
            }
        },
        false,
        Some(properties),
    );
    set_popup_position(key, anchor, Box::new(provider));
}

/// 平台对话框默认遮罩不透明度（对齐 Android `Dialog` 窗口的 dim）。
const DIALOG_DIM_ALPHA: f32 = 0.32;

#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios"),
    not(target_env = "ohos")
))]
struct WindowDialogApp {
    content: Box<dyn Fn()>,
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios"),
    not(target_env = "ohos")
))]
impl App for WindowDialogApp {
    fn content(&self) {
        (self.content)();
    }
}

/// Desktop: core dialog is a native modal window parented to the current window.
#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(target_os = "ios"),
    not(target_env = "ohos")
))]
pub fn Dialog(
    _on_dismiss_request: impl Fn() + 'static,
    properties: DialogProperties,
    content: impl Fn() + 'static,
) {
    let key = RememberOverlayKey();
    let width = if properties.use_platform_default_width {
        platform_default_dialog_width()
    } else {
        560.0
    };
    let guard = disposable_effect(key);
    // 只在首次 / key 变化时开窗；否则父窗口重组会叠出重复模态窗口。
    if guard.is_fresh() {
        if let Some(parent) = cur_win() {
            let app = WindowDialogApp {
                content: Box::new(content),
            };
            let config = WindowConfig::sized("Dialog", width as f64, 400.0)
                .centered()
                .transparent()
                .undecorated();
            let handle = open_modal_window(config, parent, app);
            guard.on_dispose(move || close_window(handle));
        }
    }
}

/// Core dialog: a centered, optionally focusable and outside-dismissable popup.
#[cfg(any(
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_env = "ohos"
))]
pub fn Dialog(
    on_dismiss_request: impl Fn() + 'static,
    properties: DialogProperties,
    content: impl Fn() + 'static,
) {
    let body_key = remember(NextOverlayKey);
    PutOverlayContent(body_key, content);
    disposable_effect(body_key).on_dispose(move || remove_overlay_callbacks(body_key));
    // Compose 的默认 dim 由宿主对话框窗口承担；核心 `Popup` 没有这个语义，
    // 故只给 `Dialog` 铺一层全窗遮罩（在点击拦截层之下、弹层之上）。
    let dim_key = remember(NextOverlayKey);
    Overlay(dim_key, true, move || {
        crate::layout::Box(
            Modifier::new()
                .fill_max_size()
                .background(crate::foundation::Color::BLACK.with_alpha(DIALOG_DIM_ALPHA), 0.0)
                .no_hit(),
            Alignment::TopStart,
            || {},
        );
    });
    PopupWithPosition(
        on_dismiss_request,
        PopupProperties {
            focusable: true,
            dismiss_on_back_press: properties.dismiss_on_back_press,
            dismiss_on_click_outside: properties.dismiss_on_click_outside,
            clipping_enabled: true,
            use_platform_default_width: properties.use_platform_default_width,
        },
        CenterPopupPosition,
        move || call_overlay_content(body_key),
    );
}
