//! When what the user does with the mouse or the keyboard means: stop.

use freefall_system::Point;
use serde::{Deserialize, Serialize};

/// What the user did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Touch {
    Escape,
    /// Any other key.
    Key,
    /// The modifier keys that are down now.
    Modifiers(u64),
    /// A click, a drag or the wheel.
    Mouse,
    /// The pointer is there now.
    Motion(Point),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Nothing,
    /// The user takes over from what the agent is doing.
    Interrupt,
    /// Nothing goes on until the user says so.
    StopAll,
}

/// How much the pointer has to move to mean it. Head pointers, joysticks and
/// eye trackers move a little by themselves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tolerance {
    Sensitive,
    #[default]
    Standard,
    Assistive,
}

impl Tolerance {
    /// So many moves, in so many seconds, over so many points in a straight
    /// line.
    fn rule(self) -> (usize, f64, f64) {
        match self {
            Tolerance::Sensitive => (2, 0.25, 0.0),
            Tolerance::Standard => (3, 0.25, 0.0),
            Tolerance::Assistive => (3, 0.5, 48.0),
        }
    }
}

/// Esc twice in this many seconds stops everything.
const TWICE: f64 = 1.0;

#[derive(Default)]
pub struct Arbiter {
    escaped: Option<f64>,
    modifiers: u64,
    /// The last moves and when they were.
    moves: Vec<(f64, Point)>,
}

impl Arbiter {
    /// `at`: in seconds. `busy`: the agent is doing something the user can
    /// interrupt.
    pub fn observe(&mut self, touch: Touch, at: f64, busy: bool, tolerance: Tolerance) -> Verdict {
        let means_it = match touch {
            Touch::Escape => {
                if self.escaped.take().is_some_and(|last| at - last <= TWICE) {
                    return Verdict::StopAll;
                }
                self.escaped = Some(at);
                true
            }
            // Only one that goes down. To let go ends what was before, such as
            // talking, and keyboard remappers repeat the keys that are down
            // when another app comes to the front.
            Touch::Modifiers(down) => down & !std::mem::replace(&mut self.modifiers, down) != 0,
            Touch::Key | Touch::Mouse => true,
            Touch::Motion(to) => busy && self.is_deliberate(to, at, tolerance),
        };
        match means_it && busy {
            true => Verdict::Interrupt,
            false => Verdict::Nothing,
        }
    }

