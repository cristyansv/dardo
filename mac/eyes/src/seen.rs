//! What to look at, and what whoever looks is told.

use std::path::PathBuf;
use std::time::Instant;

use freefall_system::{App, Mapping, Process};

use crate::hold::Hold;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sight {
    /// A whole display: this one, or the main one.
    Screen(Option<u32>),
    /// Only the windows of an app: its name, bundle id or process id.
    App(String),
}

#[derive(Debug, Clone)]
pub struct Options {
    /// At most so many pictures a second.
    pub pace: u32,
    /// Pixels of the longer side of a picture, at most.
    pub longest: u32,
    /// Of the JPEG: 1 to 100, as libjpeg counts.
    pub quality: u8,
    /// Where what is switched on in other apps is noted down until it is
    /// switched off again, for [`undo_a_crash`](crate::undo_a_crash).
    pub note: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            pace: 4,
            longest: 1280,
            // What Apple's encoder makes of 0.7, which the pictures had
            // before: the size and the detail are the same.
            quality: 91,
            note: None,
        }
    }
}

pub enum Seen {
    /// The process whose windows the pictures show from now on.
    Bound(App, Process),
    Shot(Shot),
    /// No picture leaves until the next `Shot`.
    Held {
        why: Hold,
        since: Instant,
    },
    /// It ended. `again`: trying once more may work.
    Lost {
        why: String,
        again: bool,
    },
}

pub struct Shot {
    pub jpeg: Vec<u8>,
    /// Where its pixels are on the screens.
    pub mapping: Mapping,
    /// Pixels to a point of that display.
    pub scale: f64,
    /// It shows only a part of the display.
    pub cropped: bool,
    /// How many windows of the app are in it. `None`: it shows a display.
    pub windows: Option<u32>,
    /// `x, y, w, h` in its pixels. `None`: it is the last one once more.
    pub changed: Option<[i64; 4]>,
    /// When its pixels were on the screen.
    pub captured: Instant,
}
