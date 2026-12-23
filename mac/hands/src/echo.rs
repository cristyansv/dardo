//! In a terminal a Return goes once the program there has read what was typed.
//!
//! It reads all that has come as one piece. When it was busy, that is the text and the Return, and Claude Code and
//! Codex take both for something pasted: the Return is a new line in it, and nothing was sent.
//!
//! A long text goes no faster than the terminal takes it.

use std::borrow::Cow;
use std::time::{Duration, Instant};

use freefall_lines::apps::is_terminal;
use freefall_protocol::NotDone;
use freefall_system::{Desk, Handle};

use crate::brake::Ticket;
use crate::order::Refusal;
use crate::plan::{Event, Input, To};

/// How long the keys rest before each part of a text. Of those that come faster some are lost on their way, with what
/// is in them. Measured with Claude Code in iTerm2 on an M2: 1 ms loses most of a long text, 2 ms some of it, 5 ms
/// nothing. Twice that, for a slower Mac. An M3 Max lost nothing at any speed.
const PACE: Duration = Duration::from_millis(10);
/// It takes them as fast as they come.
const APPLES: &str = "com.apple.Terminal";

const LOOK: Duration = Duration::from_millis(10);
/// A Return that comes sooner than anybody types is still a part of the text.
const AFTER: Duration = Duration::from_millis(130);
/// The same where nobody can see whether the text is there.
const BLIND: Duration = Duration::from_millis(300);
const PATIENCE: Duration = Duration::from_millis(1_500);
/// Later it was read long ago, and they may have changed it by hand.
const RECENT: Duration = Duration::from_secs(5);

/// So many letters tell a text by its end.
const END: usize = 24;
/// Fewer in one piece with their Return are sent as if somebody had typed them (measured with Claude Code).
const AS_PASTED: usize = 60;
/// What some show in place of a text that is longer than this: "[Pasted text #1]", "[Pasted Content 1024 chars]".
const PASTED: &str = "[Pasted";
const LONG: usize = 500;

const NOT_THERE: &str = "the terminal does not show this text, so Return was not pressed. Something else may \
                         have the keys: look, and click into the terminal first. If it never shows what is typed \
                         there, press return again";

/// One that has the keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Terminal {
    pub app: i32,
    /// It loses what comes too fast.
    is_slow: bool,
}

/// The app that gets these keys.
pub fn app_of(desk: &dyn Desk, keys: To) -> Option<i32> {
    match keys {
        // A panel over the one in front can have them, such as Spotlight.
        To::System => desk.typing().ok().flatten().or_else(|| Some(desk.front()?.pid)),
        To::Process(app) => Some(app),
        To::Nowhere => None,
    }
}

/// The same, when that is a terminal.
pub fn terminal(desk: &dyn Desk, keys: To) -> Option<Terminal> {
    let app = app_of(desk, keys)?;
    let app = desk.apps().into_iter().find(|one| one.pid == app)?;
    let bundle = app.bundle.filter(|bundle| is_terminal(bundle))?;
    Some(Terminal {
        app: app.pid,
        is_slow: bundle != APPLES,
    })
}

impl Terminal {
    /// These, so that all of them arrive there and the last Return is one.
    pub fn takes(self, events: &[Event]) -> Cow<'_, [Event]> {
        let events = apart(events);
        if !self.is_slow {
            return events;
        }
        // Before the first part too: another line may have typed just now.
        let rests = |event: &Event| {
            matches!(event.input, Input::Text(_)).then(|| Event {
                input: Input::Rest(PACE),
                ..event.clone()
            })
        };
        let paced = events
            .iter()
            .flat_map(|event| rests(event).into_iter().chain([event.clone()]));
        paced.collect::<Vec<_>>().into()
    }
}

/// The break at the end of a text becomes a key of its own.
fn apart(events: &[Event]) -> Cow<'_, [Event]> {
    let Some((last, before)) = events.split_last() else {
        return events.into();
    };
    let line = match &last.input {
        Input::Text(text) => text.strip_suffix('\n'),
        _ => None,
    };
    let Some(line) = line else {
        return events.into();
    };
    let line = [
        Input::Text(line.into()),
        Input::KeyDown("return"),
        Input::KeyUp("return"),
    ];
    let line = line.map(|input| Event { input, ..last.clone() });
    [before, &line].concat().into()
}

