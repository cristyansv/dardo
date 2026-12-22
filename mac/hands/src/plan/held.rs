//! What is down, and how it goes up again.

use freefall_lines::Button;
use freefall_lines::keys::Key;
use freefall_system::Point;

use super::{Event, Input, Route, To};
use crate::keys::flags_of;

/// What is down now, and where it went down: it goes up there too.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Held {
    /// In the order they went down.
    keys: Vec<(Key, To)>,
    pub(super) button: Option<(Button, Point, To)>,
    /// Where the last event left the pointer.
    pointer: Option<Point>,
}

impl Held {
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.button.is_none()
    }

    pub fn keys(&self) -> impl Iterator<Item = Key> {
        self.keys.iter().map(|(key, _)| *key)
    }

    pub fn pointer(&self) -> Option<Point> {
        self.pointer
    }

    /// Where the button went down, and for whom.
    pub fn pressed(&self) -> Option<(Point, To)> {
        self.button.map(|(_, at, to)| (at, to))
    }

    /// As the brain is told of it.
    pub fn names(&self) -> Vec<String> {
        let button = self.button.map(|(button, ..)| match button {
            Button::Left => "mouse_left",
            Button::Right => "mouse_right",
            Button::Middle => "mouse_middle",
        });
        self.keys().chain(button).map(String::from).collect()
    }

    /// Something went down where this route does not go.
    pub fn is_elsewhere(&self, route: Route) -> bool {
        let of_button = self.button.map(|(_, _, held)| held);
        self.keys.iter().any(|(_, held)| *held != route.keys) || of_button.is_some_and(|held| held != route.mouse)
    }

    /// What is down goes up where it went down, whatever the route.
    pub fn way(&self, input: &Input, route: Route) -> To {
        let of_key = |key| self.keys.iter().find(|(held, _)| held == key).map(|(_, to)| *to);
        match input {
            Input::KeyUp(key) => of_key(key).unwrap_or(route.keys),
            Input::KeyDown(_) | Input::Text(_) => route.keys,
            Input::Up { .. } | Input::Drag(..) => self.button.map_or(route.mouse, |(_, _, to)| to),
            _ => route.mouse,
        }
    }

    /// The event went out.
    pub fn note(&mut self, input: &Input, to: To) {
        match input {
            Input::KeyDown(key) if self.keys().all(|held| held != *key) => self.keys.push((key, to)),
            Input::KeyUp(key) => self.keys.retain(|(held, _)| held != key),
            Input::Down { button, at, .. } => self.button = Some((*button, *at, to)),
            Input::Up { .. } => self.button = None,
            _ => {}
        }
        self.pointer = input.place().or(self.pointer);
    }

    pub(super) fn flags(&self) -> u64 {
        flags_of(self.keys())
    }

    /// Everything goes up, the last key first. The button goes up at `at`.
    pub(super) fn release(&self, at: Option<Point>) -> Vec<Event> {
        let mut events = Vec::new();
        let mut keys: Vec<Key> = self.keys().collect();
        if let (Some((button, ..)), Some(at)) = (self.button, at) {
            events.push(Event {
                input: Input::Up { button, at, count: 1 },
                flags: self.flags(),
            });
        }
        while let Some(key) = keys.pop() {
            events.push(Event {
                input: Input::KeyUp(key),
                flags: flags_of(keys.iter().copied()),
            });
        }
        events
    }

    /// As after a stop: a button fires where it goes up, so it goes back to
    /// where it went down first.
    pub fn let_go(&self) -> Vec<Event> {
        let down = self.button.map(|(button, at, _)| (button, at));
        let back = down.map(|(button, at)| Event {
            input: Input::Drag(button, at),
            flags: self.flags(),
        });
        let mut events: Vec<_> = back.into_iter().collect();
        events.extend(self.release(down.map(|(_, at)| at)));
        events
    }
}
