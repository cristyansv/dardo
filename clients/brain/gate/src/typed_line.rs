//! The line typed since the last Return.

use crate::keys::LINE_BREAKS;

/// The byte where typed text can first move focus out of the field: Tab,
/// backtab, Escape and every other control character but a line break (a line
/// break presses the focused element; it is checked apart).
pub fn leaves_field_at(text: &str) -> Option<usize> {
    text.char_indices()
        .find(|&(_, c)| c.is_control() && !LINE_BREAKS.contains(&c))
        .map(|(i, _)| i)
}
