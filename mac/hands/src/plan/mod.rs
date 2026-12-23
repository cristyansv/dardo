//! An action as events, one by one.

mod held;

use std::time::Duration;

use freefall_lines::Button;
use freefall_lines::keys::{Key, is_modifier};
use freefall_system::Point;
use objc2_core_foundation::CFString;

pub use self::held::Held;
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
    /// In points. `down` below 0 moves on, as a wheel says it.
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
    /// Nothing, until the app that is dragged in has taken what came so far.
    Taken,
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
/// one for a click. A scroll has the same steps, so that it is seen to move
/// and a page that loads on the way keeps up.
const GRAB: Duration = Duration::from_millis(50);

const STEP: Duration = Duration::from_millis(12);

const STEPS: u32 = 8;

/// How far a drag has gone after each of its first steps, in points. An app that
/// moves its tabs takes the one that the pointer is on when it first moves, not
/// the one that the button went down on: a step across a wide window is on the
/// next one already.
const LIFTS: [f64; 2] = [4.0, 12.0];

/// The most a text event carries, in UTF-16 units.
const CHUNK: usize = 20;

/// How long the keys rest before each text event. Of those that come faster the
/// Mac or the app drops some, and what was in them is missing. Measured with
/// Claude Code in iTerm2 on an M2: 1 ms loses most of a long text, 2 ms some of
/// it, 5 ms nothing. Twice that, for a slower Mac.
const PACE: Duration = Duration::from_millis(10);

/// With the button down. One single step would be no drag for many apps.
fn way(button: Button, from: Point, to: Point) -> impl Iterator<Item = Input> {
    let far = from.distance(to);
    let step = 1.0 / f64::from(STEPS);
    let lifts = LIFTS
        .map(|lift| lift / far)
        .into_iter()
        .filter(move |share| *share < step);
    let shares = lifts.chain((1..=STEPS).map(move |nth| f64::from(nth) * step));
    shares.flat_map(move |share| {
        [
            Input::Drag(button, from.toward(to, share)),
            Input::Rest(STEP),
            Input::Taken,
        ]
    })
}

