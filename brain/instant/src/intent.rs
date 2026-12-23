//! What a phrase asks for, as command lines.

use std::error::Error;
use std::fmt;

use freefall_kernel::Frame;
use freefall_lines::keys::{combo, is_media, is_screenshot};
use freefall_lines::links::link_error;
use freefall_lines::{MAX_OPENED, Point, Reach, Tab, Verb, quote};
use freefall_text::text::len;

use crate::Dictation;
use crate::not_done::in_words;

#[derive(Debug, Clone, PartialEq)]
pub enum Intent {
    /// An app or a folder by its name, a web page or a mail draft.
    Open(String),
    Tab(Tab),
    /// Word for word.
    Type(Dictation),
    /// What was written before goes, with Return: only where that sends it.
    Send {
        /// "Send" can be the start of "send the report".
        may_go_on: bool,
    },
    /// Keys pressed together, such as `cmd+shift+t`.
    Press(String),
    Scroll(Reach),
    Click,
    DoubleClick,
    RightClick,
    /// What the agent itself shows goes away.
    Clear,
    /// What an app asks in front of the user goes away. `any`: also when there is
    /// something to write in it. No words mean only this: they stop everything
    /// first.
    Cancel {
        any: bool,
    },
}

impl Intent {
    /// The keys for the sound and for a picture of the screen need none, nor
    /// does what the agent itself shows. What is to be cancelled is in front,
    /// wherever the last line worked.
    pub fn needs_an_app(&self) -> bool {
        match self {
            Intent::Press(keys) => {
                !combo(keys, false).is_some_and(|keys| keys.iter().all(|key| is_media(key)) || is_screenshot(&keys))
            }
            Intent::Clear | Intent::Cancel { .. } => false,
            _ => true,
        }
    }

    /// It is about what the screen shows, so nobody does it while it cannot be
    /// seen. A text goes where the caret is.
    pub fn needs_the_screen(&self) -> bool {
        self.needs_an_app()
            && !matches!(
                self,
                Intent::Type(_) | Intent::Send { .. } | Intent::Open(_) | Intent::Tab(_)
            )
    }

    /// Whether it does no harm when the user had not finished: "next song" was
    /// the start of "next song by Rosalía".
    pub fn is_harmless(&self) -> bool {
        match self {
            Intent::Open(_) | Intent::Tab(_) | Intent::Scroll(_) => true,
            Intent::Press(_) | Intent::Clear => !self.needs_an_app(),
            Intent::Type(_)
            | Intent::Send { .. }
            | Intent::Click
            | Intent::DoubleClick
            | Intent::RightClick
            | Intent::Cancel { .. } => false,
        }
    }

    /// The lines that do it on this frame. `pointer`: the pixel of the frame
    /// that the user points at, when it is known. A click needs it. Without
    /// it, a scroll lands in the middle.
    pub fn lines(&self, frame: &Frame, pointer: Option<Point>) -> Result<Vec<String>, InstantError> {
        let (width, height) = (i64::from(frame.width), i64::from(frame.height));
        let pointer = pointer.filter(|(x, y)| (0..width).contains(x) && (0..height).contains(y));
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
            Intent::Tab(tab) => Verb::Tab(tab.clone()).to_string(),
            Intent::Type(dictation) => {
                let line = format!("type {}", quote(&dictation.text));
                let sends = dictation.is_sent.then(|| "press return".into());
                return Ok([Some(line), sends].into_iter().flatten().collect());
            }
            Intent::Send { .. } => "press return".into(),
            Intent::Press(keys) => format!("press {keys}"),
            Intent::Scroll(by) => {
                let (at, by) = (pointer.unwrap_or((width / 2, height / 2)), by.clone());
                Verb::Scroll { at, by }.to_string()
            }
            Intent::Click => format!("click {}", at_pointer()?),
            Intent::DoubleClick => format!("double {}", at_pointer()?),
            Intent::RightClick => format!("click {} right", at_pointer()?),
            Intent::Clear => "clear".into(),
            Intent::Cancel { any } => Verb::Cancel { any: *any }.to_string(),
        };
        Ok(vec![line])
    }
}

/// Why it cannot run here, in words for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstantError {
    /// `open` does not take this address.
    Address(String),
    LongAddress,
    NoPointer,
}

impl fmt::Display for InstantError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InstantError::Address(why) => f.write_str(&in_words(why)),
            InstantError::LongAddress => write!(f, "open address exceeds {MAX_OPENED} characters"),
            InstantError::NoPointer => f.write_str(
                "Point at what to click, then hold the talk keys and say “click”: the pointer is not over the screen \
                 Freefall sees.",
            ),
        }
    }
}

impl Error for InstantError {}
