//! What kind of element a line acts on, from what its app says about it.

/// Text inputs as the clients report them: macOS roles, and "field" and
/// "combobox" from Windows and Linux. A click or a press leaves keyboard focus
/// in one of these.
pub const TEXT_INPUT_ROLES: &[&str] = &[
    "AXTextField",
    "AXTextArea",
    "AXSearchField",
    "AXComboBox",
    "field",
    "combobox",
];
