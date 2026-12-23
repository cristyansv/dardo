//! What there is in a row besides words, and what happens when the user does
//! something with it.

use std::ops::RangeInclusive;
use std::rc::Rc;

use freefall_app::Cap;

use crate::own::Own;

#[derive(Clone, PartialEq)]
pub struct Control {
    /// What VoiceOver calls it.
    pub name: String,
    pub kind: Kind,
}

#[derive(Clone, PartialEq)]
pub enum Kind {
    Button {
        title: String,
        look: Look,
        press: Do<()>,
    },
    /// Without words before it, it says its own name.
    Switch {
        is_on: bool,
        turn: Do<bool>,
    },
    Field {
        text: String,
        /// There while it is empty.
        hint: String,
        typed: Do<String>,
        /// Return.
        entered: Do<()>,
    },
    Choice {
        options: Vec<Item>,
        /// `None`: none of them yet.
        chosen: Option<usize>,
        choose: Do<usize>,
    },
    /// One less or one more at a time.
    Seconds {
        seconds: Seconds,
        set: Do<u8>,
    },
    /// How long something took, as shares of the longest: the agent itself,
    /// and then the user it waited for.
    Time([f64; 2]),
    /// The dart where the user meets it.
    Dart,
}

/// One of a choice.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Item {
    pub words: String,
    /// One sees them in place of the words, and hears the words.
    pub keys: Option<Keys>,
}

/// Keys to press, as they are on the keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Keys {
    Twice {
        cap: Cap,
        /// It goes out from the key two times, unless the key does not work:
        /// then a line under the row says so, and would touch the light.
        has_light: bool,
    },
    Together(Vec<Cap>),
}

/// How many there are now, and how few and how many there can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seconds {
    pub least: u8,
    pub now: u8,
    pub most: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Light {
    Usual,
    /// Something goes on.
    Bright,
    /// The user has to do something.
    Waits,
    /// There is no internet.
    Offline,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Plain,
    /// The one thing to do on this page.
    Primary,
}

impl Seconds {
    /// So many more, or less. `None`: it goes no further.
    pub fn step(self, by: i8) -> Option<Seconds> {
        let now = self.now.checked_add_signed(by)?;
        (self.least..=self.most)
            .contains(&now)
            .then_some(Seconds { now, ..self })
    }

    /// As one sees them.
    pub fn short(self) -> String {
        format!("{} s", self.now)
    }

    /// As one hears them.
    pub fn spoken(self) -> String {
        match self.now {
            1 => "1 second".to_owned(),
            now => format!("{now} seconds"),
        }
    }
}

impl From<String> for Item {
    fn from(words: String) -> Item {
        Item { words, keys: None }
    }
}

impl Control {
    pub fn looks(mut self, new: Look) -> Control {
        if let Kind::Button { look, .. } = &mut self.kind {
            *look = new;
        }
        self
    }

    /// When its title says too little without what stands around it.
    pub fn named(self, name: impl Into<String>) -> Control {
        Control {
            name: name.into(),
            ..self
        }
    }
}

pub fn button(title: impl Into<String>, press: impl Fn(&mut Own) + 'static) -> Control {
    let title = title.into();
    Control {
        name: title.clone(),
        kind: Kind::Button {
            title,
            look: Look::Plain,
            press: Do::new(move |(), own| press(own)),
        },
    }
}

pub fn primary(title: impl Into<String>, press: impl Fn(&mut Own) + 'static) -> Control {
    button(title, press).looks(Look::Primary)
}

pub fn switch(is_on: bool, turn: impl Fn(bool, &mut Own) + 'static) -> Control {
    let turn = Do::new(turn);
    unnamed(Kind::Switch { is_on, turn })
}

pub fn field(
    text: &str,
    hint: impl Into<String>,
    typed: impl Fn(String, &mut Own) + 'static,
    entered: impl Fn(&mut Own) + 'static,
) -> Control {
    unnamed(Kind::Field {
        text: text.into(),
        hint: hint.into(),
        typed: Do::new(typed),
        entered: Do::new(move |(), own| entered(own)),
    })
}

/// One of many, in a menu.
pub fn choice<T: PartialEq + 'static>(
    options: Vec<(T, impl Into<Item>)>,
    now: &T,
    choose: impl Fn(&T, &mut Own) + 'static,
) -> Control {
    let (values, options): (Vec<T>, Vec<_>) = options.into_iter().unzip();
    unnamed(Kind::Choice {
        options: options.into_iter().map(Into::into).collect(),
        chosen: values.iter().position(|value| value == now),
        choose: Do::new(move |place: usize, own| {
            if let Some(value) = values.get(place) {
                choose(value, own);
            }
        }),
    })
}

/// `ends`: how few and how many there can be.
pub fn seconds(now: u8, ends: RangeInclusive<u8>, set: impl Fn(u8, &mut Own) + 'static) -> Control {
    let (least, most) = ends.into_inner();
    let (seconds, set) = (Seconds { least, now, most }, Do::new(set));
    unnamed(Kind::Seconds { seconds, set })
}

pub fn time(shares: [f64; 2]) -> Control {
    unnamed(Kind::Time(shares))
}

pub fn dart() -> Control {
    unnamed(Kind::Dart)
}

fn unnamed(kind: Kind) -> Control {
    Control {
        name: String::new(),
        kind,
    }
}

/// What happens when the user does something with a control. `T` is what they
/// gave it: nothing to a button, a text to a field.
pub struct Do<T>(Rc<Deed<T>>);

type Deed<T> = dyn Fn(T, &mut Own);

impl<T> Do<T> {
    pub fn new(what: impl Fn(T, &mut Own) + 'static) -> Do<T> {
        Do(Rc::new(what))
    }

    pub fn run(&self, given: T, own: &mut Own) {
        self.0(given, own);
    }
}

impl<T> Clone for Do<T> {
    fn clone(&self) -> Do<T> {
        Do(self.0.clone())
    }
}

/// Nobody sees the difference.
impl<T> PartialEq for Do<T> {
    fn eq(&self, _: &Do<T>) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_go_as_far_as_they_can_and_say_how_many_they_are() {
        let three = Seconds {
            least: 1,
            now: 3,
            most: 4,
        };
        let way = |by: i8| {
            let steps = std::iter::successors(Some(three), move |seconds| seconds.step(by));
            steps
                .map(|seconds| (seconds.short(), seconds.spoken()))
                .collect::<Vec<_>>()
        };
        let said = |short: &str, spoken: &str| (short.to_owned(), spoken.to_owned());
        assert_eq!(way(1), [said("3 s", "3 seconds"), said("4 s", "4 seconds")]);
        assert_eq!(way(-1)[1..], [said("2 s", "2 seconds"), said("1 s", "1 second")]);
    }
}
