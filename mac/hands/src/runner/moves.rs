//! A tab that is dragged has moved when it is where it was dropped. An app can
//! take the one beside it, or none.

use std::time::{Duration, Instant};

use freefall_lines::called::plain;
use freefall_protocol::{Mode, NotDone};
use freefall_system::{Handle, Point, Process, Rect};

use super::Runner;
use super::send::LOOK;
use crate::brake::Ticket;
use crate::order::{Action, Done, Order, Refusal, Scope};
use crate::tabs::{shown_by, tabs_in};

/// For an app to say what is in the bar.
const TELLS_WITHIN: Duration = Duration::from_millis(150);
/// The others make room for it while somebody looks on.
const MOVES_WITHIN: Duration = Duration::from_secs(1);

/// The tab that somebody takes with the pointer.
pub(super) struct Moving {
    app: Process,
    /// Its bar can be another one afterwards: in a terminal each tab is a window.
    name: String,
    /// So many of the bar are before it.
    nth: usize,
    dropped: Point,
}

/// A tab among those of its window.
struct Place {
    nth: usize,
    /// No other one is as near to where it was dropped.
    is_nearest: bool,
}

impl Runner {
    /// What the order is to move, if that is a tab.
    pub(super) fn moving_of(&self, order: &Order, scope: &Scope) -> Option<Moving> {
        let Order::Act(Action::Drag { from, to }) = order else {
            return None;
        };
        let app = match scope.mode {
            Mode::Background => self.app_behind(scope.app.as_ref(), Some(*from)).ok()?,
            Mode::Drive => self.desk.process(self.desk.clicked(*from)?.pid)?,
            _ => return None,
        };
        let mut around = self.desk.glance(app.pid).at(*from)?.outwards();
        around.find(|(_, facts)| facts.role == "AXRadioButton")?;
        let (window, _) = around.find(|(_, facts)| facts.role == "AXWindow")?;
        let tabs = areas_in(&window);
        let (name, area) = tabs.iter().find(|(_, area)| area.contains(*from))?;
        let place = place_of(name, &tabs, *to)?;
        // It stays where it is.
        (!area.contains(*to)).then(|| Moving {
            app,
            name: name.clone(),
            nth: place.nth,
            dropped: *to,
        })
    }

    /// Waits until it is there.
    pub(super) fn sees_it_move(&self, moving: &Moving, done: Done, ticket: &Ticket) -> Result<Done, Refusal> {
        let until = Instant::now() + MOVES_WITHIN;
        let mut not_yet = done.at;
        loop {
            let now = Instant::now();
            let window = shown_by(&self.desk.glance(moving.app.pid));
            let place = window.and_then(|window| place_of(&moving.name, &areas_in(&window), moving.dropped));
            if place
                .as_ref()
                .is_some_and(|place| place.is_nearest && place.nth != moving.nth)
            {
                return Ok(Done { at: not_yet, ..done });
            }
            if !ticket.rest(LOOK) {
                return Ok(done);
            }
            if now >= until {
                // In a window of its own, or under another name: only the picture
                // can tell.
                return match place {
                    Some(_) => Err(Refusal::new(NotDone::NotMoved).since(done.at)),
                    None => Ok(done),
                };
            }
            not_yet = now;
        }
    }
}

/// The tabs of a window by their names, and where each of them is. None at all
/// when its app does not tell in time.
fn areas_in(window: &Handle) -> Vec<(String, Rect)> {
    let until = Instant::now() + TELLS_WITHIN;
    let tabs = tabs_in(window, until).into_iter();
    let areas = tabs.filter_map(|tab| Some((plain(&tab.name), tab.button.facts()?.area?)));
    let areas = areas.collect();
    match Instant::now() < until {
        true => areas,
        false => Vec::new(),
    }
}

/// `None`: it is not there, or another one has the same name.
fn place_of(name: &str, tabs: &[(String, Rect)], dropped: Point) -> Option<Place> {
    let mut called_so = tabs.iter().filter(|(other, _)| other == name && !name.is_empty());
    let (_, area) = called_so.next().filter(|_| called_so.next().is_none())?;
    let begins = |area: &Rect| area.x + area.y;
    let far = |area: &Rect| area.center().distance(dropped);
    let others = || tabs.iter().map(|(_, other)| other).filter(|other| *other != area);
    Some(Place {
        nth: others().filter(|other| begins(other) < begins(area)).count(),
        is_nearest: others().all(|other| far(area) < far(other)),
    })
}
