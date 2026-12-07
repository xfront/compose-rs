//! UI-layer abstractions that are independent of Material widgets.

pub mod window;

pub use window::{
    AnchorPopupPosition, CenterPopupPosition, ClearOverlays, Dialog, DialogProperties,
    LayoutDirection, NextOverlayKey, Overlay, OverlayHost, OverlayHostId, OverlaySlot, Popup,
    PopupPositionProvider, PopupProperties, PopupWithPosition, PutOverlayContent, RegisterOverlay,
    RememberOverlayKey, RemoveOverlay, call_overlay_content, close_all_overlays, close_overlay,
    close_top_overlay, in_host_composition, open_overlay, overlay_node, overlay_scope,
};
