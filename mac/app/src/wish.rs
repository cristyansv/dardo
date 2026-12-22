//! What the user wants, from the windows of the app.

use freefall_system::Point;

use crate::settings::Settings;
use crate::shortcut::Shortcut;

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
    /// Write the answer where they were writing.
    Insert,
    CloseCard,
    Change(Box<dyn FnOnce(&mut Settings) + Send>),
    /// A key by its name, or no key of that name any more.
    Key(String, Option<String>),
    /// What is missing of Claude Code: it comes, and then their browser opens
    /// so that they can sign in.
    Claude,
    /// macOS asks for what is missing, one after another.
    Allow,
    /// They change there what it asked for last.
    OpenSystemSettings,
    /// They look at what macOS allows: what does it allow now?
    SeePermissions,
    /// They look at the models: which of them work now?
    SeeModels,
    /// They look at the version: is there a newer one now?
    SeeVersion,
    /// A speech model.
    Download(String),
    CancelDownload,
    Delete(String),
    /// All that is kept of them: the tasks, what it remembers, and what it was
    /// told to know in one app only.
    Forget,
    /// The keys to talk on this Mac, or why they do not work.
    TalkKeys(Result<Shortcut, String>),
    /// Where its icon is, to [`View::seeks_icon`](crate::View::seeks_icon).
    /// `None`: the menu bar has no room for it.
    Icon(Option<Point>),
    /// They have its menu open, or not any more.
    Menu(bool),
}
