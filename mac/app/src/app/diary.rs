//! What the diary says: what happened, and what is not as it was. Never what
//! was said, written or shown, only how many letters it had.

use freefall_hands::Takeover;
use freefall_protocol::brain::{LiveActivity, LiveTranscript, Speaker};
use freefall_protocol::{ErrorEvent, Label};
use freefall_text::text::len;
use freefall_update::Update;

use super::live::Live;
use super::{App, Event};
use crate::microphone::{self, Microphone};
use crate::open;
use crate::session::Told;
use crate::wish::Wish;

/// What it knows from before.
#[derive(Default)]
pub(super) struct Noted {
    is_live: bool,
    /// What happened last. It switched Live, if something did.
    cause: &'static str,
    /// Of each thing that it follows.
    lines: Lines,
    /// The model wrote something since it was through.
    has_written: bool,
}

/// How each of them is. `None`: there is nothing to say about it.
type Lines = [Option<String>; 8];

impl App {
    pub(super) fn begin_diary(&mut self) {
        let (version, is_live) = (self.view.version, self.view.settings.live);
        let start = format!("Version {version} starts, Live is {}", on(is_live));
        self.ports.diary.write(&start);
        (self.noted.is_live, self.noted.lines) = (is_live, self.lines());
    }

    pub(super) fn end_diary(&self) {
        self.ports.diary.write(match self.is_replaced {
            true => "Ends: the newer version has its place",
            false => "Ends: the user quits",
        });
    }

    pub(super) fn note(&mut self, event: &Event) {
        if let Some(line) = self.noted.line(event) {
            self.ports.diary.write(&line);
        }
        self.noted.cause = event.cause();
    }

    /// They are on a call, and want Live to hear them.
    pub(super) fn note_all_the_same(&self) {
        let line = format!("Live listens all the same, by {}", self.noted.cause);
        self.ports.diary.write(&line);
    }

    /// Whatever came of the last event.
    pub(super) fn note_changes(&mut self) {
        let is_live = self.view.settings.live;
        if is_live != self.noted.is_live {
            let switch = format!("Live is {}, by {}", on(is_live), self.noted.cause);
            self.ports.diary.write(&switch);
        }
        let lines = self.lines();
        for (is, was) in lines.iter().zip(&self.noted.lines) {
            if let Some(line) = is.as_ref().filter(|_| is != was) {
                self.ports.diary.write(line);
            }
        }
        (self.noted.is_live, self.noted.lines) = (is_live, lines);
    }

    /// Of a notice only its line: the rest may be the words of a service.
    fn lines(&self) -> Lines {
        let view = &self.view;
        let keys = if self.wants.talks { "down" } else { "up" };
        let is_open = self.microphone.as_ref().is_some_and(Microphone::is_open);
        let live = match &self.live {
            Live::Off => "Live stops".into(),
            Live::Starts => "Live starts".into(),
            Live::On { with, .. } => format!("Live listens, with {with}"),
        };
        let doing = match view.doing {
            None => "No session",
            Some(Label::Listening) => "Idle",
            Some(Label::Thinking) => "Thinks",
            Some(Label::Working) => "Works",
            Some(Label::Asking) => "Waits for the user",
            Some(Label::Paused) => "Paused",
        };
        let problem = view.problem.as_ref().map(|problem| &problem.notice.short);
        let waits = view.live_waits.as_ref().map(|notice| &notice.short);
        let newer = view.update.as_ref().and_then(Update::release);
        let internet = if self.mind.online.is() {
            "There is internet"
        } else {
            "No internet"
        };
        [
            Some(format!("The talk keys are {keys}")),
            // That it opens is told once it does.
            (!is_open).then(|| "The microphone closes".into()),
            Some(live),
            self.yields().map(|why| format!("{why}: Live waits")),
            Some(doing.into()),
            Some(internet.into()),
            Some(problem.map_or_else(|| "No problem any more".into(), |why| format!("Problem: {why}"))),
            waits.map(|why| format!("Problem: {why}")),
            newer.map(|release| format!("Version {} is there", release.version)),
        ]
    }
}

fn on(is_on: bool) -> &'static str {
    if is_on { "on" } else { "off" }
}

impl Noted {
    /// Of most events nobody would look for one.
    fn line(&mut self, event: &Event) -> Option<String> {
        match event {
            Event::Session(open::News::Told(news)) => self.told(news),
            Event::Microphone(news) => heard(news),
            _ => None,
        }
    }

    fn told(&mut self, news: &Told) -> Option<String> {
        let line = match news {
            Told::Talks(LiveActivity { who, active, .. }) if *who == Speaker::User => match active {
                true => "Somebody talks".into(),
                false => "Nobody talks any more".into(),
            },
            Told::Heard(LiveTranscript { role, text, is_final }) => match (role, is_final) {
                (Speaker::User, Some(true)) => format!("Heard {} letters", len(text)),
                (Speaker::User, _) => format!("Heard {} letters so far", len(text)),
                (Speaker::Agent, _) if text.is_empty() => match std::mem::take(&mut self.has_written) {
                    true => "The model is through".into(),
                    false => "The model is through: silent".into(),
                },
                (Speaker::Agent, Some(true)) => self.writes(text),
                (Speaker::Agent, _) => return None,
            },
            Told::Says(text) => self.writes(text),
            Told::Shows(_) => {
                self.has_written = true;
                "The model shows something".into()
            }
            Told::Asks { by_itself: false, .. } => "Asks before it goes on".into(),
            Told::Asks { by_itself: true, .. } => "Says what comes, and waits a moment".into(),
            Told::NeverMind => "Nobody waits for the answer any more".into(),
            Told::Error(ErrorEvent { code, tried, .. }) => match tried {
                Some(tried) => {
                    self.has_written = true;
                    format!("Did not work: {code}. Things tried: {}", tried.len())
                }
                None => format!("Error: {code}"),
            },
            Told::Ended => "The brain is gone".into(),
            _ => return None,
        };
        Some(line)
    }

    fn writes(&mut self, text: &str) -> String {
        self.has_written = true;
        format!("The model writes {} letters", len(text))
    }
}

fn heard(news: &microphone::News) -> Option<String> {
    use microphone::News;
    match news {
        News::Opened(name) => Some(format!("The microphone opens: {name}")),
        News::Silent => Some("The microphone gives no sound".into()),
        News::Sound { is_back: true, .. } => Some("The microphone gives sound again".into()),
        News::Lost { why, .. } => Some(format!("The microphone fails: {why}")),
        // What they are told says it.
        News::Hears | News::Shut | News::Sound { .. } | News::Said(_) => None,
    }
}

impl Event {
    /// What switched Live, if this did.
    fn cause(&self) -> &'static str {
        match self {
            Event::Wish(Some(Wish::Talk(_))) => "the talk keys",
            Event::Wish(_) => "the menu",
            Event::Session(open::News::Takeover(Takeover::Control(_))) => "Control twice",
            Event::Session(open::News::Takeover(_)) => "Esc twice",
            Event::Session(open::News::Told(_)) => "voice",
            Event::Microphone(_) | Event::Show(_) | Event::Mind(_) | Event::Errand(_) => "itself",
        }
    }
}
