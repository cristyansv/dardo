//! What the user wants, from the windows of the app.

use freefall_system::Point;

use crate::settings::Settings;
use crate::shortcut::TalkKey;

pub enum Wish {
    /// Something they typed.
    Ask(String),
    /// Only show what it would do for this.
    Rehearse(String),
    /// The talk keys went down, or up. A tap is for [`Wish::Live`].
    Talk(bool),
    Live(bool),
    /// Everything, at once.
    Stop,
    /// What did not work, once more.
    Again,
    /// To who gets what, as the view says it.
    Agree(bool),
    Change(Box<dyn FnOnce(&mut Settings) + Send>),
    /// What is missing of Claude Code: it comes, and then their browser opens
    /// so that they can sign in.
    Claude,
    /// macOS asks for what is missing, one after another.
    Allow,
    /// They change there what it asked for last.
    OpenSystemSettings,
    /// They look at what macOS allows: what does it allow now?
    SeePermissions,
    /// They look at the version: is there a newer one now?
    SeeVersion,
    /// All that is kept of them: what they asked for, what it remembers, what it
    /// was told to know in one app only, and what is recorded of what they said.
    Forget,
    /// All that is recorded of what they said.
    DeleteRecordings,
    /// What they talk with on this Mac, or why it does not work.
    TalkKeys(Result<TalkKey, String>),
    /// Where its icon is, to [`View::seeks_icon`](crate::View::seeks_icon).
    /// `None`: the menu bar has no room for it.
    Icon(Option<Point>),
    /// They have its menu open, or not any more.
    Menu(bool),
}
