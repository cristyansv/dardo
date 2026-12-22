//! What there is in a row besides words, and what happens when the user does
//! something with it.

use std::rc::Rc;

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
    /// Something goes on for as long as it is pressed.
    Hold {
        symbol: &'static str,
        is_held: bool,
        hold: Do<bool>,
    },
    Switch {
        is_on: bool,
        turn: Do<bool>,
    },
    Field {
        text: String,
        /// There while it is empty.
        hint: String,
        is_secret: bool,
        typed: Do<String>,
        /// Return.
        entered: Do<()>,
    },
    Choice {
        options: Vec<String>,
        /// `None`: none of them yet.
        chosen: Option<usize>,
        /// All of them are there to see, side by side.
        is_open: bool,
        choose: Do<usize>,
    },
    Slider {
        at: f64,
        from: f64,
        to: f64,
        /// So many places to stop at. 0: anywhere.
        stops: usize,
        slide: Do<f64>,
    },
    /// How much of it is done, from 0 to 1.
    Progress(f64),
    /// A bar of parts, each with its share of the whole width.
    Parts(Vec<(Paint, f64)>),
    /// Small words in more than one colour.
    Painted(Vec<(Paint, String)>),
    /// A long text to read, to scroll and to select from.
    Reading(String),
    /// The one picture there is.
    Dart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    /// Time that went to one of `freefall_app::STAGES`, by its place.
    Stage(usize),
    /// Time that a question to the user waited.
    Waited,
    Ink,
    Faint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Plain,
    /// The one thing to do on this page.
    Primary,
    /// Only words.
    Link,
    /// One of Apple's symbols, by its name, and no words.
    Symbol(&'static str),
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

pub fn link(title: impl Into<String>, press: impl Fn(&mut Own) + 'static) -> Control {
    button(title, press).looks(Look::Link)
}

pub fn symbol(name: &str, symbol: &'static str, press: impl Fn(&mut Own) + 'static) -> Control {
    button(name, press).looks(Look::Symbol(symbol))
}

pub fn hold(name: &str, symbol: &'static str, is_held: bool, hold: impl Fn(bool, &mut Own) + 'static) -> Control {
    let hold = Do::new(hold);
    unnamed(Kind::Hold { symbol, is_held, hold }).named(name)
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
        is_secret: false,
        typed: Do::new(typed),
        entered: Do::new(move |(), own| entered(own)),
    })
}

/// Nobody can read what is in it.
pub fn secret(
    text: &str,
    hint: impl Into<String>,
    typed: impl Fn(String, &mut Own) + 'static,
    entered: impl Fn(&mut Own) + 'static,
) -> Control {
    let mut field = field(text, hint, typed, entered);
    if let Kind::Field { is_secret, .. } = &mut field.kind {
        *is_secret = true;
    }
    field
}

/// One of a few, side by side.
pub fn segments<T: PartialEq + 'static>(
    options: Vec<(T, String)>,
    now: &T,
    choose: impl Fn(&T, &mut Own) + 'static,
) -> Control {
    pick(options, now, true, choose)
}

/// One of many, in a menu.
pub fn choice<T: PartialEq + 'static>(
    options: Vec<(T, String)>,
    now: &T,
    choose: impl Fn(&T, &mut Own) + 'static,
) -> Control {
    pick(options, now, false, choose)
}

fn pick<T: PartialEq + 'static>(
    options: Vec<(T, String)>,
    now: &T,
    is_open: bool,
    choose: impl Fn(&T, &mut Own) + 'static,
) -> Control {
    let (values, options): (Vec<T>, Vec<String>) = options.into_iter().unzip();
    unnamed(Kind::Choice {
        options,
        chosen: values.iter().position(|value| value == now),
        is_open,
        choose: Do::new(move |place: usize, own| {
            if let Some(value) = values.get(place) {
                choose(value, own);
            }
        }),
    })
}

pub fn slider(at: f64, from: f64, to: f64, stops: usize, slide: impl Fn(f64, &mut Own) + 'static) -> Control {
    let slide = Do::new(slide);
    unnamed(Kind::Slider {
        at,
        from,
        to,
        stops,
        slide,
    })
}

pub fn progress(share: f64) -> Control {
    unnamed(Kind::Progress(share))
}

pub fn parts(parts: Vec<(Paint, f64)>) -> Control {
    unnamed(Kind::Parts(parts))
}

pub fn painted(words: Vec<(Paint, String)>) -> Control {
    unnamed(Kind::Painted(words))
}

pub fn reading(text: impl Into<String>) -> Control {
    unnamed(Kind::Reading(text.into()))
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
