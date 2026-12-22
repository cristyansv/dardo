//! An action as events, one by one, and what they leave held down.

use std::time::Duration;

use freefall_lines::Button;
use freefall_lines::keys::{Key, is_modifier};
use freefall_system::Point;
use objc2_core_foundation::CFString;

use crate::keys::flags_of;
use crate::order::Action;

/// Where events go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum To {
    /// To the Mac, as from its own mouse and keyboard: the pointer moves.
    System,
    /// To one process. The pointer stays.
    Process(i32),
    /// Nobody gets them.
    Nowhere,
}

/// Where the events of one action go. The keys can go to one app while the
/// mouse is the Mac's: a panel over the app takes the keys of the Mac.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Route {
    pub mouse: To,
    pub keys: To,
}

impl Route {
    pub fn all(to: To) -> Route {
        Route { mouse: to, keys: to }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Move(Point),
    /// A move with the button down.
    Drag(Button, Point),
    /// `count` 2 is the second of a double click.
    Down {
        button: Button,
        at: Point,
        count: u8,
    },
    Up {
        button: Button,
        at: Point,
        count: u8,
    },
    Scroll {
        at: Point,
        across: i32,
        down: i32,
    },
    KeyDown(Key),
    KeyUp(Key),
    /// Characters, whatever the keys that type them.
    Text(String),
    /// Nothing, for that long.
    Rest(Duration),
}

impl Input {
    /// It writes, or runs a shortcut.
    pub fn is_typed(&self) -> bool {
        matches!(self, Input::KeyDown(_) | Input::Text(_))
    }

