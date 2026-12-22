//! One line of the brain, from the words to the deed.

use std::time::{Duration, Instant};

use freefall_lines::commands::{Elements, element_name};
use freefall_lines::{Command, Parsed, parse_line};
use freefall_protocol::brain::{AxElement, Platform};
use freefall_protocol::{Mode, WireCommand};
use serde_json::json;

use super::Client;
use crate::backend::AxAction;
use crate::plan::plan;
use crate::safety::check_mode;

/// The element the brain names is gone, or another one by now: it plans again
/// on what is there.
const STALE: &str = "stale_target";
const DISABLED: &str = "element_disabled";
const FOCUS: &str =
    "background_focus: focusing would steal the foreground in Background mode; use coordinates or Drive mode";

impl Client {
    /// A `wait` is the next line, and it is not over.
    pub(super) fn must_wait(&mut self) -> bool {
        let Some(Ok(line)) = self.queue.front().map(|next| self.read(next)) else {
            return false;
        };
        if self.stopping || line.verb != "wait" {
            return false;
        }
        let now = Instant::now();
        let over = now + Duration::from_millis(line.int("ms") as u64);
        let waits = now < *self.wake.get_or_insert(over);
        if !waits {
            self.wake = None;
        }
        waits
    }

    /// What came of it, for the brain. The user hears of it as well.
    pub(super) fn carry_out(&mut self, order: &WireCommand) -> Result<(), String> {
        if self.stopping {
            return Err("bad_command: stopped by the user".into());
        }
        let line = match self.read(order) {
            Ok(line) => line,
            Err(why) => {
                self.words.push(format!("{}: not done, {why}", order.line));
                return Err(why);
            }
        };
        // The brain does these by itself, and only hears that they had their
        // turn.
        if line.fits_guide() && !line.only_shows() {
            return Ok(());
        }
        let done = match line.only_shows() {
            true => Ok(()),
            false => self.act(&line, order),
        };
        if !line.only_shows() && !self.terms.mode.posts_nothing() {
            self.expect_a_change();
        }
        self.words.push(match done.as_ref().map_err(String::as_str) {
            Ok(()) => in_words(&line),
            Err(why @ "off_target_window") => format!("{}: not done, {why}. {}", in_words(&line), hint(&line)),
            Err(why) => format!("{}: not done, {why}", in_words(&line)),
        });
        done
    }

    fn read(&self, order: &WireCommand) -> Result<Command, String> {
        let element = match &order.element {
            Some(named) => Some((named, self.shown.row(named).ok_or(STALE)?)),
            None => None,
        };
        let elements = element.map(|(named, row)| Elements {
            table: named.table.clone().into(),
            items: [(named.n.into(), json!(row))].into(),
        });
        let picture = order.frame_seq.and_then(|number| self.shown.find(number));
        let size = picture.map(|picture| (picture.frame[0].into(), picture.frame[1].into()));
        let (width, height) = size.unzip();
        let windows_keys = self.terms.platform == Platform::Windows;
        match parse_line(&order.line, width, height, 0, elements.as_ref(), windows_keys) {
            Some(Parsed::Command(line)) => Ok(line),
            Some(Parsed::Rejected(rejected)) => Err(format!("bad_command: {}", rejected.reason)),
            None => Err("bad_command: unparsed".into()),
        }
    }

    fn act(&mut self, line: &Command, order: &WireCommand) -> Result<(), String> {
        let mode = self.terms.mode;
        let target = self.terms.scope.binding();
        check_mode(mode, order.mode, target.is_some())?;
        if let Some(named) = &order.element {
            let seen = self.shown.row(named).cloned().ok_or(STALE)?;
            return self.use_element(line, &seen);
        }
        match line.verb.as_str() {
            "open" => return self.open(line.text()),
            "copy" => return Err("bad_command: this client cannot copy pictures".into()),
            "release" if line.key() == "all" => {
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
            return Err("off_target_app".into());
        }
        match self.terms.mode {
            Mode::DryRun => Ok(()),
            _ => Err("bad_command: this client cannot open apps or folders yet".into()),
        }
    }

    /// `seen`: the element as the brain knows it.
    fn use_element(&mut self, line: &Command, seen: &AxElement) -> Result<(), String> {
        let picture = self.shown.last().ok_or(STALE)?;
        let (rows, _) = self.elements(picture)?.ok_or(STALE)?;
        let element = rows.into_iter().find(|row| is_still(row, seen)).ok_or(STALE)?;
        let action = match line.verb.as_str() {
            "el_press" => AxAction::Press,
            "el_focus" => AxAction::Focus,
            "el_type" => AxAction::Insert(line.text().into()),
            _ => return Err("bad_command: not something to do with an element".into()),
        };
        if element.enabled == Some(false) && action != AxAction::Focus {
            return Err(DISABLED.into());
        }
        if self.terms.mode == Mode::Background && takes_the_focus(&action, &element.role) {
            return Err(FOCUS.into());
        }
        match (self.terms.mode, self.terms.scope.binding()) {
            (Mode::DryRun, _) => Ok(()),
            (_, Some(target)) => self.backends.ax.act(target, &element, &action),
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
fn takes_the_focus(action: &AxAction, role: &str) -> bool {
    match action {
        AxAction::Focus => true,
        AxAction::Press => matches!(role, "field" | "combobox" | "document"),
        AxAction::Insert(_) => false,
    }
}

/// As the brain wrote it, and what the element is called that it names by a
/// number.
fn in_words(line: &Command) -> String {
    let written = line.as_written();
    match line.element().map(element_name) {
        Some(name) if !name.is_empty() => format!("{written} ({name})"),
        _ => written.into(),
    }
}

/// What the user can look at when the window did not take it.
fn hint(line: &Command) -> &'static str {
    match line.point().is_some() || line.key() == "mouse" {
        true => "Is that place inside the window, with nothing over it?",
        false => "Is the window still open, and the field you mean selected in it?",
    }
}
