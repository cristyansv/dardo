//! The time of a drawing: it is drawn, stays, and fades.

use std::time::{Duration, Instant};

use crate::stay::Stay;
use crate::theme::Look;

/// How long one that is not kept stays, once it is drawn.
const STAYS: Duration = Duration::from_secs(6);
const FADES_IN: Duration = Duration::from_millis(150);
const FADES_OUT: Duration = Duration::from_millis(800);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Life {
    /// When drawing it begins, and how long that takes. Ink waits for the
    /// companion, so it can lie ahead. `None`: it is there already.
    drawing: Option<(Instant, Duration)>,
    /// Until it begins to fade. `None`: it is kept.
    stay: Option<Stay>,
}

impl Life {
    pub fn new(since: Instant, draws: Duration, keep: bool) -> Life {
        Life {
            drawing: Some((since, draws)),
            stay: (!keep).then(|| Stay::of(STAYS, since + draws)),
        }
    }

    /// There at once, for as long as it takes to read it.
    pub fn to_read(text: &str, since: Instant) -> Life {
        Life {
            drawing: Some((since, Duration::ZERO)),
            stay: Some(Stay::to_read(text, since)),
        }
    }

    /// There at once, and gone after `lasts`.
    pub fn brief(since: Instant, lasts: Duration) -> Life {
        Life {
            drawing: Some((since, Duration::ZERO)),
            stay: Some(Stay::of(lasts.saturating_sub(FADES_OUT), since)),
        }
    }

    /// There at once, until it is said how long it [stays](Life::stay).
    pub fn open(since: Instant) -> Life {
        Life {
            drawing: Some((since, Duration::ZERO)),
            stay: Some(Stay::for_good()),
        }
    }

    /// So long from now on. What has begun to fade is back. `None`: until it is
    /// said again.
    pub fn stay(&mut self, lasts: Option<Duration>, now: Instant) {
        let seen = self.opacity(now);
        if seen < 1.0 {
            self.drawing = Some((now - FADES_IN.mul_f64(seen), Duration::ZERO));
        }
        if let Some(stay) = &mut self.stay {
            stay.last(lasts, now);
        }
    }

    /// Whether the pointer is on it now.
    pub fn point(&mut self, is_on: bool, now: Instant) {
        if let Some(stay) = &mut self.stay {
            stay.point(is_on, now);
        }
    }

    fn until(self) -> Option<Instant> {
        self.stay?.until()
    }

    /// Who wants no motion sees it from the first moment.
    pub fn seen_with(self, look: Look) -> Life {
        let drawing = self.drawing.filter(|_| !look.is_still);
        Life { drawing, ..self }
    }

    pub fn is_kept(self) -> bool {
        self.stay.is_none()
    }

    pub fn is_gone(self, now: Instant) -> bool {
        self.until().is_some_and(|until| now >= until + FADES_OUT)
    }

    /// How much of it is drawn, from 0 to 1, at an even pace.
    pub fn drawn(self, now: Instant) -> f64 {
        self.drawing.map_or(1.0, |(since, lasts)| share(since, lasts, now))
    }

    pub fn opacity(self, now: Instant) -> f64 {
        let comes = self.drawing.map_or(1.0, |(since, _)| share(since, FADES_IN, now));
        let goes = self.until().map_or(0.0, |until| share(until, FADES_OUT, now));
        comes * (1.0 - goes)
    }

    /// Since when all of it is seen. `None`: from the first moment.
    pub fn arrived(self) -> Option<Instant> {
        self.drawing.map(|(since, lasts)| since + lasts.max(FADES_IN))
    }

    /// When it looks different the next time: `now` while it changes, and
    /// `None` when it never will.
    pub fn changes(self, now: Instant) -> Option<Instant> {
        if self.is_gone(now) {
            return None;
        }
        let is_coming = self.arrived().is_some_and(|there| now < there);
        let drawing = self.drawing.filter(|_| is_coming);
        let next = drawing.map(|(since, _)| since).or(self.until())?;
        Some(next.max(now))
    }
}