/// What was typed in a terminal since the last key.
#[derive(Default)]
pub struct Echo {
    end: String,
    letters: usize,
    at: Option<Instant>,
    /// What it showed before a text that would count as pasted. The same text can stand there from an earlier time.
    before: String,
}

impl Echo {
    /// Before these go to a terminal.
    pub fn begins(&mut self, events: &[Event], desk: &dyn Desk, terminal: i32) {
        let texts = events.iter().filter_map(|event| match &event.input {
            Input::Text(text) => Some(text.chars().count()),
            _ => None,
        });
        if texts.sum::<usize>() >= AS_PASTED {
            let field = desk.elements(terminal).focused();
            self.before = field.and_then(|field| shown(&field)).unwrap_or_default();
        }
    }

    /// It went out, to a terminal or elsewhere.
    pub fn note(&mut self, input: &Input, is_terminal: bool) {
        match input {
            Input::Text(text) if is_terminal => {
                self.end.extend(letters(text));
                self.letters += letters(text).count();
                let more = self.end.chars().count().saturating_sub(END);
                self.end = self.end.chars().skip(more).collect();
                self.at = Some(Instant::now());
            }
            Input::KeyUp(_) | Input::Rest(_) | Input::Taken => {}
            _ => *self = Echo::default(),
        }
    }

    /// Before the next event goes there. A stop ends it, too.
    pub fn wait(&mut self, next: &Input, desk: &dyn Desk, terminal: i32, ticket: &Ticket) -> Result<(), Refusal> {
        let is_recent = self.at.is_some_and(|at| at.elapsed() < RECENT);
        if !is_recent || !matches!(next, Input::KeyDown("return" | "enter")) {
            return Ok(());
        }
        let field = desk.elements(terminal).focused();
        let until = Instant::now() + PATIENCE;
        let is_there = loop {
            let is_there = field.as_ref().and_then(|field| self.is_in(field));
            if is_there != Some(false) || Instant::now() >= until || !ticket.rest(LOOK) {
                break is_there;
            }
        };
        if is_there == Some(false) && ticket.holds() {
            // Only once: who asks again knows better.
            *self = Echo::default();
            return Err(Refusal::saying(NotDone::NoEcho, NOT_THERE));
        }
        ticket.rest(if is_there.is_some() { AFTER } else { BLIND });
        Ok(())
    }

    /// `None`: it does not say what it shows.
    fn is_in(&self, field: &Handle) -> Option<bool> {
        let shown = shown(field)?;
        let is_new = |text: &str| shown.matches(text).count() > self.before.matches(text).count();
        Some(self.letters >= LONG && is_new(PASTED) || is_new(&self.end))
    }
}

fn shown(field: &Handle) -> Option<String> {
    Some(letters(&field.value()?).collect())
}

