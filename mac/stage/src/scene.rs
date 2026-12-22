//! What there is to show, as a value.

use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_system::{Display, Point, Rect};

use crate::board::Mark;
use crate::bubble::Bubble;
use crate::choices::Choices;
use crate::life::Life;
use crate::mood::{Mood, Moods, State};
use crate::question::Question;

/// Between where the companion lands and the first of its ink.
pub(crate) const BREATH: Duration = Duration::from_millis(50);

/// What the [`Overlay`](crate::Overlay) paints. The [`Stage`](crate::Stage)
/// makes a new one each time something happens; what changes with time alone
/// follows from the moments in it.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub(crate) choices: Choices,
    pub(crate) moods: Moods,
    pub(crate) question: Option<Question>,
    pub(crate) bubble: Option<Bubble>,
    pub(crate) trip: Option<Trip>,
    /// How loud the user speaks, from 0 to 1.
    pub(crate) voice: f64,
    pub(crate) rings: Arc<[Ring]>,
    pub(crate) marks: Arc<[Arc<Mark>]>,
}

/// What the pill of the companion says.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Says<'a> {
    Mood(State),
    Question(&'a Question),
}

impl Scene {
    /// A question comes first. `None`: there is no pill.
    pub(crate) fn says(&self, now: Instant) -> Option<Says<'_>> {
        if let Some(question) = &self.question {
            return Some(Says::Question(question));
        }
        let state = self.moods.at(now);
        (self.shows_companion() && !state.words.is_empty()).then_some(Says::Mood(state))
    }

    /// `None`: the companion says nothing now.
    pub(crate) fn speech(&self, now: Instant) -> Option<&Bubble> {
        let bubble = self.bubble.as_ref().filter(|bubble| !bubble.is_gone(now));
        bubble.filter(|_| self.shows_companion())
    }

    /// A hidden one comes out to ask: nobody else would tell the user.
    pub(crate) fn shows_companion(&self) -> bool {
        self.choices.companion || self.question.is_some()
    }

    /// At work it stays where it acts, and a question does not run away from
    /// the pointer that is about to answer it.
    pub(crate) fn follows_pointer(&self, mood: Mood) -> bool {
        let is_busy = self.question.is_some() || matches!(mood, Mood::Working | Mood::Asking);
        self.choices.follows_pointer && !is_busy
    }
}

/// The companion goes somewhere by itself.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Trip {
    pub since: Instant,
    /// `None`: back to the pointer.
    pub to: Option<Point>,
    pub does: Does,
    /// How long it waits there for the user to see it.
    pub stays: Duration,
}

/// What it does there.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Does {
    /// It lands with a ripple, as a click does.
    Act,
    /// Nothing yet: whether it may act is being checked.
    Wait,
    /// It draws along these points from then on.
    Ink {
        points: Arc<[Point]>,
        since: Instant,
        lasts: Duration,
    },
}

/// Around what the brain looks at.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Ring {
    pub number: u64,
    /// A frame if not.
    pub is_round: bool,
    pub area: Rect,
    pub home: Display,
    /// Only inside of these.
    pub clip: Option<Arc<[Rect]>>,
    pub life: Life,
}

impl Trip {
    /// Where it is while it draws, and a while after that.
    pub fn still_at(&self, now: Instant) -> Option<Point> {
        match &self.does {
            Does::Ink { points, since, lasts } if now < *since + *lasts + self.stays => points.last().copied(),
            _ => None,
        }
    }
}
