//! The parts of a long request: how long the user sees the list of them.

use std::cmp::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_protocol::Label;

use crate::life::Life;

/// How long it stays once all of it is done, and when the agent leaves off
/// before that.
const DONE: Duration = Duration::from_secs(4);
const LEFT_OFF: Duration = Duration::from_secs(8);

/// How far the agent is with one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Done,
    /// It is at this one.
    Now,
    ToCome,
}

/// One of them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Step<'a> {
    pub says: &'a str,
    pub part: Part,
    /// How far it was before, and until when.
    pub was: Option<(Part, Instant)>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Plan {
    pub steps: Arc<[String]>,
    /// So many of them, from the first one. The agent is at the next one.
    pub done: usize,
    /// When it began, which tells it from the list after it.
    pub since: Instant,
    /// So many were done before, until then.
    before: Option<(usize, Instant)>,
    /// What the agent does now.
    label: Label,
    /// The user wants something, and nobody knows yet whether it is this.
    has_asked: bool,
    /// `None`: there is nothing to see of it.
    life: Option<Life>,
    /// By the user, who does not want to see it again.
    is_closed: bool,
}

impl Part {
    /// Of the one at that place, when so many are done.
    fn of(place: usize, done: usize) -> Part {
        match place.cmp(&done) {
            Ordering::Less => Part::Done,
            Ordering::Equal => Part::Now,
            Ordering::Greater => Part::ToCome,
        }
    }
}

impl Plan {
    pub fn new(steps: Arc<[String]>, done: usize, label: Label, now: Instant) -> Plan {
        let mut plan = Plan {
            steps,
            done,
            since: now,
            before: None,
            label,
            has_asked: false,
            life: Some(Life::open(now)),
            is_closed: false,
        };
        plan.stay(now);
        plan
    }

    /// Whether it is still this list when so many are done. A new one begins
    /// with none.
    pub fn is_same(&self, done: usize) -> bool {
        done > 0 || (self.done == 0 && !self.has_asked)
    }

    /// The agent goes on with it, and it is there again.
    pub fn go_on(&mut self, steps: Arc<[String]>, done: usize, now: Instant) {
        if done != self.done {
            self.before = Some((self.done, now));
        }
        (self.steps, self.done, self.has_asked) = (steps, done, false);
        if !self.is_closed {
            self.life = self.life(now).or(Some(Life::open(now)));
        }
        self.stay(now);
    }

    pub fn label(&mut self, label: Label, now: Instant) {
        let was_at_work = self.is_at_work();
        self.label = label;
        if self.is_at_work() == was_at_work {
            return;
        }
        if !was_at_work {
            // What they asked for since is something else.
            self.life = self.life(now).filter(|_| !self.has_asked);
        }
        self.stay(now);
    }

    /// Who wants something new has no use for what is left of the old.
    pub fn user_begins(&mut self) {
        self.has_asked = true;
        if !self.is_at_work() {
            self.life = None;
        }
    }

    pub fn close(&mut self) {
        (self.life, self.is_closed) = (None, true);
    }

