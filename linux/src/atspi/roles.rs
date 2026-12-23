//! What the roles and the states of AT-SPI mean here.

/// A role (AtspiRole) as the console calls it. By its number: GTK 4 has names
/// of its own ("text box"), and a name can be a translated one.
pub fn role(role: u32) -> &'static str {
    match role {
        // Also one that stays down, and one that opens a menu.
        43 | 62 | 129 => "button",
        // Text, entry, bar.
        ROLE_PASSWORD_TEXT | 61 | 77 | 79 => "field",
        60 => "terminal", // not a text field for the focus floor: Return runs a command
        88 => "link",
        37 => "tab",
        // Also with a check mark or a dot.
        8 | 35 | 45 => "menuitem",
        56 => "cell",
        // Of a list, a table, a tree.
        32 | 90 | 91 => "row",
        // Also a switch.
        7 | 130 => "checkbox",
        44 => "radio",
        11 => "combobox",
        // Also a number with two arrows.
        51 | 52 => "slider",
        // Label, paragraph, caption, heading, static.
        29 | 73 | 81 | 83 | 116 => "text",
        26 | 27 => "image",
        ROLE_DIALOG | 23 | 69 => "window",
        _ => "group",
    }
}

pub const ROLE_ALERT: u32 = 2;
pub const ROLE_DIALOG: u32 = 16;
pub const ROLE_FILE_CHOOSER: u32 = 19;
pub const ROLE_MENU: u32 = 33;
pub const ROLE_PASSWORD_TEXT: u32 = 40;

/// Protected text, which is never read nor listed.
pub fn is_secure(role: u32, name: &str) -> bool {
    role == ROLE_PASSWORD_TEXT || name == "password text"
}

/// Whether what is in it may be read. GTK 4 tells a hidden text in plain, and
/// does not say that it is hidden: its fields have other names.
pub fn may_be_read(name: &str) -> bool {
    matches!(name, "text" | "entry" | "editbar" | "terminal")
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
        for (number, plain) in [
            (79, "field"),
            (ROLE_PASSWORD_TEXT, "field"),
            (52, "slider"),
            (1_000, "group"),
            // The brain takes a "field" for one that keeps the focus; Return
            // in a terminal runs a command.
            (60, "terminal"),
        ] {
            assert_eq!(role(number), plain);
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
