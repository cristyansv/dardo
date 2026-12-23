//! What stops the agent: the user's own mouse and keyboard, and the mode the
//! session is in.

use freefall_protocol::{Mode, NotDone};

/// On every event the agent posts, so that it is not taken for the user's.
/// The Mac's hands use the same one.
pub const EVENT_TAG: i64 = 0x05C7_D1FE;

/// Two presses of Esc within this many seconds stop everything.
const TWICE_S: f64 = 1.0;
/// So many moves within so many seconds are meant; fewer may be a nudge.
const MOVES: usize = 3;
const MOVES_S: f64 = 0.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserEventKind {
    KeyDown { escape: bool },
    KeyUp,
    MouseDown,
    MouseUp,
    MouseMove,
    Scroll,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UserEvent {
    pub kind: UserEventKind,
    /// What the system says is written on it ([`EVENT_TAG`]).
    pub tag: i64,
    /// In seconds.
    pub t: f64,
}

/// The later ones say more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Decision {
    Ignore,
    /// The user takes over.
    Interrupt,
    /// Esc twice.
    StopAll,
}

/// Tells what the user means by using the mouse and the keyboard.
#[derive(Debug, Clone, Default)]
pub struct InputArbiter {
    last_escape: Option<f64>,
    moves: Vec<f64>,
}

impl InputArbiter {
    /// `shared`: the agent is using the mouse and the keyboard just now, so
    /// that both would be in each other's way.
    pub fn observe(&mut self, event: UserEvent, shared: bool) -> Decision {
        if event.tag == EVENT_TAG {
            return Decision::Ignore;
        }
        let meant = match event.kind {
            UserEventKind::KeyDown { escape: true } => {
                if self.is_second_escape(event.t) {
                    return Decision::StopAll;
                }
                true
            }
            UserEventKind::KeyDown { .. } | UserEventKind::MouseDown | UserEventKind::Scroll => true,
            UserEventKind::MouseMove => shared && self.is_no_nudge(event.t),
            UserEventKind::KeyUp | UserEventKind::MouseUp => false,
        };
        match meant && shared {
            true => Decision::Interrupt,
            false => Decision::Ignore,
        }
    }

    fn is_second_escape(&mut self, t: f64) -> bool {
        let is_second = self
            .last_escape
            .is_some_and(|last| (0.0..=TWICE_S).contains(&(t - last)));
        self.last_escape = (!is_second).then_some(t);
        is_second
    }

    fn is_no_nudge(&mut self, t: f64) -> bool {
        self.moves.retain(|before| t - before <= MOVES_S);
        self.moves.push(t);
        self.moves.len() >= MOVES
    }
}

/// May a line that acts run? `line`: the mode the brain wrote it for.
/// `bound`: the session is about one app.
pub fn check_mode(session: Mode, line: Option<Mode>, bound: bool) -> Result<(), String> {
    if let Some(line) = line.filter(|line| *line != session) {
        let (line, session) = (line.as_str(), session.as_str());
        return Err(NotDone::BadCommand.saying(format_args!("mode {line} in a {session} session")));
    }
    match session {
        // The brain sends none in this mode. If it did, it would not run.
        Mode::Guide => Err(NotDone::BadCommand.saying("guide mode never acts")),
        Mode::Background if !bound => Err(NotDone::NoTargetApp.as_str().into()),
        Mode::Background | Mode::DryRun | Mode::Drive => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(arbiter: &mut InputArbiter, kind: UserEventKind, t: f64, shared: bool) -> Decision {
        arbiter.observe(UserEvent { kind, tag: 0, t }, shared)
    }

    const ESCAPE: UserEventKind = UserEventKind::KeyDown { escape: true };
    const KEY: UserEventKind = UserEventKind::KeyDown { escape: false };

    #[test]
    fn escape_twice_within_a_second_stops_everything() {
        let mut arbiter = InputArbiter::default();
        for (t, decision) in [
            (0.0, Decision::Ignore),
            // Too late, so it is the first again.
            (1.5, Decision::Ignore),
            (2.2, Decision::StopAll),
            (2.4, Decision::Ignore),
        ] {
            assert_eq!(seen(&mut arbiter, ESCAPE, t, false), decision, "{t}");
        }
        assert_eq!(seen(&mut arbiter, ESCAPE, 9.0, true), Decision::Interrupt);
    }

    #[test]
    fn the_user_takes_over_what_both_would_use() {
        let mut arbiter = InputArbiter::default();
        for kind in [KEY, UserEventKind::MouseDown, UserEventKind::Scroll] {
            assert_eq!(seen(&mut arbiter, kind, 0.0, true), Decision::Interrupt, "{kind:?}");
            assert_eq!(seen(&mut arbiter, kind, 0.0, false), Decision::Ignore, "{kind:?}");
        }
        for kind in [UserEventKind::KeyUp, UserEventKind::MouseUp] {
            assert_eq!(seen(&mut arbiter, kind, 0.0, true), Decision::Ignore, "{kind:?}");
        }
        let agent = UserEvent {
            kind: UserEventKind::MouseDown,
            tag: EVENT_TAG,
            t: 0.0,
        };
        assert_eq!(arbiter.observe(agent, true), Decision::Ignore);
    }

    #[test]
    fn a_nudge_of_the_mouse_is_not_meant() {
        let mut arbiter = InputArbiter::default();
        for (t, decision) in [
            (1.0, Decision::Ignore),
            (1.1, Decision::Ignore),
            (1.4, Decision::Ignore),
            (1.5, Decision::Ignore),
            (1.6, Decision::Interrupt),
        ] {
            assert_eq!(seen(&mut arbiter, UserEventKind::MouseMove, t, true), decision, "{t}");
        }
    }

    #[test]
    fn a_line_runs_only_in_the_mode_it_was_written_for() {
        use Mode::*;
        assert_eq!(check_mode(DryRun, Some(DryRun), false), Ok(()));
        assert_eq!(check_mode(Drive, None, false), Ok(()));
        assert_eq!(check_mode(Background, Some(Background), true), Ok(()));
        assert_eq!(check_mode(Background, None, false), Err("no_target_app".into()));
        let other = check_mode(DryRun, Some(Drive), true).unwrap_err();
        assert_eq!(other, "bad_command: mode drive in a dry-run session");
        for line in [None, Some(Guide)] {
            assert!(check_mode(Guide, line, true).unwrap_err().contains("never acts"));
        }
    }
}
