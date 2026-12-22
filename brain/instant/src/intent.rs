//! What a phrase asks for, as command lines.

use std::error::Error;
use std::fmt;

use freefall_kernel::Frame;
use freefall_lines::keys::{combo, is_media, is_screenshot};
use freefall_lines::links::{is_link, link_error};
use freefall_lines::{MAX_OPENED, Point, quote};
use freefall_text::text::{len, prefix};

use crate::Dictation;

/// The share of a frame that a page scrolls by. Some of the last one stays.
const PAGE: f64 = 0.85;
const SHORTEST_PAGE: f64 = 120.0;
const MAX_TITLE: usize = 80;
const MAX_MESSAGE: usize = 300;

#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    /// An app or a folder by its name, a web page or a mail draft.
    Open(String),
    /// Word for word.
    Type(Dictation),
    /// Keys pressed together, such as `cmd+shift+t`.
    Press(String),
    /// In pixels of the frame.
    Scroll {
        dx: i64,
        dy: i64,
    },
    /// Down by so many pages, or up when it is negative.
    ScrollPages(f64),
    Click,
    DoubleClick,
    RightClick,
}

impl Intent {
    /// Whether it may turn out that nobody has an app or a folder of that
    /// name. Then nothing happened, and the words are for the model after all.
    pub fn may_miss(&self) -> bool {
        matches!(self, Intent::Open(name) if !is_link(name))
    }

    /// Whether it does no harm when the user had not finished: "next song" was
    /// the start of "next song by Rosalía".
    pub fn is_harmless(&self) -> bool {
        match self {
            Intent::Open(_) | Intent::Scroll { .. } | Intent::ScrollPages(_) => true,
            Intent::Press(keys) => {
                combo(keys, false).is_some_and(|keys| keys.iter().all(|key| is_media(key)) || is_screenshot(&keys))
            }
            Intent::Type(_) | Intent::Click | Intent::DoubleClick | Intent::RightClick => false,
        }
    }

    /// The lines that do it on this frame. `pointer`: the pixel of the frame
    /// that the user points at, when it is known. A click needs it. Without
    /// it, a scroll lands in the middle.
    pub fn lines(&self, frame: &Frame, pointer: Option<Point>) -> Result<Vec<String>, InstantError> {
        let (width, height) = (i64::from(frame.width), i64::from(frame.height));
        let pointer = pointer.filter(|(x, y)| (0..width).contains(x) && (0..height).contains(y));
        let scroll = |dx: i64, dy: i64| {
            let (x, y) = pointer.unwrap_or((width / 2, height / 2));
            format!("scroll {x} {y} {dx} {dy}")
        };
        let at_pointer = || match pointer {
            Some((x, y)) => Ok(format!("{x} {y}")),
            None => Err(InstantError::NoPointer),
        };
        let line = match self {
            Intent::Open(name) => match link_error(name) {
                Some(why) => return Err(InstantError::Address(why)),
                None if len(name) > MAX_OPENED => return Err(InstantError::LongAddress),
                None => format!("open {}", quote(name)),
            },
            Intent::Type(dictation) => {
                let line = format!("type {}", quote(&dictation.text));
                let sends = dictation.is_sent.then(|| "press return".into());
                return Ok([Some(line), sends].into_iter().flatten().collect());
            }
            Intent::Press(keys) => format!("press {keys}"),
            Intent::Scroll { dx, dy } => scroll(*dx, *dy),
            Intent::ScrollPages(pages) => {
                let size = (pages.abs() * f64::from(frame.height) * PAGE).round_ties_even();
                scroll(0, size.max(SHORTEST_PAGE).copysign(*pages) as i64)
            }
            Intent::Click => format!("click {}", at_pointer()?),
            Intent::DoubleClick => format!("double {}", at_pointer()?),
            Intent::RightClick => format!("click {} right", at_pointer()?),
        };
        Ok(vec![line])
    }
}

/// Why it cannot run here, in words for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstantError {
    /// `open` does not take this address.
    Address(&'static str),
    LongAddress,
    NoPointer,
}

impl fmt::Display for InstantError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InstantError::Address(why) => f.write_str(why),
            InstantError::LongAddress => write!(f, "open address exceeds {MAX_OPENED} characters"),
            InstantError::NoPointer => f.write_str(
                "Point at what to click, then hold the talk keys and say “click”: the pointer is not over the screen \
                 Freefall sees.",
            ),
        }
    }
}

impl Error for InstantError {}

/// What the user reads when the line of `title` did not run. `why`: what the
/// app or the safety gate answered, often a code.
pub fn did_not_run(title: &str, why: &str) -> String {
    let why = match why.split(':').next().unwrap_or_default() {
        "open_scheme_refused" => "only HTTP, HTTPS and mailto drafts are supported",
        "open_invalid_url" => "check the link or mail address",
        "open_not_found" => "no app or folder by that name",
        "off_target_app" => "this session only acts in its target app",
        "stale_target" => "the screen changed; try again",
        "mode_unavailable" => "that mode is not available",
        "guide_mode" => "Guide mode never acts; switch to Background or Drive to run it",
        _ => why,
    };
    let message = format!("“{}” did not run: {why}", prefix(title, MAX_TITLE));
    prefix(&message, MAX_MESSAGE).to_owned()
}
