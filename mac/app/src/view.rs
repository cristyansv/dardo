//! What there is to see in the windows of the app.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use freefall_data::Lack;
use freefall_protocol::Label;
use freefall_update::Update;

use crate::claude::{Claude, Missing};
use crate::notice::Notice;
use crate::ports::{Provider, SpeechModel};
use crate::settings::Settings;
use crate::sharing::Sharing;
use crate::tasks::Task;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct View {
    /// Of the program.
    pub version: &'static str,
    pub settings: Arc<Settings>,
    /// What the user has to put right before anything can be done.
    pub problem: Option<Problem>,
    /// `vendor:model` that thinks. Empty until it is known.
    pub model: String,
    /// Who writes down what the user says, in the same form.
    pub listener: String,
    /// What the brain does in another way than the user may expect, and why.
    pub remarks: Vec<String>,
    /// Who gets what. `None` until it is known.
    pub sharing: Option<Sharing>,
    /// The user has to say yes to that first.
    pub asks: bool,
    /// `None`: it was ready from the start, or somebody else thinks.
    pub claude: Option<Claude>,
    /// What the agent is doing. `None`: nobody is there yet.
    pub doing: Option<Label>,
    pub talk: Talk,
    /// Why Live does not go on although it is turned on, when `problem` and
    /// `asks` do not say it. It goes on by itself once it can.
    pub live_waits: Option<Notice>,
    pub card: Option<Card>,
    pub rehearsal: Option<Rehearsal>,
    /// The newest first.
    pub tasks: Arc<Vec<Task>>,
    /// What macOS does not let the app do.
    pub lacks: BTreeSet<Lack>,
    /// What they are asked for now, one after another, and how it can come.
    pub asked: Option<(Lack, Way)>,
    /// It wants to show them its icon in the menu bar, and only the windows
    /// know where that is: they answer with [`Wish::Icon`](crate::Wish::Icon).
    pub seeks_icon: bool,
    /// Empty until somebody asked them what they need.
    pub providers: Vec<Provider>,
    /// One that works, for when the chosen one does not.
    pub offer: Option<Provider>,
    /// The names of the keys that are saved.
    pub keys: BTreeSet<String>,
    pub new_key: Option<NewKey>,
    pub speech: Vec<SpeechModel>,
    pub download: Option<Download>,
    /// What the model knows about the user.
    pub memory: Vec<String>,
    /// By app.
    pub notes: BTreeMap<String, Vec<String>>,
    /// What is known of newer versions. `None`: nobody has looked yet, or
    /// nobody does.
    pub update: Option<Update>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// See [`View::problem`] and [`View::asks`].
    NeedsYou,
    Starting,
    /// Live is off: they hold the talk keys while they speak.
    Ready,
    Listening,
    Thinking,
    Working,
    /// There is a question on the screen.
    Asking,
    Paused,
}

impl View {
    /// Whether there is anything of them that can be forgotten.
    pub fn keeps_anything(&self) -> bool {
        let is_over = self.tasks.iter().any(|task| task.state.is_over());
        is_over || !self.memory.is_empty() || !self.notes.is_empty()
    }

    /// All of it in one word, for the icon in the menu bar and for whoever
    /// opens the box.
    pub fn status(&self) -> Status {
        let hears = matches!(self.talk, Talk::Held | Talk::Live { .. });
        match self.doing {
            Some(Label::Asking) => Status::Asking,
            Some(Label::Working) => Status::Working,
            _ if hears => Status::Listening,
            Some(Label::Thinking) => Status::Thinking,
            _ if self.problem.is_some() || self.asks => Status::NeedsYou,
            None => Status::Starting,
            Some(Label::Paused) => Status::Paused,
            Some(Label::Listening) if self.talk == Talk::LiveStarts => Status::Starting,
            Some(Label::Listening) => Status::Ready,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub notice: Notice,
    pub fix: Fix,
}

/// What puts a problem right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    /// To have it brought.
    Claude(Missing),
    /// To ask macOS for it.
    Allow(Lack),
    /// To look at the models again.
    Models,
    /// To try once more.
    Again,
}

/// How something can still come that macOS was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// They have its question or its settings in front of them.
    Asks,
    /// They did not allow it, and its settings are left.
    Settings,
    /// They were there, and only an app that begins sees what they changed.
    Restart,
}

/// Who hears the microphone.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Talk {
    #[default]
    Off,
    /// For as long as they hold the talk keys.
    Held,
    LiveStarts,
    /// With whom, and how many pictures a second they get.
    Live {
        with: String,
        fps: Option<f64>,
    },
}

/// What was said last, for as long as nobody closes it.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub text: String,
    /// It is why something did not work, and not an answer.
    pub is_problem: bool,
    /// What came of writing it into another app.
    pub note: Option<&'static str>,
}

/// Something that is only shown, and not done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rehearsal {
    Runs,
    /// The newest task has its steps.
    Done,
    Failed(String),
}

/// The last key they gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewKey {
    pub name: String,
    /// `None`: whoever gave it is being asked whether it is good. An error is
    /// why it was not saved.
    pub came: Option<Result<(), String>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Download {
    pub spec: String,
    /// How much of it is here, from 0 to 1, or why it did not come.
    pub share: Result<f64, String>,
}

impl Download {
    /// How far it is, or why it did not come.
    pub fn words(&self) -> Result<String, &str> {
        let share = self.share.as_ref();
        share
            .map(|share| format!("Loading, {:.0}%", 100.0 * share))
            .map_err(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_word_says_how_things_are() {
        let ready = View {
            doing: Some(Label::Listening),
            ..View::default()
        };
        assert_eq!(View::default().status(), Status::Starting);
        assert_eq!(ready.status(), Status::Ready);
        let paused = View {
            doing: Some(Label::Paused),
            ..View::default()
        };
        assert_eq!(paused.status(), Status::Paused);
        let asks = View {
            asks: true,
            ..View::default()
        };
        assert_eq!(asks.status(), Status::NeedsYou);
        let broken = View {
            problem: Some(Problem {
                notice: Notice::line("Pick a model"),
                fix: Fix::Models,
            }),
            ..ready.clone()
        };
        assert_eq!(broken.status(), Status::NeedsYou);
    }

    #[test]
    fn what_goes_on_comes_before_what_is_missing() {
        let mut view = View {
            doing: Some(Label::Listening),
            talk: Talk::Held,
            asks: true,
            ..View::default()
        };
        assert_eq!(view.status(), Status::Listening);
        for (label, status) in [
            (Label::Thinking, Status::Listening),
            (Label::Working, Status::Working),
            (Label::Asking, Status::Asking),
        ] {
            view.doing = Some(label);
            assert_eq!(view.status(), status);
        }
        view.talk = Talk::LiveStarts;
        view.doing = Some(Label::Thinking);
        assert_eq!(view.status(), Status::Thinking);
        (view.doing, view.asks) = (Some(Label::Listening), false);
        assert_eq!(view.status(), Status::Starting, "nobody hears them yet");
    }
}