/// Without what a program puts between them so that they fit into its window,
/// and what stands for nothing: in an empty line of a page, and in an empty cell
/// of iTerm2.
pub fn letters(text: &str) -> impl Iterator<Item = char> {
    let is_frame = |letter: &char| ('\u{2500}'..='\u{257f}').contains(letter);
    let is_nothing = |letter: &char| matches!(letter, '\0' | '\u{200b}' | '\u{2060}' | '\u{feff}');
    text.chars()
        .filter(move |letter| !letter.is_whitespace() && !is_frame(letter) && !is_nothing(letter))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_system::testing::{FakeDesk, FakeElement};
    use freefall_system::{Attribute, Element};

    use super::*;
    use crate::brake::Brake;

    const TERMINAL: i32 = 700;
    const SPOTLIGHT: i32 = 701;
    const ITERM: i32 = 702;
    const APPLES_OWN: Terminal = Terminal {
        app: TERMINAL,
        is_slow: false,
    };
    const ANOTHER: Terminal = Terminal {
        app: ITERM,
        is_slow: true,
    };
    const RETURN: Input = Input::KeyDown("return");

    /// A terminal in front. It shows this once it was asked so many times.
    fn desk(shows: &str, late: usize) -> (FakeDesk, Arc<FakeElement>) {
        desk_after("$ ", shows, late)
    }

    fn desk_after(before: &str, shows: &str, late: usize) -> (FakeDesk, Arc<FakeElement>) {
        let desk = FakeDesk::new();
        desk.open_app(SPOTLIGHT, "Spotlight", "com.apple.Spotlight");
        desk.open_app(TERMINAL, "Terminal", "com.apple.Terminal");
        let field = FakeElement::new("AXTextArea").with("AXValue", Attribute::Text(before.into()));
        let field = field.writing().late(late);
        field.set("AXValue", Attribute::Text(shows.into()));
        let root = FakeElement::new("AXApplication").of(TERMINAL);
        desk.describe(
            TERMINAL,
            root.with("AXFocusedUIElement", Attribute::Element(field.clone())),
        );
        (desk, field)
    }

    fn typed(texts: &[&str]) -> Echo {
        let mut echo = Echo::default();
        for text in texts {
            echo.note(&Input::Text(text.to_string()), true);
        }
        echo
    }

    /// Whether the Return may go, how often it looked, and whether it took its time.
    fn returns(echo: &mut Echo, shows: &str, late: usize) -> (bool, usize, bool) {
        let ((desk, field), since) = (desk(shows, late), Instant::now());
        let goes = echo.wait(&RETURN, &desk, TERMINAL, &Brake::default().ticket());
        (goes.is_ok(), field.reads(), since.elapsed() >= AFTER)
    }

    #[test]
    fn a_return_waits_until_the_text_is_there() {
        let mut echo = typed(&["git status ", "--short"]);
        assert_eq!(returns(&mut echo, "$ git status --short", 4), (true, 5, true));
        // It breaks a line where its window ends, and draws a frame around it.
        let text = "Tell me why the build of yesterday took so long";
        let shown = "│ > Tell me why the build of    │\n│   yesterday took so long      │\n╰──────╯";
        assert_eq!(returns(&mut typed(&[text]), shown, 1), (true, 2, true));
        // iTerm2 says which of its cells are empty.
        let shown = "❯ Tell me why the build of\0\0\n\0\0yesterday took so long\0\0";
        assert_eq!(returns(&mut typed(&[text]), shown, 1), (true, 2, true));
        let long = "word ".repeat(200);
        assert!(returns(&mut typed(&[&long]), "> [Pasted text #1 +3 lines]", 2).0);
    }

    /// The program there read none of it yet, and would take text and Return for something pasted.
    #[test]
    fn what_is_there_from_before_is_not_this_text() {
        let goes = |before: &str, text: &str, shows: &str, late: usize| {
            let (desk, field) = desk_after(before, shows, late);
            let mut echo = Echo::default();
            let event = Event {
                input: Input::Text(text.into()),
                flags: 0,
            };
            echo.begins(std::slice::from_ref(&event), &desk, TERMINAL);
            echo.note(&event.input, true);
            let goes = echo.wait(&RETURN, &desk, TERMINAL, &Brake::default().ticket());
            (goes.is_ok(), field.reads())
        };
        let text = "Look at the tests that failed tonight and tell me which of them are new";
        let before = format!("❯ {text}\n⏺ None of them.\n❯ ");
        let after = format!("{before}{text}");
        assert_eq!(goes(&before, text, &after, 5), (true, 6));
        assert!(!goes(&before, text, &before, 0).0, "it never came");
        let long = "word ".repeat(200);
        let (before, after) = ("❯ [Pasted text #1]\n❯ ", "❯ [Pasted text #1]\n❯ [Pasted text #2]");
        assert_eq!(goes(before, &long, after, 5), (true, 6));
        // Of a short one and its Return nobody thinks that they are pasted.
        assert_eq!(goes("❯ go on\n❯ ", "go on", "❯ go on\n❯ go on", 5), (true, 1));
    }

    #[test]
    fn it_does_not_go_when_the_text_went_elsewhere() {
        let mut echo = typed(&["git status"]);
        assert!(!returns(&mut echo, "$ [Pasted text #1]", 0).0);
        // They ask for it once more: it is a password, which never shows.
        assert_eq!(returns(&mut echo, "$ Password:", 0), (true, 0, false));
    }

    #[test]
    fn only_a_return_after_a_text_waits() {
        let waits = |echo: &mut Echo, next: Input| {
            let (desk, field) = desk("$ ls", 0);
            echo.wait(&next, &desk, TERMINAL, &Brake::default().ticket()).unwrap();
            field.reads() > 0
        };
        assert!(waits(&mut typed(&["ls"]), Input::KeyDown("enter")));
        assert!(!waits(&mut typed(&["ls"]), Input::KeyDown("tab")));
        assert!(!waits(&mut Echo::default(), RETURN));
        let mut echo = typed(&["ls"]);
        echo.at = Instant::now().checked_sub(RECENT);
        assert!(!waits(&mut echo, RETURN), "it was read long ago");
        let mut echo = typed(&["ls"]);
        echo.note(&Input::KeyDown("tab"), true);
        assert!(!waits(&mut echo, RETURN), "the tab may have changed it");
        echo.note(&Input::Text("ls".into()), false);
        assert!(!waits(&mut echo, RETURN), "it went to another app");
    }

    #[test]
    fn a_stop_ends_the_wait() {
        let ((desk, _), brake) = (desk("$ ", 0), Brake::default());
        let ticket = brake.ticket();
        brake.pull();
        let since = Instant::now();
        assert_eq!(typed(&["ls"]).wait(&RETURN, &desk, TERMINAL, &ticket), Ok(()));
        assert!(since.elapsed() < PATIENCE);
    }

    #[test]
    fn it_is_told_by_the_app_that_has_the_keys() {
        let (desk, _) = desk("$ ", 0);
        assert_eq!(terminal(&desk, To::System), Some(APPLES_OWN));
        assert_eq!(terminal(&desk, To::Process(TERMINAL)), Some(APPLES_OWN));
        assert_eq!(terminal(&desk, To::Process(SPOTLIGHT)), None);
        assert_eq!(terminal(&desk, To::Nowhere), None);
        desk.say_who_types(Ok(Some(SPOTLIGHT)));
        assert_eq!(terminal(&desk, To::System), None, "it opened over the terminal");
        desk.open_app(ITERM, "iTerm2", "com.googlecode.iterm2");
        assert_eq!(terminal(&desk, To::Process(ITERM)), Some(ANOTHER));
    }

    fn takes(terminal: Terminal, texts: &[&str]) -> Vec<Input> {
        let event = |text: &&str| Event {
            input: Input::Text(text.to_string()),
            flags: 0,
        };
        let events: Vec<_> = texts.iter().map(event).collect();
        let taken = terminal.takes(&events);
        taken.iter().map(|event| event.input.clone()).collect()
    }

    #[test]
    fn a_break_at_the_end_is_a_key_of_its_own() {
        let text = |text: &str| Input::Text(text.into());
        let inputs = |texts: &[&str]| takes(APPLES_OWN, texts);
        assert_eq!(inputs(&["one\ntwo", " three"]), [text("one\ntwo"), text(" three")]);
        let ends = [text("one\n"), text("two"), RETURN, Input::KeyUp("return")];
        assert_eq!(inputs(&["one\n", "two\n"]), ends);
    }

    /// A prompt in iTerm2 lost whole parts of a text that came at once.
    #[test]
    fn a_long_text_goes_no_faster_than_the_terminal_takes_it() {
        let text = |text: &str| Input::Text(text.into());
        let (one, two, rest) = (text("one"), text("two"), Input::Rest(PACE));
        let ends = [RETURN, Input::KeyUp("return")];
        let paced = [rest.clone(), one.clone(), rest, two.clone()];
        assert_eq!(takes(ANOTHER, &["one", "two\n"]), [&paced[..], &ends].concat());
        assert_eq!(takes(APPLES_OWN, &["one", "two\n"]), [&[one, two][..], &ends].concat());
        assert_eq!(takes(ANOTHER, &[]), []);
    }
}
