//! Why no picture leaves the Mac, in the words of the brain and of the user.

/// Freefall cannot rule out that a password would be in the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hold {
    /// Nobody lets Freefall use accessibility, so it sees no password field.
    NoAccess,
    /// Some program takes a password, and an app did not say what has the keys.
    FocusUnknown,
    /// A password field has them, and nobody knows where it is.
    NoBounds,
    /// A web page has them and does not say which of its fields.
    PageUnknown,
    PageTooLarge,
    /// Its browser shows nothing of the page to accessibility.
    PageHidden,
    /// The app or the display changed, and the camera did not go with it.
    CannotFollow,
}

impl Hold {
    /// For the brain: `frames_held` of `client.state`.
    pub fn reason(self) -> &'static str {
        match self {
            Hold::NoAccess => "frame held: Accessibility is off, so password fields cannot be hidden",
            Hold::FocusUnknown => {
                "frame held: something asks for a password and does not say where; escape, open and tab work meanwhile"
            }
            Hold::NoBounds => "frame held: focused password field has no bounds",
            Hold::PageUnknown => "frame held: the focused field in a web page could not be checked",
            Hold::PageTooLarge => "frame held: the web page is too large to check for password fields",
            Hold::PageHidden => "frame held: the web page shows no content to Accessibility",
            Hold::CannotFollow => "frame held: the capture could not follow the app or the display, trying again",
        }
    }

    /// For the user, next to the pointer: what it is and what helps.
    pub fn advice(self) -> &'static str {
        match self {
            Hold::NoAccess => "Allow Accessibility to share the screen",
            Hold::FocusUnknown => {
                "Something asks for a password, so Freefall does not look at the screen. Close it to go on, or say “escape”."
            }
            Hold::NoBounds => "Screen paused: a password field is focused",
            Hold::PageUnknown => "Freefall can't check this page for password fields. Click into the page to continue.",
            Hold::PageTooLarge => {
                "This page is too large to check for password fields. Click into a field to continue."
            }
            Hold::PageHidden => "Freefall can't see this page's content, so it can't check it for password fields.",
            Hold::CannotFollow => {
                "Freefall could not follow the app to another place and tries again. Reconnect if it stays blank."
            }
        }
    }

    /// It does not pass by itself, so there is no use in waiting before
    /// anybody hears of it.
    pub(crate) fn needs_help(self) -> bool {
        matches!(self, Hold::NoAccess | Hold::CannotFollow)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const ALL: [Hold; 7] = [
        Hold::NoAccess,
        Hold::FocusUnknown,
        Hold::NoBounds,
        Hold::PageUnknown,
        Hold::PageTooLarge,
        Hold::PageHidden,
        Hold::CannotFollow,
    ];

    #[test]
    fn every_reason_is_one_the_brain_takes() {
        assert_eq!(HashSet::from(ALL.map(Hold::reason)).len(), ALL.len());
        for hold in ALL {
            let reason = hold.reason();
            assert!(reason.starts_with("frame held: ") && reason.len() <= 200, "{reason}");
            assert!(reason.chars().all(|c| c == ' ' || c.is_ascii_graphic()), "{reason}");
        }
    }

    #[test]
    fn the_user_hears_of_a_password_field_only_when_there_is_one() {
        assert_eq!(HashSet::from(ALL.map(Hold::advice)).len(), ALL.len());
        for hold in ALL {
            assert_eq!(hold.advice().contains("a password field"), hold == Hold::NoBounds);
        }
        assert!(Hold::PageUnknown.advice().contains("Click into the page"));
        assert!(!Hold::PageHidden.advice().contains("Click into"), "it would not help");
    }
}
