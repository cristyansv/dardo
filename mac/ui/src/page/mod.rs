//! What a window shows, as a value: rows of words and controls. Two pages are
//! equal when they look the same.

mod control;

use crate::own::Own;
pub use control::*;

/// From top to bottom.
#[derive(Clone, PartialEq, Default)]
pub struct Page(pub Vec<Row>);

impl Page {
    pub fn add(&mut self, row: Row) {
        self.0.push(row);
    }
}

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
    pub mark: Option<Mark>,
    pub words: String,
    pub style: Style,
    /// A sentence goes on in the next line. Anything else is cut.
    pub wraps: bool,
    /// Small, at the right, before the controls.
    pub note: String,
    /// The words can be clicked.
    pub press: Option<Do<()>>,
    pub controls: Vec<Control>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Gap {
    /// One of a list.
    None,
    #[default]
    Usual,
    /// Something else begins here.
    Wide,
}

/// All the sizes of text there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    Title,
    #[default]
    Body,
    Label,
}

/// What stands before the words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Dot(Tone),
    Done,
    Failed,
    /// One of several, of which the user picks one.
    Chosen(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// All is well.
    Good,
    /// It is at work.
    Busy,
    /// The user has to do something.
    Waits,
    Off,
}

pub fn title(words: impl Into<String>) -> Row {
    Row {
        style: Style::Title,
        wraps: true,
        ..line(words)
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

/// Small, for the name of a part and for what matters less.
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

impl Row {
    pub fn with(mut self, mut control: Control) -> Row {
        if control.name.is_empty() {
            control.name.clone_from(&self.words);
        }
        self.controls.push(control);
        self
    }

    pub fn with_all(self, controls: impl IntoIterator<Item = Control>) -> Row {
        controls.into_iter().fold(self, Row::with)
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

    pub fn opens(self, press: impl Fn(&mut Own) + 'static) -> Row {
        let press = Some(Do::new(move |(), own| press(own)));
        Row { press, ..self }
    }
}