    fn is_deliberate(&mut self, to: Point, at: f64, tolerance: Tolerance) -> bool {
        let (count, within, distance) = tolerance.rule();
        self.moves.retain(|(when, _)| at - when <= within);
        self.moves.push((at, to));
        self.moves.len() >= count && self.moves[0].1.distance(to) >= distance
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIFT: u64 = 0x2_0000;
    const CMD: u64 = 0x10_0000;

    fn busy(arbiter: &mut Arbiter, touch: Touch, at: f64) -> Verdict {
        arbiter.observe(touch, at, true, Tolerance::Standard)
    }

    fn idle(arbiter: &mut Arbiter, touch: Touch, at: f64) -> Verdict {
        arbiter.observe(touch, at, false, Tolerance::Standard)
    }

    #[test]
    fn a_touch_interrupts_only_what_there_is() {
        let arbiter = &mut Arbiter::default();
        for touch in [Touch::Key, Touch::Mouse, Touch::Escape] {
            assert_eq!(busy(arbiter, touch, 1.0), Verdict::Interrupt);
        }
        for touch in [Touch::Key, Touch::Mouse] {
            assert_eq!(idle(arbiter, touch, 9.0), Verdict::Nothing);
        }
    }

    #[test]
    fn escape_twice_in_a_second_stops_everything_also_when_idle() {
        let arbiter = &mut Arbiter::default();
        assert_eq!(idle(arbiter, Touch::Escape, 1.0), Verdict::Nothing);
        assert_eq!(idle(arbiter, Touch::Escape, 2.0), Verdict::StopAll);
        assert_eq!(
            idle(arbiter, Touch::Escape, 2.5),
            Verdict::Nothing,
            "the third is a first again"
        );
        assert_eq!(idle(arbiter, Touch::Escape, 3.6), Verdict::Nothing, "too late");
        assert_eq!(busy(arbiter, Touch::Escape, 4.0), Verdict::StopAll);
    }

    #[test]
    fn modifiers_count_when_they_go_down() {
        let arbiter = &mut Arbiter::default();
        assert_eq!(busy(arbiter, Touch::Modifiers(0), 1.0), Verdict::Nothing);
        for down in [SHIFT, SHIFT | CMD] {
            assert_eq!(busy(arbiter, Touch::Modifiers(down), 2.0), Verdict::Interrupt);
            assert_eq!(
                busy(arbiter, Touch::Modifiers(down), 3.0),
                Verdict::Nothing,
                "told once more"
            );
        }
        for down in [SHIFT, 0] {
            assert_eq!(busy(arbiter, Touch::Modifiers(down), 4.0), Verdict::Nothing, "let go");
        }
        assert_eq!(busy(arbiter, Touch::Modifiers(SHIFT), 5.0), Verdict::Interrupt, "again");
        assert_eq!(idle(arbiter, Touch::Modifiers(CMD), 6.0), Verdict::Nothing);
        assert_eq!(
            busy(arbiter, Touch::Modifiers(CMD), 7.0),
            Verdict::Nothing,
            "held since before"
        );
    }

    /// They talk with Control and Space held and let go of Space first. The
    /// words are there at once, so the agent is at work when Control goes up.
    #[test]
    fn letting_go_of_the_keys_to_talk_is_no_takeover() {
        const CONTROL: u64 = 0x4_0000;
        let arbiter = &mut Arbiter::default();
        assert_eq!(idle(arbiter, Touch::Modifiers(CONTROL), 1.0), Verdict::Nothing);
        assert_eq!(idle(arbiter, Touch::Key, 1.1), Verdict::Nothing);
        assert_eq!(busy(arbiter, Touch::Modifiers(0), 3.0), Verdict::Nothing);
    }

    /// So many moves in so many seconds, over so many points to the right.
    fn drift(tolerance: Tolerance, moves: u32, seconds: f64, distance: f64) -> Verdict {
        let mut arbiter = Arbiter::default();
        let verdicts = (0..moves).map(|index| {
            let share = f64::from(index) / f64::from((moves - 1).max(1));
            let to = Point::new(500.0 + distance * share, 300.0);
            arbiter.observe(Touch::Motion(to), 10.0 + seconds * share, true, tolerance)
        });
        verdicts.last().unwrap()
    }

    #[test]
    fn a_bumped_pointer_is_no_takeover() {
        use Verdict::{Interrupt, Nothing};
        assert_eq!(drift(Tolerance::Standard, 2, 0.2, 500.0), Nothing);
        assert_eq!(drift(Tolerance::Standard, 3, 0.2, 0.0), Interrupt);
        assert_eq!(drift(Tolerance::Standard, 3, 0.26, 100.0), Nothing);
        assert_eq!(drift(Tolerance::Sensitive, 1, 0.0, 0.0), Nothing);
        assert_eq!(drift(Tolerance::Sensitive, 2, 0.2, 0.0), Interrupt);
        assert_eq!(drift(Tolerance::Sensitive, 2, 0.26, 50.0), Nothing);
    }

    #[test]
    fn an_assistive_pointer_may_drift() {
        use Verdict::{Interrupt, Nothing};
        assert_eq!(drift(Tolerance::Assistive, 20, 0.45, 47.9), Nothing);
        assert_eq!(drift(Tolerance::Assistive, 20, 0.45, 48.1), Interrupt);
        assert_eq!(drift(Tolerance::Assistive, 2, 0.1, 400.0), Nothing);
        assert_eq!(
            drift(Tolerance::Assistive, 300, 3.0, 270.0),
            Nothing,
            "slow, however far"
        );
        let mut arbiter = Arbiter::default();
        let wobbles = (0..200).map(|index| {
            let side = if index % 2 == 0 { 10.0 } else { -10.0 };
            let to = Point::new(400.0 + side, 300.0 - side);
            arbiter.observe(Touch::Motion(to), f64::from(index) * 0.02, true, Tolerance::Assistive)
        });
        assert!(wobbles.into_iter().all(|verdict| verdict == Nothing));
    }

    #[test]
    fn moves_from_before_the_agent_was_busy_do_not_count() {
        let mut arbiter = Arbiter::default();
        let to = Touch::Motion(Point::default());
        for _ in 0..5 {
            assert_eq!(idle(&mut arbiter, to, 1.0), Verdict::Nothing);
        }
        assert_eq!(busy(&mut arbiter, to, 1.0), Verdict::Nothing);
    }
}
