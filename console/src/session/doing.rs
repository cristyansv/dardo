//! One line of the brain, from the words to the deed.

use std::time::Duration;

use freefall_lines::{Command, Deed, Effect, Hold, Verb, received};
use freefall_protocol::brain::{AxElement, Platform};
use freefall_protocol::{Mode, NotDone, WireCommand};

use super::Client;
use crate::plan::plan;
use crate::safety::check_mode;

/// The element the brain names is gone, or another one by now: it plans again
/// on what is there.
const STALE: &str = NotDone::StaleTarget.as_str();
const FOCUS: &str = "focusing would steal the foreground in Background mode; use coordinates or Drive mode";

impl Client {
    /// A `wait` is the next line, and it is not over.
    pub(super) fn must_wait(&mut self) -> bool {
        let next = self.queue.front().filter(|_| !self.stopping);
        let Some(Ok(Verb::Wait(ms))) = next.map(|next| self.read(next).map(|line| line.verb)) else {
            return false;
        };
        let now = self.link.now();
        let over = now + Duration::from_millis(ms);
        let waits = now < *self.wake.get_or_insert(over);
        if !waits {
            self.wake = None;
        }
        waits
    }

    /// What came of it, for the brain. The user hears of it as well.
    pub(super) fn carry_out(&mut self, order: &WireCommand) -> Result<(), String> {
        if self.stopping {
            return Err(NotDone::BadCommand.saying("stopped by the user"));
        }
        let line = match self.read(order) {
            Ok(line) => line,
            Err(why) => {
                self.words.push(format!("{}: not done, {why}", order.line));
                return Err(why);
            }
        };
        let done = match line.effect() {
            // The brain does it by itself, and only hears that it had its
            // turn.
            Effect::None => return Ok(()),
            Effect::Shows => Ok(()),
            Effect::Acts | Effect::Prepares => {
                let done = self.act(&line, order);
                if !self.terms.mode.posts_nothing() {
                    self.expect_a_change();
                }
                done
            }
        };
        self.words.push(match done.as_ref().map_err(String::as_str) {
            Ok(()) => in_words(&line),
            Err(why) if why == NotDone::OffTargetWindow.as_str() => {
                format!("{}: not done, {why}. {}", in_words(&line), hint(&line))
            }
            Err(why) => format!("{}: not done, {why}", in_words(&line)),
        });
        done
    }

    fn read(&self, order: &WireCommand) -> Result<Command, String> {
        let element = match &order.element {
            Some(named) => Some(self.shown.row(named).ok_or(STALE)?),
            None => None,
        };
        let picture = order.frame_seq.and_then(|number| self.shown.find(number));
        let size = picture.map(|picture| picture.frame.into());
        received(order, size, element, self.terms.platform == Platform::Windows)
    }

    fn act(&mut self, line: &Command, order: &WireCommand) -> Result<(), String> {
        let mode = self.terms.mode;
        let target = self.terms.scope.binding();
        check_mode(mode, order.mode, target.is_some())?;
        match (&line.verb, &order.element) {
            (Verb::Use(_, deed), Some(named)) => {
                let seen = self.shown.row(named).cloned().ok_or(STALE)?;
                return self.use_element(deed, &seen);
            }
            (Verb::Open(name), _) => return self.open(name),
            (Verb::Tab(_), _) => return self.cannot("go to a tab by its name"),
            (Verb::Copy(_), _) => return Err(NotDone::BadCommand.saying("this client cannot copy pictures")),
            (Verb::Release(None), _) => {
                return match mode {
                    Mode::DryRun => Ok(()),
                    _ => self.backends.input.release_all().map(drop),
                };
            }
            _ => {}
        }
        let picture = order.frame_seq.and_then(|number| self.shown.find(number));
        let events = plan(line, picture)?;
        if mode == Mode::DryRun {
            return Ok(());
        }
        self.backends.input.post(&events, mode, target).inspect_err(|_| {
            // Some of it may have gone out.
            self.let_go();
        })
    }

    /// No app is opened yet, and a session about one app would open no other.
    fn open(&self, name: &str) -> Result<(), String> {
        let program = |name: &str| name.trim().to_lowercase().trim_end_matches(".exe").to_owned();
        if self.terms.scope.app().is_some_and(|app| program(app) != program(name)) {
            return Err(NotDone::OffTargetApp.as_str().into());
        }
        self.cannot("open apps or folders")
    }

    /// A dry run only tells what it would do.
    fn cannot(&self, what: &str) -> Result<(), String> {
        match self.terms.mode {
            Mode::DryRun => Ok(()),
            _ => Err(NotDone::BadCommand.saying(format_args!("this client cannot {what} yet"))),
        }
    }

    /// `seen`: the element as the brain knows it.
    fn use_element(&mut self, deed: &Deed, seen: &AxElement) -> Result<(), String> {
        let picture = self.shown.last().ok_or(STALE)?;
        let (rows, _) = self.elements(picture)?.ok_or(STALE)?;
        let element = rows.into_iter().find(|row| is_still(row, seen)).ok_or(STALE)?;
        if element.enabled == Some(false) && *deed != Deed::Focus {
            return Err(NotDone::ElementDisabled.as_str().into());
        }
        if self.terms.mode == Mode::Background && takes_the_focus(deed, &element.role) {
            return Err(NotDone::BackgroundFocus.saying(FOCUS));
        }
        match (self.terms.mode, self.terms.scope.binding()) {
            (Mode::DryRun, _) => Ok(()),
            (_, Some(target)) => self.backends.ax.act(target, &element, deed),
            (_, None) => Err(STALE.into()),
        }
    }
}

/// The same element in the same place, give or take a pixel.
fn is_still(now: &AxElement, seen: &AxElement) -> bool {
    let names = |row: &AxElement| {
        let names = [&row.title, &row.label, &row.placeholder, &row.id];
        (row.role.clone(), names.map(Clone::clone))
    };
    let place = |row: &AxElement| [row.x, row.y, row.w, row.h];
    let moved = place(now)
        .into_iter()
        .zip(place(seen))
        .any(|(now, seen)| (now - seen).abs() > 1);
    names(now) == names(seen) && !moved
}

/// To press where one writes focuses it too.
fn takes_the_focus(deed: &Deed, role: &str) -> bool {
    match deed {
        Deed::Focus => true,
        Deed::Press => matches!(role, "field" | "combobox" | "document"),
        Deed::Type(_) => false,
    }
}

/// As the brain wrote it, and what the element is called that it names by a
/// number.
fn in_words(line: &Command) -> String {
    match line.element().map_or("", |element| element.name()) {
        "" => line.written.clone(),
        name => format!("{} ({name})", line.written),
    }
}

/// What the user can look at when the window did not take it.
fn hint(line: &Command) -> &'static str {
    let is_the_mouse = matches!(
        line.verb,
        Verb::Hold(Hold::Mouse(_)) | Verb::Release(Some(Hold::Mouse(_)))
    );
    match line.point().is_some() || is_the_mouse {
        true => "Is that place inside the window, with nothing over it?",
        false => "Is the window still open, and the field you mean selected in it?",
    }
}