    fn place(&self) -> Option<Point> {
        match self {
            Input::Move(at) | Input::Drag(_, at) => Some(*at),
            Input::Down { at, .. } | Input::Up { at, .. } | Input::Scroll { at, .. } => Some(*at),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub input: Input,
    /// The modifier keys that are down (`CGEventFlags`).
    pub flags: u64,
}

/// How long a drag rests at its start and at each step: apps take a faster
/// one for a click.
const GRAB: Duration = Duration::from_millis(50);
const STEP: Duration = Duration::from_millis(12);
const STEPS: u32 = 8;

/// The most a text event carries, in UTF-16 units.
const CHUNK: usize = 20;

/// What is down now, and where it went down: it goes up there too.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Held {
    /// In the order they went down.
    keys: Vec<(Key, To)>,
    button: Option<(Button, Point, To)>,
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

    fn flags(&self) -> u64 {
        flags_of(self.keys())
    }

    /// Everything goes up, the last key first. The button goes up at `at`.
    fn release(&self, at: Option<Point>) -> Vec<Event> {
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

/// `pointer`: where it is now.
pub fn plan(action: &Action, held: &Held, pointer: Point) -> Vec<Event> {
    let flags = held.flags();
    let event = |input| Event { input, flags };
    match action {
        Action::Move(to) => vec![event(match held.button {
            Some((button, ..)) => Input::Drag(button, *to),
            None => Input::Move(*to),
        })],
        Action::Click { at, button, count } => {
            let (at, button) = (*at, *button);
            let presses =
                (1..=*count).flat_map(|count| [Input::Down { button, at, count }, Input::Up { button, at, count }]);
            [Input::Move(at)].into_iter().chain(presses).map(event).collect()
        }
        Action::Drag { from, to } => {
            let button = Button::Left;
            let (from, to) = (*from, *to);
            let steps = (1..=STEPS).flat_map(|step| {
                let at = from.toward(to, f64::from(step) / f64::from(STEPS));
                [Input::Drag(button, at), Input::Rest(STEP)]
            });
            let grab = [
                Input::Move(from),
                Input::Down {
                    button,
                    at: from,
                    count: 1,
                },
                Input::Rest(GRAB),
            ];
            let up = Input::Up {
                button,
                at: to,
                count: 1,
            };
            grab.into_iter().chain(steps).chain([up]).map(event).collect()
        }
        Action::Scroll { at, across, down } => {
            let (at, across, down) = (*at, *across, *down);
            vec![event(Input::Move(at)), event(Input::Scroll { at, across, down })]
        }
        Action::Type(text) => chunks(text).into_iter().map(Input::Text).map(event).collect(),
        Action::Press(keys) => press(keys, flags),
        Action::HoldMouse(_) if held.button.is_some() => vec![],
        Action::HoldMouse(button) => vec![event(Input::Down {
            button: *button,
            at: pointer,
            count: 1,
        })],
        Action::ReleaseMouse => match held.button {
            Some((button, ..)) => vec![event(Input::Up {
                button,
                at: pointer,
                count: 1,
            })],
            None => vec![],
        },
        Action::Hold(key) if held.keys().any(|held| held == *key) => vec![],
        Action::Hold(key) => vec![Event {
            input: Input::KeyDown(key),
            flags: flags | flags_of([*key]),
        }],
        Action::Release(key) if held.keys().all(|held| held != *key) => vec![],
        Action::Release(key) => vec![Event {
            input: Input::KeyUp(key),
            flags: flags_of(held.keys().filter(|held| held != key)),
        }],
        Action::ReleaseAll => held.release(Some(pointer)),
    }
}

/// The modifiers go down one by one, then the other keys down and up, then
/// the modifiers up. `held`: the modifiers that earlier lines hold.
fn press(keys: &[Key], held: u64) -> Vec<Event> {
    let (modifiers, others): (Vec<Key>, Vec<Key>) = keys.iter().partition(|key| is_modifier(key));
    let mut flags = held;
    let mut events = Vec::new();
    for key in &modifiers {
        flags |= flags_of([*key]);
        events.push(Event {
            input: Input::KeyDown(key),
            flags,
        });
    }
    for key in others {
        for input in [Input::KeyDown(key), Input::KeyUp(key)] {
            events.push(Event { input, flags });
        }
    }
    for key in modifiers.iter().rev() {
        flags &= !flags_of([*key]) | held;
        events.push(Event {
            input: Input::KeyUp(key),
            flags,
        });
    }
    events
}

/// As much as one event carries in each, and no character cut in two.
fn chunks(text: &str) -> Vec<String> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let whole = CFString::from_str(text);
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < units.len() {
        let most = start + CHUNK;
        let end = if most >= units.len() {
            units.len()
        } else {
            // SAFETY: `most` is inside of the string.
            let character = unsafe { whole.range_of_composed_characters_at_index(most as isize) };
            match character.location as usize {
                before if before > start => before,
                _ => (character.location + character.length) as usize,
            }
        };
        chunks.push(String::from_utf16_lossy(&units[start..end]));
        start = end;
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIFT: u64 = 0x2_0000;
    const CMD: u64 = 0x10_0000;
    const HERE: Point = Point::new(1.0, 1.0);
    const THERE: Point = Point::new(9.0, 17.0);

    fn inputs(events: &[Event]) -> Vec<Input> {
        events.iter().map(|event| event.input.clone()).collect()
    }

    fn after(actions: &[Action]) -> Held {
        let mut held = Held::default();
        for action in actions {
            let pointer = held.pointer().unwrap_or_default();
            for event in plan(action, &held.clone(), pointer) {
                held.note(&event.input, To::System);
            }
        }
        held
    }

    fn down(at: Point) -> Input {
        Input::Down {
            button: Button::Left,
            at,
            count: 1,
        }
    }

    fn up(at: Point) -> Input {
        Input::Up {
            button: Button::Left,
            at,
            count: 1,
        }
    }

    #[test]
    fn a_double_click_is_two_and_the_second_says_so() {
        let click = Action::Click {
            at: HERE,
            button: Button::Right,
            count: 2,
        };
        let inputs = inputs(&plan(&click, &Held::default(), THERE));
        assert_eq!(inputs.len(), 5);
        assert_eq!(inputs[0], Input::Move(HERE));
        let button = Button::Right;
        assert_eq!(
            inputs[2],
            Input::Up {
                button,
                at: HERE,
                count: 1
            }
        );
        assert_eq!(
            inputs[3],
            Input::Down {
                button,
                at: HERE,
                count: 2
            }
        );
    }

    #[test]
    fn a_drag_goes_in_steps_and_ends_where_it_was_told() {
        let drag = Action::Drag { from: HERE, to: THERE };
        let inputs = inputs(&plan(&drag, &Held::default(), HERE));
        assert_eq!(inputs[..3], [Input::Move(HERE), down(HERE), Input::Rest(GRAB)]);
        assert_eq!(inputs[3], Input::Drag(Button::Left, Point::new(2.0, 3.0)));
        assert_eq!(
            inputs[inputs.len() - 3..],
            [Input::Drag(Button::Left, THERE), Input::Rest(STEP), up(THERE)]
        );
        assert_eq!(inputs.len(), 3 + 2 * 8 + 1);
    }

    #[test]
    fn modifiers_go_around_the_key() {
        let events = plan(&Action::Press(vec!["cmd", "t", "shift"]), &Held::default(), HERE);
        let expected = [
            (Input::KeyDown("cmd"), CMD),
            (Input::KeyDown("shift"), CMD | SHIFT),
            (Input::KeyDown("t"), CMD | SHIFT),
            (Input::KeyUp("t"), CMD | SHIFT),
            (Input::KeyUp("shift"), CMD),
            (Input::KeyUp("cmd"), 0),
        ];
        assert_eq!(events, expected.map(|(input, flags)| Event { input, flags }));
    }

    #[test]
    fn a_held_modifier_stays_down_through_other_lines() {
        let held = after(&[Action::Hold("shift")]);
        let click = Action::Click {
            at: HERE,
            button: Button::Left,
            count: 1,
        };
        assert!(plan(&click, &held, HERE).iter().all(|event| event.flags == SHIFT));
        let events = plan(&Action::Press(vec!["rightshift", "a"]), &held, HERE);
        assert_eq!(events.last().unwrap().flags, SHIFT, "the held one is still down");
        assert!(plan(&Action::Hold("shift"), &held, HERE).is_empty());
        assert!(plan(&Action::Release("cmd"), &held, HERE).is_empty());
        let up = plan(&Action::Release("shift"), &held, HERE);
        assert_eq!((&up[0].input, up[0].flags), (&Input::KeyUp("shift"), 0));
    }

    #[test]
    fn a_held_button_drags_and_goes_up_where_the_pointer_is() {
        let held = after(&[Action::Move(HERE), Action::HoldMouse(Button::Left)]);
        assert_eq!(held.names(), ["mouse_left"]);
        assert!(plan(&Action::HoldMouse(Button::Left), &held, HERE).is_empty());
        let drag = plan(&Action::Move(THERE), &held, HERE);
        assert_eq!(inputs(&drag), [Input::Drag(Button::Left, THERE)]);
        assert_eq!(inputs(&plan(&Action::ReleaseMouse, &held, THERE)), [up(THERE)]);
        assert!(plan(&Action::ReleaseMouse, &Held::default(), HERE).is_empty());
    }

    #[test]
    fn a_release_of_all_ends_a_drag_where_it_is() {
        let held = after(&[Action::Hold("cmd"), Action::Hold("a"), Action::HoldMouse(Button::Left)]);
        assert_eq!(held.names(), ["cmd", "a", "mouse_left"]);
        let events = plan(&Action::ReleaseAll, &held, THERE);
        let expected = [(up(THERE), CMD), (Input::KeyUp("a"), CMD), (Input::KeyUp("cmd"), 0)];
        assert_eq!(events, expected.map(|(input, flags)| Event { input, flags }));
    }

    #[test]
    fn a_stop_lets_go_where_the_button_went_down() {
        let held = after(&[
            Action::Move(HERE),
            Action::HoldMouse(Button::Left),
            Action::Move(THERE),
            Action::Hold("shift"),
        ]);
        let expected = [Input::Drag(Button::Left, HERE), up(HERE), Input::KeyUp("shift")];
        assert_eq!(inputs(&held.let_go()), expected);
        assert!(Held::default().let_go().is_empty());
    }

    #[test]
    fn what_is_down_goes_up_where_it_went_down() {
        let app = Route::all(To::Process(42));
        let mac = Route::all(To::System);
        let mut held = Held::default();
        held.note(&Input::KeyDown("shift"), To::Process(42));
        assert_eq!(held.way(&Input::KeyUp("shift"), mac), To::Process(42));
        assert_eq!(held.way(&Input::KeyDown("a"), mac), To::System);
        assert!(held.is_elsewhere(mac) && !held.is_elsewhere(app));
        let only_keys = Route {
            mouse: To::System,
            ..app
        };
        assert!(!held.is_elsewhere(only_keys));
        held.note(&down(HERE), To::System);
        assert!(held.is_elsewhere(app) && !held.is_elsewhere(only_keys));
        assert_eq!(held.way(&up(THERE), app), To::System);
        assert_eq!(held.way(&Input::Drag(Button::Left, THERE), app), To::System);
        assert_eq!(held.way(&Input::Move(THERE), app), To::Process(42));
        held.note(&up(THERE), To::System);
        held.note(&Input::KeyUp("shift"), To::Process(42));
        assert!(held.is_empty() && !held.is_elsewhere(mac));
    }

    #[test]
    fn a_long_text_goes_in_parts_and_no_character_is_cut() {
        let typed = |text: &str| {
            let chunks = chunks(text);
            assert_eq!(chunks.concat(), text);
            chunks
        };
        assert!(typed("").is_empty());
        assert_eq!(typed(&"a".repeat(20)).len(), 1);
        assert_eq!(typed(&"a".repeat(41)), ["a".repeat(20), "a".repeat(20), "a".into()]);
        // Four people joined in one character, eleven units long.
        let family = "👨\u{200d}👩\u{200d}👧\u{200d}👦";
        assert_eq!(
            typed(&format!("{}{family}!", "a".repeat(15))),
            ["a".repeat(15), format!("{family}!")]
        );
        let accented = "e\u{301}";
        assert_eq!(
            typed(&format!("{}{accented}", "a".repeat(19))),
            ["a".repeat(19), accented.into()]
        );
        let endless = format!("e{}", "\u{301}".repeat(30));
        assert_eq!(
            typed(&format!("{endless}a")),
            [endless, "a".into()],
            "longer than an event all the same"
        );
    }
}
