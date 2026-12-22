//! What a window shows, as a value: rows of words and controls. Two pages are
//! equal when they look the same.

mod control;

use crate::own::Own;
pub use control::*;

/// From top to bottom.
#[derive(Clone, PartialEq, Default)]
pub struct Page(pub Vec<Row>);

impl<const N: usize> From<[Row; N]> for Page {
    fn from(rows: [Row; N]) -> Page {
        Page(rows.into())
    }
}

/// Words at the left and controls at the right edge. Without words, the first
/// control takes the whole line.
#[derive(Clone, PartialEq, Default)]
pub struct Row {
    /// The room above it.
    pub gap: Gap,
    pub ground: Ground,
    pub mark: Option<Mark>,
    pub words: String,
    pub style: Style,
    /// A sentence goes on in the next line. Anything else is cut.
    pub wraps: bool,
    /// Small, at the right, before the controls. On the window itself it goes
    /// on after the words.
    pub note: String,
    /// Small, under the name of what the row turns on: an example of it.
    pub about: String,
    /// More of it, for whoever rests the pointer on the row.
    pub tip: String,
    /// The words can be clicked.
    pub press: Option<Do<()>>,
    pub controls: Vec<Control>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Gap {
    /// One of a list, or about the row above it.
    None,
    #[default]
    Usual,
    /// Something else begins here.
    Wide,
}

/// What a row lies on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ground {
    /// On one plate with those around it, up to where something else begins.
    #[default]
    Plate,
    /// On the window itself.
    Window,
}

/// All the sizes of text there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    Title,
    #[default]
    Body,
    Label,
}

/// What a row says without words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Runs,
    Done,
    Failed,
    /// Before the words: the dart, in the light of what they say.
    Dart(Light),
}

pub fn title(words: impl Into<String>) -> Row {
    Row {
        style: Style::Title,
        wraps: true,
        ..line(words).loose()
    }
}

pub fn line(words: impl Into<String>) -> Row {
    Row {
        words: words.into(),
        ..Row::default()
    }
}

/// It has the line for itself: nothing else tells how wide it can be.
pub fn sentence(words: impl Into<String>) -> Row {
    line(words).wrapped()
}

/// One of a list, close to the one above it.
pub fn entry(words: impl Into<String>) -> Row {
    line(words).close()
}

/// Small, for what matters less.
pub fn label(words: impl Into<String>) -> Row {
    Row {
        style: Style::Label,
        ..line(words)
    }
}

/// Controls with no words before them.
pub fn bare(control: Control) -> Row {
    line("").with(control)
}

/// All of the row turns something on, and off again.
pub fn turns(name: &str, is_on: bool, turn: impl Fn(bool, &mut Own) + 'static) -> Row {
    bare(switch(is_on, turn).named(name))
}

impl Row {
    pub fn with(mut self, mut control: Control) -> Row {
        if control.name.is_empty() {
            control.name.clone_from(&self.words);
        }
        self.controls.push(control);
        self
    }

    pub fn wrapped(self) -> Row {
        Row { wraps: true, ..self }
    }

    pub fn apart(self) -> Row {
        let gap = Gap::Wide;
        Row { gap, ..self }
    }

    pub fn close(self) -> Row {
        let gap = Gap::None;
        Row { gap, ..self }
    }

    /// On no plate.
    pub fn loose(self) -> Row {
        let ground = Ground::Window;
        Row { ground, ..self }
    }

    pub fn marked(self, mark: Mark) -> Row {
        Row {
            mark: Some(mark),
            ..self
        }
    }

    pub fn noted(self, note: impl Into<String>) -> Row {
        let note = note.into();
        Row { note, ..self }
    }

    pub fn explained(self, about: &str) -> Row {
        let about = about.into();
        Row { about, ..self }
    }

    pub fn hinted(self, tip: impl Into<String>) -> Row {
        let tip = tip.into();
        Row { tip, ..self }
    }

    pub fn opens(self, press: impl Fn(&mut Own) + 'static) -> Row {
        let press = Some(Do::new(move |(), own| press(own)));
        Row { press, ..self }
    }
}