/// Whether something is there, which comes and goes softly.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Presence {
    is_there: bool,
    /// When that changed, and how much of it one saw then.
    changed: Option<(Instant, f64)>,
}

impl Presence {
    const COMES: Duration = Duration::from_millis(120);
    const GOES: Duration = Duration::from_millis(180);

    pub fn be(&mut self, is_there: bool, now: Instant) {
        if self.is_there != is_there {
            self.changed = Some((now, self.opacity(now)));
            self.is_there = is_there;
        }
    }

    /// The same for who wants no motion: at once.
    pub fn be_for(&mut self, look: Look, is_there: bool, now: Instant) {
        if look.is_still {
            *self = Presence::at_once(is_there);
        }
        self.be(is_there, now);
    }

    /// There or not, without a way between them.
    pub fn at_once(is_there: bool) -> Presence {
        Presence {
            is_there,
            changed: None,
        }
    }

    pub fn opacity(&self, now: Instant) -> f64 {
        let (goal, lasts) = match self.is_there {
            true => (1.0, Presence::COMES),
            false => (0.0, Presence::GOES),
        };
        let way = |(since, from): (Instant, f64)| from + (goal - from) * share(since, lasts, now);
        self.changed.map_or(goal, way)
    }

    /// As in [`Life::changes`].
    pub fn changes(&self, now: Instant) -> Option<Instant> {
        let goal = f64::from(u8::from(self.is_there));
        (self.opacity(now) != goal).then_some(now)
    }
}

/// When the first of them changes. `None` is one that never does.
pub(crate) fn earliest<const N: usize>(changes: [Option<Instant>; N]) -> Option<Instant> {
    changes.into_iter().flatten().min()
}

/// How far `now` is into something, from 0 to 1.
pub(crate) fn share(since: Instant, lasts: Duration, now: Instant) -> f64 {
    let Some(passed) = now.checked_duration_since(since) else {
        return 0.0;
    };
    if passed >= lasts {
        return 1.0;
    }
    passed.as_secs_f64() / lasts.as_secs_f64()
}

