//! Why an app did not do a line, in a word that both sides know.

use std::fmt::Display;

/// Each code is written once, so none can be missing from [`NotDone::ALL`].
macro_rules! codes {
    ($($(#[$about:meta])* $name:ident = $code:literal,)*) => {
        /// What the `error` of a [`CommandResult`](crate::brain::CommandResult)
        /// begins with. After a colon comes what a model can do about it.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum NotDone {
            $($(#[$about])* $name,)*
        }

        impl NotDone {
            pub const ALL: &[NotDone] = &[$(NotDone::$name),*];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(NotDone::$name => $code,)*
                }
            }
        }
    };
}

codes! {
    /// Of a line with `ax_only`: the element takes no keys. Nothing was clicked
    /// or typed.
    AxFocusFailed = "ax_focus_failed",
    /// The keys were to close something, and its app asks something before it
    /// does.
    AsksFirst = "asks_first",
    BackgroundFocus = "background_focus",
    /// The app never does that, or cannot. What comes after it says why.
    BadCommand = "bad_command",
    /// The key was to send what waits in Claude Code, and that compacts its
    /// conversation. It was not pressed.
    Compacting = "compacting",
    CopyFailed = "copy_failed",
    DrawLimit = "draw_limit",
    DrawSecureField = "draw_secure_field",
    ElementDisabled = "element_disabled",
    GuideMode = "guide_mode",
    Interrupted = "interrupted",
    ModeUnavailable = "mode_unavailable",
    /// A terminal does not show what was typed. Return was not pressed.
    NoEcho = "no_echo",
    /// Nobody knows which part of the screens the picture shows.
    NoFrameMapping = "no_frame_mapping",
    NoSuchText = "no_such_text",
    /// The names of those that are there come after it.
    NoTab = "no_tab",
    NoTargetApp = "no_target_app",
    /// The keys were to close something, and it is there still.
    NotClosed = "not_closed",
    /// It does not reach an app behind the others. Nothing was done.
    NotInBackground = "not_in_background",
    /// A tab was dragged, and is not where it was dropped.
    NotMoved = "not_moved",
    /// A text was typed into something that may take none.
    NotSeen = "not_seen",
    /// No app asks anything in front of the user. Or there is something to write
    /// in what it asks, and nobody said that this may be lost.
    NothingToCancel = "nothing_to_cancel",
    OffTargetApp = "off_target_app",
    OffTargetElement = "off_target_element",
    OffTargetWindow = "off_target_window",
    OpenFailed = "open_failed",
    OpenInvalidUrl = "open_invalid_url",
    OpenNotFound = "open_not_found",
    OpenSchemeRefused = "open_scheme_refused",
    /// It may open yet.
    OpenTimeout = "open_timeout",
    ReplacementUnverified = "replacement_unverified",
    SelectionUnverified = "selection_unverified",
    /// The element went away, or is another one by now. Nothing was done.
    StaleTarget = "stale_target",
    /// The line `sends`, and the text is in its field still. The key or the
    /// click went out.
    StillThere = "still_there",
    TabFailed = "tab_failed",
    TargetChanged = "target_changed",
    TargetNotFront = "target_not_front",
}

impl NotDone {
    /// `None`: it says it in words only, or the app is of another version.
    pub fn of(error: &str) -> Option<NotDone> {
        let code = error.split(':').next()?.trim();
        NotDone::ALL.iter().copied().find(|known| known.as_str() == code)
    }

    pub fn saying(self, what: impl Display) -> String {
        format!("{}: {what}", self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_is_known_by_its_code() {
        for code in NotDone::ALL {
            assert_eq!(NotDone::of(code.as_str()), Some(*code));
            assert_eq!(NotDone::of(&code.saying("look: it moved")), Some(*code));
        }
        for other in ["", "open", "window_went_away: it closed", "no room"] {
            assert_eq!(NotDone::of(other), None, "{other}");
        }
    }
}