/// `pointer`: where it is now.
pub fn plan(action: &Action, held: &Held, pointer: Point) -> Vec<Event> {
    let flags = held.flags();
    let event = |input| Event { input, flags };
    match action {
        Action::Move(to) => match held.button {
            Some((button, ..)) => way(button, pointer, *to).map(event).collect(),
            None => vec![event(Input::Move(*to))],
        },
        Action::Click { at, button, count } => {
            let (at, button) = (*at, *button);
            let presses =
                (1..=*count).flat_map(|count| [Input::Down { button, at, count }, Input::Up { button, at, count }]);
            [Input::Move(at)].into_iter().chain(presses).map(event).collect()
        }
        Action::Drag { from, to } => {
            let button = Button::Left;
            let (from, to) = (*from, *to);
            let grab = [
                Input::Move(from),
                Input::Down {
                    button,
                    at: from,
                    count: 1,
                },
                Input::Rest(GRAB),
                Input::Taken,
            ];
            let up = Input::Up {
                button,
                at: to,
                count: 1,
            };
            grab.into_iter()
                .chain(way(button, from, to))
                .chain([up])
                .map(event)
                .collect()
        }
        Action::Scroll { at, by, .. } => {
            let at = *at;
            let turns = turns(*by).flat_map(|(across, down)| [Input::Scroll { at, across, down }, Input::Rest(STEP)]);
            [Input::Move(at)].into_iter().chain(turns).map(event).collect()
        }
        Action::Type(text) => {
            // Before the first one too: another line may have typed just now.
            let texts = chunks(text).into_iter().map(Input::Text);
            texts.flat_map(|text| [Input::Rest(PACE), text]).map(event).collect()
        }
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

/// A wheel that turns fast first and then ever slower, in whole points and as
/// far as it was told.
fn turns((right, down): (f64, f64)) -> impl Iterator<Item = (i32, i32)> {
    let gone = |whole: f64, step: u32| {
        let left = 1.0 - f64::from(step) / f64::from(STEPS);
        (whole * (1.0 - left * left)).round() as i32
    };
    let turn = move |whole, step| gone(whole, step - 1) - gone(whole, step);
    let turns = (1..=STEPS).map(move |step| (turn(right, step), turn(down, step)));
    turns.filter(|turn| *turn != (0, 0))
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
    use crate::echo::apart;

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
        let grab = [Input::Move(HERE), down(HERE), Input::Rest(GRAB), Input::Taken];
        assert_eq!(inputs[..4], grab);
        assert_eq!(inputs[4], Input::Drag(Button::Left, Point::new(2.0, 3.0)));
        let end = [
            Input::Drag(Button::Left, THERE),
            Input::Rest(STEP),
            Input::Taken,
            up(THERE),
        ];
        assert_eq!(inputs[inputs.len() - 4..], end, "it has seen the end before it goes up");
        assert_eq!(inputs.len(), 4 + 3 * 8 + 1);
    }

    /// A tab, across a window with seven of them.
    #[test]
    fn a_drag_takes_along_what_the_button_went_down_on() {
        let (tab, last) = (Point::new(412.5, 75.0), Point::new(1800.0, 75.0));
        let drag = Action::Drag { from: tab, to: last };
        let places: Vec<f64> = inputs(&plan(&drag, &Held::default(), HERE))
            .iter()
            .filter_map(|input| match input {
                Input::Drag(_, at) => Some(at.x - tab.x),
                _ => None,
            })
            .collect();
        assert_eq!(places[..2], LIFTS, "slowly at first");
        assert_eq!(places.len(), LIFTS.len() + STEPS as usize);
        assert!(places.is_sorted(), "{places:?}");
        assert_eq!(places.last(), Some(&(last.x - tab.x)));
        // One that stays near is slow all the way.
        let near = Point::new(tab.x, tab.y + 60.0);
        assert_eq!(way(Button::Left, tab, near).count(), 3 * (1 + STEPS as usize));
        assert_eq!(way(Button::Left, tab, tab).count(), 3 * STEPS as usize);
    }

    #[test]
    fn a_scroll_goes_in_steps_and_as_far_as_it_was_told() {
        let turns = |by| {
            let (at, reach) = (HERE, None);
            let inputs = inputs(&plan(&Action::Scroll { at, by, reach }, &Held::default(), THERE));
            assert_eq!(inputs[0], Input::Move(HERE));
            let turn = |input: &Input| match input {
                Input::Scroll { at: HERE, across, down } => Some((*across, *down)),
                Input::Rest(STEP) => None,
                input => panic!("{input:?}"),
            };
            inputs[1..].iter().filter_map(turn).collect::<Vec<_>>()
        };
        let on = [-15, -13, -11, -9, -7, -5, -3, -1].map(|down| (0, down));
        assert_eq!(turns((0.0, 64.0)), on);
        assert_eq!(turns((-64.0, 0.0)), on.map(|(_, down)| (-down, 0)));
        for far in [-60_000.0, -812.5, -3.0, 1.0, 37.8, 405.0, 60_000.0] {
            let gone: i32 = turns((0.0, far)).iter().map(|(_, down)| down).sum();
            assert_eq!(gone, -far.round() as i32);
        }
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
        let drag = inputs(&plan(&Action::Move(THERE), &held, HERE));
        let steps: Vec<_> = way(Button::Left, HERE, THERE).collect();
        assert_eq!(drag, steps, "and not in one jump");
        assert_eq!(
            drag[..2],
            [Input::Drag(Button::Left, Point::new(2.0, 3.0)), Input::Rest(STEP)]
        );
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

    /// A prompt in a terminal lost whole parts of a text that came at once.
    #[test]
    fn a_long_text_goes_no_faster_than_an_app_takes_it() {
        let typed = |text: &str| plan(&Action::Type(text.into()), &Held::default(), HERE);
        let (rest, part) = (Input::Rest(PACE), Input::Text("a".repeat(20)));
        let end = |text: &str| Input::Text(text.into());
        let long = typed(&format!("{}b\n", "a".repeat(40)));
        let paced = [&rest, &part, &rest, &part, &rest].map(Input::clone);
        assert_eq!(inputs(&long), [&paced[..], &[end("b\n")]].concat());
        // In a terminal the break at the end is still a key of its own.
        let line = [end("b"), Input::KeyDown("return"), Input::KeyUp("return")];
        assert_eq!(inputs(&apart(&long)), [&paced[..], &line].concat());
        assert!(typed("").is_empty());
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