/// Away at once, softly in.
pub(crate) fn ease_out(share: f64) -> f64 {
    1.0 - (1.0 - share).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn it_is_drawn_stays_and_fades() {
        let start = Instant::now();
        let life = Life::new(start, ms(450), false);
        for (at, drawn, opacity) in [
            (0, 0.0, 0.0),
            (75, 1.0 / 6.0, 0.5),
            (450, 1.0, 1.0),
            (6450, 1.0, 1.0),
            (6850, 1.0, 0.5),
            (7250, 1.0, 0.0),
        ] {
            let now = start + ms(at);
            assert!(
                (life.drawn(now) - drawn).abs() < 1e-6,
                "at {at} ms: {}",
                life.drawn(now)
            );
            assert!(
                (life.opacity(now) - opacity).abs() < 1e-6,
                "at {at} ms: {}",
                life.opacity(now)
            );
            assert_eq!(life.is_gone(now), at == 7250);
        }
    }

    #[test]
    fn a_kept_one_never_goes() {
        let start = Instant::now();
        let kept = Life::new(start, ms(450), true);
        let late = start + Duration::from_secs(1_000_000);
        assert!(kept.is_kept() && !kept.is_gone(late) && kept.opacity(late) == 1.0);
        assert_eq!(kept.changes(late), None);
    }

    #[test]
    fn what_is_to_be_read_does_not_fade_under_the_pointer() {
        let start = Instant::now();
        let mut life = Life::to_read("It is Tuesday.", start);
        assert!(!life.is_kept() && life.drawn(start) == 1.0);
        assert_eq!(life.changes(start + ms(1000)), Some(start + ms(3840)));
        life.point(true, start + ms(4000));
        let late = start + ms(60_000);
        assert_eq!(
            (life.opacity(late), life.changes(late), life.is_gone(late)),
            (1.0, None, false)
        );
        life.point(false, late);
        assert_eq!(life.changes(late), Some(late + ms(3000)));
        assert!(life.is_gone(late + ms(3800)));
    }

    #[test]
    fn what_has_begun_to_fade_can_stay() {
        let start = Instant::now();
        let mut life = Life::open(start);
        assert_eq!((life.opacity(start), life.changes(start + ms(150))), (0.0, None));
        life.stay(Some(ms(1000)), start + ms(2000));
        assert_eq!(life.opacity(start + ms(2000)), 1.0, "it does not come again");
        let half = start + ms(3400);
        assert_eq!((life.opacity(half), life.changes(half)), (0.5, Some(half)));
        life.stay(None, half);
        assert_eq!([0, 75].map(|later| life.opacity(half + ms(later))), [0.5, 1.0]);
        assert_eq!(life.changes(half + ms(75)), None);
    }

    #[test]
    fn it_tells_when_it_changes_next() {
        let start = Instant::now();
        let life = Life::new(start + ms(1000), ms(450), false);
        for (at, next) in [
            (0, Some(1000)),
            (1000, Some(1000)),
            (1449, Some(1449)),
            (1450, Some(7450)),
            (7450, Some(7450)),
            (8249, Some(8249)),
            (8250, None),
        ] {
            assert_eq!(
                life.changes(start + ms(at)),
                next.map(|next| start + ms(next)),
                "at {at} ms"
            );
        }
        let at_once = Life::new(start, Duration::ZERO, true);
        assert_eq!(at_once.changes(start), Some(start), "it fades in");
        assert_eq!(at_once.drawn(start), 1.0);
    }

    #[test]
    fn without_motion_it_is_there_at_once() {
        let start = Instant::now();
        let still = Look {
            is_still: true,
            ..Look::default()
        };
        let life = Life::new(start + ms(900), ms(450), false).seen_with(still);
        assert_eq!((life.drawn(start), life.opacity(start)), (1.0, 1.0));
        assert_eq!(life.changes(start), Some(start + ms(7350)), "it goes when it would");
        let mut there = Presence::default();
        for (is_there, opacity) in [(true, 1.0), (false, 0.0)] {
            there.be_for(still, is_there, start);
            assert_eq!((there.opacity(start), there.changes(start)), (opacity, None));
        }
        there.be_for(Look::default(), true, start);
        assert_eq!((there.opacity(start), there.changes(start)), (0.0, Some(start)));
    }

    #[test]
    fn it_comes_and_goes_softly_from_where_it_is() {
        let start = Instant::now();
        let mut there = Presence::default();
        assert_eq!((there.opacity(start), there.changes(start)), (0.0, None));
        there.be(true, start);
        there.be(true, start + ms(50));
        assert_eq!(there.opacity(start + ms(60)), 0.5);
        assert_eq!(there.changes(start + ms(60)), Some(start + ms(60)));
        there.be(false, start + ms(60));
        assert_eq!(there.opacity(start + ms(60)), 0.5, "it goes from there");
        assert_eq!(there.opacity(start + ms(150)), 0.25);
        let gone = start + ms(240);
        assert_eq!((there.opacity(gone), there.changes(gone)), (0.0, None));
        let at_once = Presence::at_once(true);
        assert_eq!((at_once.opacity(start), at_once.changes(start)), (1.0, None));
    }

    #[test]
    fn a_brief_one_fades_in_its_own_time() {
        let start = Instant::now();
        let brief = Life::brief(start, ms(1200));
        assert_eq!(brief.opacity(start + ms(400)), 1.0);
        assert!(brief.opacity(start + ms(800)) < 0.6 && brief.is_gone(start + ms(1200)));
        assert!(
            !Life::brief(start, ms(100)).is_gone(start + ms(100)),
            "no shorter than its fading"
        );
    }
}
