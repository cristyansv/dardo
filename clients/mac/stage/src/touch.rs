//! What the user does to what is shown.

/// For whoever runs the app. [`Stage::touched`](crate::Stage::touched) takes
/// each one first.
#[derive(Debug, Clone, PartialEq)]
pub enum Touch {
    /// The agent stops.
    Stop,
    /// To the question.
    Yes,
    No,
    /// The pointer is over the question, or left it.
    Over(bool),
    /// One drawing goes, by its number.
    Dismiss(u64),
    /// So do all on the same window as that one.
    DismissWindow(u64),
    /// All of them go.
    Clear,
    /// No more drawings, until the user says so.
    Pause,
    /// The answer goes to the pasteboard.
    Copy(String),
    /// It goes to where the user types.
    Insert(String),
}