    /// Each of them, in their order.
    pub fn parts(&self) -> impl Iterator<Item = Step<'_>> {
        self.steps.iter().enumerate().map(|(n, says)| {
            let part = Part::of(n, self.done);
            let was = self.before.map(|(done, until)| (Part::of(n, done), until));
            let was = was.filter(|(was, _)| *was != part);
            Step { says, part, was }
        })
    }

    /// Whether the agent acts now, and does not wait for the user.
    pub fn is_going_on(&self) -> bool {
        self.is_at_work() && self.label != Label::Asking
    }

    /// Whether the pointer is on it now.
    pub fn point(&mut self, is_on: bool, now: Instant) {
        if let Some(life) = &mut self.life {
            life.point(is_on, now);
        }
    }

    /// `None`: there is nothing to see of it.
    pub fn life(&self, now: Instant) -> Option<Life> {
        self.life.filter(|life| !life.is_gone(now))
    }

    fn is_at_work(&self) -> bool {
        self.done < self.steps.len() && !self.label.is_rest()
    }

    /// From now on, for as long as it is of use.
    fn stay(&mut self, now: Instant) {
        let lasts = match self.done < self.steps.len() {
            true => self.label.is_rest().then_some(LEFT_OFF),
            false => Some(DONE),
        };
        if let Some(life) = &mut self.life {
            life.stay(lasts, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct World {
        plan: Plan,
        start: Instant,
    }

    impl World {
        /// The agent begins with three parts.
        fn new() -> World {
            let start = Instant::now();
            let plan = Plan::new(steps(&["Find it", "Copy it", "Send it"]), 0, Label::Working, start);
            World { plan, start }
        }

        fn at(&self, seconds: f64) -> Instant {
            self.start + Duration::from_secs_f64(seconds)
        }

        fn done(&mut self, done: usize, seconds: f64) {
            assert!(self.plan.is_same(done));
            self.plan.go_on(self.plan.steps.clone(), done, self.at(seconds));
        }

        fn label(&mut self, label: Label, seconds: f64) {
            self.plan.label(label, self.at(seconds));
        }

        /// How much of it one sees then, from 0 to 1.
        fn seen(&self, seconds: f64) -> f64 {
            let now = self.at(seconds);
            self.plan.life(now).map_or(0.0, |life| life.opacity(now))
        }
    }

    fn steps(steps: &[&str]) -> Arc<[String]> {
        steps.iter().map(|&step| step.to_owned()).collect()
    }

    const LATER: f64 = 3600.0;

    #[test]
    fn it_is_there_for_as_long_as_the_agent_works() {
        let mut world = World::new();
        assert_eq!([0.0, 0.075, 0.15, LATER].map(|at| world.seen(at)), [0.0, 0.5, 1.0, 1.0]);
        for label in [Label::Thinking, Label::Asking, Label::Working] {
            world.label(label, 1.0);
            assert_eq!(world.seen(LATER), 1.0, "{label:?}");
        }
        world.done(1, 2.0);
        assert_eq!(
            [2.0, LATER].map(|at| world.seen(at)),
            [1.0, 1.0],
            "it does not come anew"
        );
    }

    #[test]
    fn its_parts_are_done_one_after_the_other() {
        use Part::{Done, Now, ToCome};
        let mut world = World::new();
        for (done, parts) in [
            (0, [Now, ToCome, ToCome]),
            (1, [Done, Now, ToCome]),
            (3, [Done, Done, Done]),
        ] {
            world.done(done, 1.0);
            let seen: Vec<Part> = world.plan.parts().map(|step| step.part).collect();
            assert_eq!(seen, parts);
        }
    }

    #[test]
    fn it_knows_how_far_each_part_was_before() {
        use Part::{Done, Now, ToCome};
        let mut world = World::new();
        let was = |world: &World| world.plan.parts().map(|step| step.was).collect::<Vec<_>>();
        assert_eq!(was(&world), [None; 3]);
        world.done(1, 10.0);
        world.done(1, 11.0);
        let since = |part, at| Some((part, world.at(at)));
        assert_eq!(was(&world), [since(Now, 10.0), since(ToCome, 10.0), None]);
        let since = [since(Now, 20.0), since(ToCome, 20.0)];
        world.done(3, 20.0);
        assert_eq!(was(&world), [None, since[0], since[1]]);
        world.done(2, 21.0);
        assert_eq!(was(&world)[2], Some((Done, world.at(21.0))), "that did not work");
    }

    #[test]
    fn it_goes_on_while_the_agent_acts() {
        let mut world = World::new();
        for (label, goes_on) in [
            (Label::Thinking, true),
            (Label::Asking, false),
            (Label::Working, true),
            (Label::Listening, false),
        ] {
            world.label(label, 1.0);
            assert_eq!(world.plan.is_going_on(), goes_on, "{label:?}");
        }
        world.label(Label::Working, 2.0);
        world.done(3, 3.0);
        assert!(!world.plan.is_going_on(), "all of it is done");
    }

    #[test]
    fn it_goes_a_while_after_the_last_part() {
        let mut world = World::new();
        world.done(2, 10.0);
        world.done(3, 20.0);
        // The agent says goodbye meanwhile.
        world.label(Label::Thinking, 21.0);
        world.label(Label::Listening, 22.0);
        assert_eq!([24.0, 24.4, 24.8].map(|at| world.seen(at)), [1.0, 0.5, 0.0]);
    }

    #[test]
    fn it_stays_longer_when_the_agent_leaves_off_before() {
        for label in [Label::Listening, Label::Paused] {
            let mut world = World::new();
            world.done(1, 5.0);
            world.label(label, 10.0);
            assert_eq!(
                [18.0, 18.4, 18.8].map(|at| world.seen(at)),
                [1.0, 0.5, 0.0],
                "{label:?}"
            );
        }
    }

    #[test]
    fn a_rest_between_two_steps_does_not_end_it() {
        let mut world = World::new();
        world.label(Label::Listening, 1.0);
        world.label(Label::Working, 1.5);
        assert_eq!(world.seen(LATER), 1.0);
        world.label(Label::Listening, 10.0);
        world.label(Label::Working, 18.4);
        assert_eq!(
            [18.4, 18.475, LATER].map(|at| world.seen(at)),
            [0.5, 1.0, 1.0],
            "it comes back from there"
        );
        world.label(Label::Listening, 20.0);
        world.label(Label::Working, 40.0);
        assert_eq!(world.seen(40.0), 0.0, "what is gone does not come by itself");
    }

    #[test]
    fn who_asks_for_something_else_sees_no_more_of_it() {
        for (done, label) in [(1, Label::Paused), (3, Label::Working)] {
            let mut world = World::new();
            world.done(done, 1.0);
            world.label(label, 2.0);
            world.plan.user_begins();
            assert_eq!(world.seen(2.5), 0.0, "at once");
            world.label(Label::Working, 3.0);
            assert_eq!(world.seen(3.5), 0.0);
        }
    }

    #[test]
    fn what_they_say_meanwhile_may_be_about_it() {
        let mut world = World::new();
        world.plan.user_begins();
        assert_eq!(world.seen(LATER), 1.0, "the agent is at it");
        world.label(Label::Paused, 10.0);
        assert_eq!(world.seen(15.0), 1.0, "it was a stop");
        world.label(Label::Thinking, 16.0);
        assert_eq!(world.seen(16.0), 0.0, "it was something else");
    }

    #[test]
    fn it_is_back_when_the_agent_goes_on_with_it() {
        let mut world = World::new();
        world.label(Label::Listening, 1.0);
        world.plan.user_begins();
        world.label(Label::Working, 2.0);
        world.done(1, 3.0);
        assert_eq!([3.0, 3.15, LATER].map(|at| world.seen(at)), [0.0, 1.0, 1.0]);
        world.label(Label::Listening, 4.0);
        world.plan.go_on(steps(&["Find it", "Ask for it"]), 1, world.at(30.0));
        assert_eq!(
            [30.15, 38.0].map(|at| world.seen(at)),
            [1.0, 1.0],
            "it was gone, and has other parts"
        );
        assert_eq!(world.seen(38.8), 0.0, "nobody works on it");
    }

    #[test]
    fn a_list_with_nothing_done_is_another_one() {
        let mut world = World::new();
        assert!(world.plan.is_same(0), "the agent thinks again about its parts");
        world.done(1, 1.0);
        assert!(!world.plan.is_same(0) && world.plan.is_same(1));
        let mut world = World::new();
        world.plan.user_begins();
        assert!(!world.plan.is_same(0), "they asked for it once more");
        assert!(world.plan.is_same(1), "they said go on");
    }

    #[test]
    fn who_has_closed_it_does_not_see_it_again() {
        let mut world = World::new();
        world.plan.close();
        for at in 1..=3 {
            world.done(at, at as f64);
            assert_eq!(world.seen(at as f64 + 0.5), 0.0);
        }
        world.label(Label::Listening, 4.0);
        world.label(Label::Working, 5.0);
        assert_eq!(world.seen(5.5), 0.0);
    }

    #[test]
    fn it_waits_for_the_pointer() {
        let mut world = World::new();
        world.plan.point(true, world.at(1.0));
        world.done(3, 2.0);
        assert_eq!(world.seen(LATER), 1.0);
        world.plan.point(false, world.at(LATER));
        assert_eq!([3.0, 3.8].map(|at| world.seen(LATER + at)), [1.0, 0.0]);
    }
}
