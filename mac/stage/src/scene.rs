//! What there is to show, as a value.

use std::borrow::Cow;
use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_system::{Display, Point, Rect};

use crate::board::Mark;
use crate::bubble::{Bubble, Voice};
use crate::choices::Choices;
use crate::life::Life;
use crate::list::List;
use crate::mood::{Mood, Moods, State};
use crate::notice::Notice;
use crate::plan::Plan;
use crate::question::Question;
use crate::touch::Waits;
use crate::wait::Wait;
use crate::whats_new::ToTry;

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
    /// Never together with a question.
    pub(crate) notice: Option<Notice>,
    pub(crate) bubble: Option<Bubble>,
    pub(crate) hint: Option<Hint>,
    /// The last one, also when nobody sees it any more.
    pub(crate) plan: Option<Plan>,
    /// The same.
    pub(crate) to_try: Option<ToTry>,
    pub(crate) trip: Option<Trip>,
    /// How loud the user speaks, from 0 to 1.
    pub(crate) voice: f64,
    pub(crate) rings: Arc<[Ring]>,
    pub(crate) marks: Arc<[Arc<Mark>]>,
}

/// What the user can do next, or what the agent waits for. It shows while there
/// is nothing else to say.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Hint {
    pub bubble: Bubble,
    /// Where the companion says it. `None`: by the pointer.
    pub at: Option<Point>,
}

/// What is by the companion: one thing at a time.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Says<'a> {
    /// May the agent do that?
    Question(&'a Question),
    /// It does that after a while.
    Notice(&'a Notice),
    /// Words, also a few about what went wrong.
    Bubble(Cow<'a, Bubble>),
}

impl Scene {
    /// A question comes first, and an error is often told in full too. That
    /// there is no internet can be why the user has to wait: it is said once.
    pub(crate) fn says(&self, now: Instant) -> Option<Says<'_>> {
        if let Some(question) = &self.question {
            return Some(Says::Question(question));
        }
        if let Some(notice) = &self.notice {
            return Some(Says::Notice(notice));
        }
        if let Some(bubble) = self.speech(now) {
            return Some(Says::Bubble(Cow::Borrowed(bubble)));
        }
        if !self.shows_companion() {
            return None;
        }
        let hint = self.hint.as_ref().map(|hint| &hint.bubble);
        let is_news = |state: &&State| hint.is_none_or(|hint| hint.text != state.words);
        if let Some(state) = self.moods.warns(now).filter(is_news) {
            let words = Bubble::new(&state.words, Voice::Warns, None, state.since);
            return Some(Says::Bubble(Cow::Owned(words)));
        }
        hint.map(|hint| Says::Bubble(Cow::Borrowed(hint)))
    }

    /// Where the companion has to be for what it says. `None`: by the pointer.
    pub(crate) fn place(&self, now: Instant) -> Option<Point> {
        let place = self.hint.as_ref()?.at;
        let is_hint = |says: &Says| matches!(says, Says::Bubble(bubble) if bubble.voice == Voice::Hints);
        place.filter(|_| self.says(now).as_ref().is_some_and(is_hint))
    }

    /// `None`: nobody says anything now.
    pub(crate) fn speech(&self, now: Instant) -> Option<&Bubble> {
        let bubble = self.bubble.as_ref().filter(|bubble| !bubble.is_over(now));
        bubble.filter(|_| self.shows_companion())
    }

    /// The answer that has a window of its own.
    pub(crate) fn card(&self, now: Instant) -> Option<&Arc<Mark>> {
        let is_there = |mark: &&Arc<Mark>| mark.drawing.is_answer() && !mark.life.is_gone(now);
        self.marks.iter().find(is_there)
    }

    /// The parts of what the agent does, while there is a list of them. What is
    /// new has time.
    pub(crate) fn list(&self, now: Instant) -> Option<List<'_>> {
        let plan = self.plan.as_ref().and_then(|plan| plan.list(now));
        plan.or_else(|| self.to_try.as_ref()?.list(now))
    }

    /// What the pointer is on waits for it.
    pub(crate) fn point(&mut self, on: Option<Waits>, now: Instant) {
        if let Some(question) = &mut self.question {
            let is_on = on == Some(Waits::Question(question.wait.since));
            question.point(is_on, now);
        }
        let words = match on {
            Some(Waits::Words(up)) => Some(up),
            _ => None,
        };
        if let Some(bubble) = &mut self.bubble {
            bubble.point(words == Some(bubble.up), now);
        }
        self.moods.point(words, now);
        let is_on_list = on == Some(Waits::List);
        if let Some(plan) = &mut self.plan {
            plan.point(is_on_list, now);
        }
        if let Some(to_try) = &mut self.to_try {
            to_try.point(is_on_list, now);
        }
    }

    /// Nobody reads any more what the agent said, what went wrong and what it
    /// has left off.
    pub(crate) fn hush(&mut self) {
        self.bubble.take_if(|bubble| bubble.is_to_read());
        self.moods.forget();
        if let Some(plan) = &mut self.plan {
            plan.user_begins();
        }
    }

    pub(crate) fn close_plan(&mut self) {
        if let Some(plan) = &mut self.plan {
            plan.close();
        }
    }

    pub(crate) fn close_whats_new(&mut self) {
        if let Some(to_try) = &mut self.to_try {
            to_try.close();
        }
    }

    /// How long it waits with what it wants to do. `None`: it wants nothing.
    pub(crate) fn wait(&self) -> Option<&Wait> {
        let asks = self.question.as_ref().map(|question| &question.wait);
        asks.or_else(|| self.notice.as_ref().map(|notice| &notice.wait))
    }

    fn wants(&self) -> bool {
        self.wait().is_some()
    }

    /// From when on there is a button that stops the agent. What it wants to
    /// do has its own way to stop it.
    pub(crate) fn stops(&self) -> Option<Instant> {
        let is_there = !self.wants() && self.shows_companion();
        self.moods.stops().filter(|_| is_there)
    }

    /// From when on there is a sign that there is no internet.
    pub(crate) fn offline(&self) -> Option<Instant> {
        let offline = self.moods.without_internet();
        offline.filter(|_| self.shows_companion()).map(|state| state.since)
    }

    /// A hidden one comes out for that: nobody else would tell the user.
    pub(crate) fn shows_companion(&self) -> bool {
        self.choices.companion || self.wants()
    }

    /// At work it stays where it acts, a question does not run away from the
    /// pointer that is about to answer it, and a notice stands still to be read.
    pub(crate) fn follows_pointer(&self, mood: Mood) -> bool {
        let is_busy = self.wants() || matches!(mood, Mood::Working | Mood::Asking);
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
