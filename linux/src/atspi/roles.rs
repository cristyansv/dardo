//! What the roles and the states of AT-SPI mean here.

/// The name of a role (Accessible.GetRoleName) as the console calls it.
pub fn role(name: &str) -> &'static str {
    match name {
        "push button" | "toggle button" | "button" => "button",
        "text" | "entry" | "editbar" | "password text" => "field",
        "terminal" => "terminal", // not a text field for the focus floor: Return runs a command
        "link" => "link",
        "page tab" => "tab",
        "menu item" | "check menu item" | "radio menu item" => "menuitem",
        "table cell" => "cell",
        "list item" | "table row" | "tree item" => "row",
        "check box" => "checkbox",
        "radio button" => "radio",
        "combo box" => "combobox",
        "slider" | "spin button" => "slider",
        "label" | "static" | "paragraph" | "heading" | "caption" => "text",
        "image" | "icon" => "image",
        "frame" | "window" | "dialog" => "window",
        _ => "group",
    }
}

// The numbers of a role (AtspiRole) are looked at besides its name, which can
// be a translated one.
pub const ROLE_PASSWORD_TEXT: u32 = 40;
pub const ROLE_ALERT: u32 = 2;
pub const ROLE_DIALOG: u32 = 16;
pub const ROLE_FILE_CHOOSER: u32 = 19;

/// Protected text, which is never read nor listed.
pub fn is_secure(role: u32, name: &str) -> bool {
    role == ROLE_PASSWORD_TEXT || name == "password text"
}

/// A container whose title and text say what the buttons in it do. The
/// dialogs of a web page are such ones too.
pub fn is_dialog(role: u32, name: &str) -> bool {
    matches!(role, ROLE_ALERT | ROLE_DIALOG | ROLE_FILE_CHOOSER) || matches!(name, "dialog" | "alert" | "file chooser")
}

/// AtspiStateType bits used here.
pub mod state {
    pub const ENABLED: u32 = 8;
    pub const SENSITIVE: u32 = 24;
    pub const SHOWING: u32 = 25;
}

/// Whether `bit` is set in an AT-SPI state set (`au`, 32 states per word).
pub fn has_state(states: &[u32], bit: u32) -> bool {
    states
        .get((bit / 32) as usize)
        .is_some_and(|w| w & (1 << (bit % 32)) != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atspi::testing::showing;

    #[test]
    fn a_role_has_a_plain_name() {
        for (name, plain) in [
            ("entry", "field"),
            ("password text", "field"),
            ("spin button", "slider"),
            ("something new", "group"),
            // The brain takes a "field" for one that keeps the focus; Return
            // in a terminal runs a command.
            ("terminal", "terminal"),
        ] {
            assert_eq!(role(name), plain);
        }
    }

    #[test]
    fn a_translated_name_hides_no_password_and_no_dialog() {
        assert!(is_secure(ROLE_PASSWORD_TEXT, "Passworttext") && is_secure(0, "password text"));
        assert!(!is_secure(61, "text"));
        for role in [ROLE_DIALOG, ROLE_ALERT, ROLE_FILE_CHOOSER] {
            assert!(is_dialog(role, "Fenster"));
        }
        assert!(!is_dialog(23, "frame") && !is_dialog(39, "panel"));
    }

    #[test]
    fn states_are_bits_of_two_words() {
        assert!(has_state(&showing(), state::SHOWING));
        assert!(!has_state(&[0, 0], state::ENABLED));
        assert!(!has_state(&[], state::ENABLED));
        assert!(has_state(&[0, 1], 32));
    }
}
