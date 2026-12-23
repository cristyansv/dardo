//! What the user reads when a line did not run.

use std::borrow::Cow;

use freefall_protocol::NotDone;
use freefall_text::text::prefix;

const MAX_TITLE: usize = 80;
const MAX_MESSAGE: usize = 300;

/// Of the line of `title`. `why`: what the app or the safety gate answered,
/// often a code.
pub fn did_not_run(title: &str, why: &str) -> String {
    let message = format!("“{}” did not run: {}", prefix(title, MAX_TITLE), in_words(why));
    prefix(&message, MAX_MESSAGE).to_owned()
}

/// No code is for the user, nor what comes after it: that is for a model.
pub fn in_words(why: &str) -> Cow<'_, str> {
    let Some(code) = NotDone::of(why) else {
        return spelled_out(why);
    };
    let about = why.split_once(':').map_or("", |(_, about)| about.trim());
    Cow::Borrowed(match code {
        NotDone::AxFocusFailed => "the field does not take the keys",
        NotDone::AsksFirst => "the app asks something first",
        NotDone::BackgroundFocus => "it would bring its app to the front",
        NotDone::BadCommand if !about.is_empty() => about,
        NotDone::BadCommand => "this app cannot do that",
        NotDone::Compacting => "Claude Code is compacting its conversation",
        NotDone::CopyFailed => "the clipboard did not take it",
        NotDone::DrawLimit => "there are too many drawings already",
        NotDone::DrawSecureField => "nothing is drawn over a password",
        NotDone::ElementDisabled => "it is disabled right now",
        NotDone::GuideMode => "Guide mode never acts; switch to Background or Drive to run it",
        NotDone::Interrupted => "interrupted",
        NotDone::ModeUnavailable => "that mode is not available",
        NotDone::NoEcho => "the terminal does not show the text",
        NotDone::NoSuchText => "nothing there has these words",
        NotDone::NoTab => "no tab or window by that name",
        NotDone::NoTargetApp => "there is no app to do it in",
        NotDone::NotClosed => "it is still open",
        NotDone::NotInBackground => "it does not reach an app in the background",
        NotDone::NotMoved => "the tab is not where it was dropped",
        NotDone::NotSeen => "nobody can tell whether the text is there",
        NotDone::NothingToCancel => "no app asks anything",
        NotDone::OffTargetApp | NotDone::OffTargetElement => "this session only acts in its target app",
        NotDone::OffTargetWindow => "that place is covered, or outside of the app",
        NotDone::OpenFailed => "it did not open",
        NotDone::OpenInvalidUrl => "check the link or mail address",
        NotDone::OpenNotFound => "no app or folder by that name",
        NotDone::OpenSchemeRefused => "only HTTP, HTTPS and mailto drafts are supported",
        NotDone::OpenTimeout => "it takes too long to open",
        NotDone::ReplacementUnverified => "the field does not show the new text",
        NotDone::SelectionUnverified => "the text in the field cannot be selected",
        NotDone::StaleTarget | NotDone::NoFrameMapping => "the screen changed; try again",
        NotDone::StillThere => "the text is still in its field",
        NotDone::TabFailed => "it did not come to the front",
        NotDone::TargetChanged => "another app came to the front",
        NotDone::TargetNotFront => "its app is not in front",
    })
}

/// A code that nobody here knows is of an app of another version. All else is
/// in words, and may name something with an underscore.
fn spelled_out(why: &str) -> Cow<'_, str> {
    let code = why.split(':').next().unwrap_or_default();
    let is_code = code.chars().all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_'));
    match code.matches('_').count() {
        gaps if gaps > 0 && is_code => why.replacen('_', " ", gaps).into(),
        _ => why.into(),
    }
}
