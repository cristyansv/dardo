//! Lines that need no judgment: one plain line into an ordinary named field.

/// A fast line goes to the client with `ax_only`. When the field refuses
/// keyboard focus the client answers this instead of clicking or typing at the
/// element's centre, and the line is assessed again without the fast path.
pub const AX_FOCUS_FAILED: &str = "ax_focus_failed";
