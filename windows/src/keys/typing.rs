//! Typing one character at a time, and what ends it in the middle of a line.

use freefall_console::plan::{Held, PlannedEvent};

/// Drive mode's pause between typed characters, in milliseconds. Notepad on
/// Windows 11 drops and repeats characters that come faster, although
/// `SendInput` takes every one of them: one user measured 30 good runs of 30
/// with this pause, 14 of 30 with 8 characters per call, 3 of 10 with all of
/// them in one call, and 2 of 3 with 6 ms. The brain refuses longer lines than
/// Drive mode can type before it stops waiting for the result.
pub const TYPE_GAP_MS: u64 = 15;

/// Drive mode types one character per SendInput call, with [`TYPE_GAP_MS`]
/// between characters: each `Unicode` event becomes one event per character
/// with a pause between them, and `drive` sends each run between pauses as
/// its own call. The flags say which sleeps are those pauses (`drive` checks
/// for a stop there). A character is never split (a surrogate pair stays in
/// one call), and CR LF stays one Return, as `typed` sends it. Grapheme
/// clusters of several characters (ZWJ emoji, flags, combining accents) do
/// go out over several calls.
pub fn pace_typing(events: &[PlannedEvent]) -> (Vec<PlannedEvent>, Vec<bool>) {
    let mut out = Vec::with_capacity(events.len());
    let mut gap = Vec::with_capacity(events.len());
    for e in events {
        let PlannedEvent::Unicode { text } = e else {
            out.push(e.clone());
            gap.push(false);
            continue;
        };
        let text = text.replace("\r\n", "\n");
        for (i, ch) in text.chars().enumerate() {
            if i > 0 {
                out.push(PlannedEvent::Sleep { ms: TYPE_GAP_MS });
                gap.push(true);
            }
            out.push(PlannedEvent::Unicode { text: ch.to_string() });
            gap.push(false);
        }
    }
    (out, gap)
}

/// What drive mode checks before each typed character after the first: a long
/// line types for seconds, and Esc twice, a takeover, held modifiers and the
/// window in front are otherwise only looked at between commands. Any change
/// stops the line.
pub struct TypingWatch<'a> {
    /// A count of user input the hooks saw (key or button down, scroll);
    /// any change since the line began stops it, and so does `u64::MAX`,
    /// which the caller reports when the hooks are lost.
    pub user_input: &'a dyn Fn() -> u64,
    /// `modifier_guard` for the keys held now, given what the agent holds.
    pub modifiers: &'a dyn Fn(&Held) -> Result<(), String>,
    /// The window in front now.
    pub front: &'a dyn Fn() -> isize,
    /// Private mode: whether that window is the bound app's (always true otherwise).
    pub on_target: &'a dyn Fn(isize) -> bool,
    input_at_start: u64,
    window: Option<isize>,
}

impl<'a> TypingWatch<'a> {
    /// Takes the user-input count now: create it before the batch is sent.
    pub fn new(
        user_input: &'a dyn Fn() -> u64,
        modifiers: &'a dyn Fn(&Held) -> Result<(), String>,
        front: &'a dyn Fn() -> isize,
        on_target: &'a dyn Fn(isize) -> bool,
    ) -> Self {
        TypingWatch {
            user_input,
            modifiers,
            front,
            on_target,
            input_at_start: user_input(),
            window: None,
        }
    }

    /// Ok while typing may go on. The window in front is taken at the first
    /// check, after the line's first character, so a click earlier in the
    /// same batch may still bring a window forward.
    pub fn check(&mut self, held: &Held) -> Result<(), String> {
        let input = (self.user_input)();
        if input == u64::MAX {
            return Err("interrupted: the input hooks are lost".into());
        }
        if input != self.input_at_start {
            return Err("interrupted: user input while typing".into());
        }
        (self.modifiers)(held)?;
        let now = (self.front)();
        if !(self.on_target)(now) {
            return Err("off_target_window: the target app is no longer in front".into());
        }
        match self.window {
            None => self.window = Some(now),
            Some(w) if w != now => {
                return Err("off_target_window: another window came to the front while typing".into());
            }
            Some(_) => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_is_split_into_one_character_per_event() {
        let events = [
            PlannedEvent::KeyDown { key: "shift" },
            PlannedEvent::Unicode {
                text: "a😀\r\nb".into(),
            },
            PlannedEvent::Unicode { text: String::new() },
            PlannedEvent::Sleep { ms: 5 },
        ];
        let gap = PlannedEvent::Sleep { ms: TYPE_GAP_MS };
        let ch = |s: &str| PlannedEvent::Unicode { text: s.into() };
        let (paced, gaps) = pace_typing(&events);
        assert_eq!(
            gaps,
            [false, false, true, false, true, false, true, false, false],
            "only the pauses between characters are typing pauses, not the plan's own sleep"
        );
        assert_eq!(
            paced,
            vec![
                PlannedEvent::KeyDown { key: "shift" },
                ch("a"),
                gap.clone(),
                ch("😀"), // a surrogate pair stays one character
                gap.clone(),
                ch("\n"), // CR LF is one Return, as typed() sends it
                gap.clone(),
                ch("b"),
                PlannedEvent::Sleep { ms: 5 },
            ]
        );
    }

    #[test]
    fn typing_watch_stops_on_input_modifiers_hooks_lost_and_window_changes() {
        use std::cell::Cell;
        let input = Cell::new(7u64);
        let modifier_down = Cell::new(false);
        let front = Cell::new(100isize);
        let target_windows = [100isize, 101];
        let user_input = || input.get();
        let modifiers = |_: &Held| {
            if modifier_down.get() {
                Err("bad_command: release Shift".to_string())
            } else {
                Ok(())
            }
        };
        let front_now = || front.get();
        let on_target = |w: isize| target_windows.contains(&w);
        let held = Held::default();
        let reset = || {
            input.set(7);
            modifier_down.set(false);
            front.set(100);
        };
        let watch = || TypingWatch::new(&user_input, &modifiers, &front_now, &on_target);

        let mut w = watch();
        assert!(w.check(&held).is_ok());
        assert!(w.check(&held).is_ok(), "nothing changed");
        input.set(8); // a key or button press, or a scroll, by the user
        assert!(w.check(&held).unwrap_err().starts_with("interrupted"));

        reset();
        let mut w = watch();
        input.set(u64::MAX); // the hooks are lost
        assert!(w.check(&held).unwrap_err().contains("hooks are lost"));

        reset();
        let mut w = watch();
        assert!(w.check(&held).is_ok());
        modifier_down.set(true);
        assert!(w.check(&held).unwrap_err().contains("Shift"));

        reset();
        let mut w = watch();
        assert!(w.check(&held).is_ok());
        front.set(200); // Private mode: the user switched to another app
        assert!(w.check(&held).unwrap_err().contains("no longer in front"));

        reset();
        let mut w = watch();
        assert!(w.check(&held).is_ok());
        front.set(101); // still the target app, but another of its windows
        assert!(w.check(&held).unwrap_err().contains("another window"));
    }
}
