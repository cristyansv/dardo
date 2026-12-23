//! The parts of a long request, and what they add to it or to a shorter one:
//! how long the user sees the list of them.

use std::cmp::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_protocol::Label;

use crate::life::Life;
use crate::list::{DONE, List, Part, Step};
use crate::touch::Touch;

/// How long it stays when the agent leaves off before all of it is done: it
/// waits for a word of the user. The brain takes away what nobody goes on with.
const LEFT_OFF: Duration = Duration::from_secs(60);
/// Fewer parts than that are no list, unless the agent begins with one.
const LONG: usize = 3;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Plan {
    steps: Arc<[ToDo]>,
    /// So many of them, from the first one. The agent is at the next one.
    done: usize,
    /// They asked for more while the agent had no list: one sees only that.
    is_short: bool,
    since: Instant,
    /// So many were done before, until then.
    before: Option<(usize, Instant)>,
    /// What the agent does now.
    label: Label,
    /// The user has said something since it was shown.
    has_asked: bool,
    /// `None`: there is nothing to see of it.
    life: Option<Life>,
    /// By the user, who does not want to see it again.
    is_closed: bool,
}

/// One of the parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToDo {
    pub says: String,
    /// They asked for it while the agent was at something else.
    pub is_added: bool,
}

impl Plan {
    pub fn new(steps: Arc<[ToDo]>, done: usize, label: Label, now: Instant) -> Plan {
        let mut plan = Plan {
            is_short: is_short(&steps),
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
    /// with none, and can be what they add to one that is there.
    pub fn is_same(&self, done: usize) -> bool {
        done > 0 || (self.done == 0 && (!self.has_asked || self.life.is_some()))
    }

    /// The agent goes on with it, and it is there again.
    pub fn go_on(&mut self, steps: Arc<[ToDo]>, done: usize, now: Instant) {
        if done != self.done {
            self.before = Some((self.done, now));
        }
        // What one has seen of a list stays.
        self.is_short &= is_short(&steps);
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
            self.life = self.life(now);
        }
        self.stay(now);
    }

    /// Who wants something new has no use for one that is through. What they say
    /// may be what another one waits for.
    pub fn user_begins(&mut self) {
        self.has_asked = true;
        if self.is_through() {
            self.life = None;
        }
    }

    pub fn close(&mut self) {
        (self.life, self.is_closed) = (None, true);
    }

    /// `None`: there is nothing to see of it.
    pub fn list(&self, now: Instant) -> Option<List<'_>> {
        let steps = self.seen().map(|(n, step)| {
            let part = step.part(n, self.done);
            let was = self.before.map(|(done, until)| (step.part(n, done), until));
            let was = was.filter(|(was, _)| *was != part);
            Step {
                says: &step.says,
                part,
                was,
            }
        });
        Some(List {
            since: self.since,
            steps: steps.collect(),
            is_short: self.is_short,
            is_going_on: self.is_at_work() && self.label != Label::Asking,
            life: self.life(now)?,
            closes: Touch::DismissPlan,
        })
    }

    /// Whether the pointer is on it now.
    pub fn point(&mut self, is_on: bool, now: Instant) {
        if let Some(life) = &mut self.life {
            life.point(is_on, now);
        }
    }

    fn life(&self, now: Instant) -> Option<Life> {
        self.life.filter(|life| !life.is_gone(now))
    }

    /// Those that one sees, and the place of each.
    fn seen(&self) -> impl Iterator<Item = (usize, &ToDo)> {
        let steps = self.steps.iter().enumerate();
        steps.filter(|(_, step)| step.is_added || !self.is_short)
    }

    fn is_through(&self) -> bool {
        self.seen().all(|(n, _)| n < self.done)
    }

    fn is_at_work(&self) -> bool {
        !self.is_through() && !self.label.is_rest()
    }

    /// From now on, for as long as it is of use.
    fn stay(&mut self, now: Instant) {
        let lasts = match self.is_through() {
            true => Some(DONE),
            false => self.label.is_rest().then_some(LEFT_OFF),
        };
        if let Some(life) = &mut self.life {
            life.stay(lasts, now);
        }
    }
}

impl ToDo {
    /// How far it is at that place, when so many are done.
    fn part(&self, place: usize, done: usize) -> Part {
        match place.cmp(&done) {
            Ordering::Less => Part::Done,
            Ordering::Equal => Part::Now,
            Ordering::Greater if self.is_added => Part::Added,
            Ordering::Greater => Part::ToCome,
        }
    }
}

/// They asked for more, and what the agent is at is no list without that.
fn is_short(steps: &[ToDo]) -> bool {
    let added = steps.iter().filter(|step| step.is_added).count();
    added > 0 && steps.len() - added < LONG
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
            World::of(&["Find it", "Copy it", "Send it"])
        }

        fn of(parts: &[&str]) -> World {
            let start = Instant::now();
            let plan = Plan::new(steps(parts), 0, Label::Working, start);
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

        /// As it is while it is there.
        fn list(&self) -> List<'_> {
            self.plan.list(self.start).expect("one sees it")
        }

        /// Its parts, and how far each is.
        fn parts(&self) -> Vec<(&str, Part)> {
            let list = self.list();
            list.steps.iter().map(|step| (step.says, step.part)).collect()
        }

        fn go_on(&mut self, parts: &[&str], done: usize, seconds: f64) {
            assert!(self.plan.is_same(done));
            self.plan.go_on(steps(parts), done, self.at(seconds));
        }

        /// How much of it one sees then, from 0 to 1.
        fn seen(&self, seconds: f64) -> f64 {
            let now = self.at(seconds);
            self.plan.list(now).map_or(0.0, |list| list.life.opacity(now))
        }
    }

    /// `+`: they asked for that one while the agent was at something else.
    fn steps(steps: &[&str]) -> Arc<[ToDo]> {
        let step = |step: &&str| ToDo {
            says: step.trim_start_matches('+').into(),
            is_added: step.starts_with('+'),
        };
        steps.iter().map(step).collect()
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
            let seen: Vec<Part> = world.list().steps.iter().map(|step| step.part).collect();
            assert_eq!(seen, parts);
        }
    }

    #[test]
    fn it_knows_how_far_each_part_was_before() {
        use Part::{Done, Now, ToCome};
        let mut world = World::new();
        let was = |world: &World| world.list().steps.iter().map(|step| step.was).collect::<Vec<_>>();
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
            assert_eq!(world.list().is_going_on, goes_on, "{label:?}");
        }
        world.label(Label::Working, 2.0);
        world.done(3, 3.0);
        assert!(!world.list().is_going_on, "all of it is done");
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
                [70.0, 70.4, 70.8].map(|at| world.seen(at)),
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
        world.label(Label::Working, 70.4);
        assert_eq!(
            [70.4, 70.475, LATER].map(|at| world.seen(at)),
            [0.5, 1.0, 1.0],
            "it comes back from there"
        );
        world.label(Label::Listening, 80.0);
        world.label(Label::Working, 150.0);
        assert_eq!(world.seen(150.0), 0.0, "what is gone does not come by itself");
    }

    #[test]
    fn who_asks_for_something_else_sees_no_more_of_what_is_through() {
        let mut world = World::new();
        world.done(3, 1.0);
        world.plan.user_begins();
        assert_eq!(world.seen(1.5), 0.0, "at once");
        world.label(Label::Working, 2.0);
        assert_eq!(world.seen(2.5), 0.0);
    }

    #[test]
    fn what_they_say_may_be_what_it_waits_for() {
        let mut world = World::new();
        world.done(1, 1.0);
        world.label(Label::Listening, 2.0);
        world.plan.user_begins();
        assert_eq!(world.seen(30.0), 1.0);
        world.label(Label::Thinking, 30.0);
        assert_eq!(world.seen(LATER), 1.0);
    }

    /// They add something before any of it is done.
    #[test]
    fn it_does_not_come_anew_with_what_they_add() {
        let mut world = World::new();
        world.plan.user_begins();
        assert!(world.plan.is_same(0));
        world.plan.go_on(
            steps(&["Find it", "Copy it", "Send it", "Make it dark"]),
            0,
            world.at(5.0),
        );
        assert_eq!((world.seen(5.0), world.list().steps.len()), (1.0, 4));
    }

    #[test]
    fn it_is_back_when_the_agent_goes_on_with_it() {
        let mut world = World::new();
        world.label(Label::Listening, 1.0);
        world.label(Label::Working, 70.0);
        world.done(1, 71.0);
        assert_eq!([71.0, 71.15, LATER].map(|at| world.seen(at)), [0.0, 1.0, 1.0]);
        world.label(Label::Listening, 80.0);
        world.plan.go_on(steps(&["Find it", "Ask for it"]), 1, world.at(150.0));
        assert_eq!(
            [150.15, 210.0].map(|at| world.seen(at)),
            [1.0, 1.0],
            "it was gone, and has other parts"
        );
        assert_eq!(world.seen(210.8), 0.0, "nobody works on it");
    }

    #[test]
    fn a_list_with_nothing_done_is_another_one() {
        let mut world = World::new();
        assert!(world.plan.is_same(0), "the agent thinks again about its parts");
        world.done(1, 1.0);
        assert!(!world.plan.is_same(0) && world.plan.is_same(1));
        let mut world = World::new();
        world.plan.close();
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

    #[test]
    fn what_they_add_to_a_list_waits_on_it() {
        use Part::{Added, Done, Now, ToCome};
        let mut world = World::new();
        world.done(1, 1.0);
        world.go_on(&["Find it", "Copy it", "Send it", "+Book the court"], 1, 2.0);
        assert!(!world.list().is_short);
        let court = "Book the court";
        assert_eq!(
            world.parts(),
            [("Find it", Done), ("Copy it", Now), ("Send it", ToCome), (court, Added)]
        );
        world.done(3, 3.0);
        assert_eq!(world.parts()[3], (court, Now), "it is its turn");
        assert_eq!(world.list().steps[3].was, Some((Added, world.at(3.0))));
    }

    #[test]
    fn what_they_add_to_something_shorter_is_all_one_sees() {
        use Part::{Added, Done, Now};
        let mut world = World::of(&["Write to Ana", "+Book the court"]);
        let (court, bill) = ("Book the court", "Find the invoice");
        assert!(world.list().is_short);
        assert_eq!(world.parts(), [(court, Added)]);
        world.go_on(&["Write to Ana", "+Book the court", "+Find the invoice"], 0, 1.0);
        assert_eq!(world.parts(), [(court, Added), (bill, Added)]);
        world.done(1, 2.0);
        assert_eq!(world.parts(), [(court, Now), (bill, Added)]);
        world.done(2, 3.0);
        assert_eq!(
            (world.parts(), world.seen(LATER)),
            (vec![(court, Done), (bill, Now)], 1.0)
        );
        world.done(3, 10.0);
        assert_eq!([14.0, 14.8].map(|at| world.seen(at)), [1.0, 0.0]);
    }

    /// The agent goes on with something that nobody sees on it.
    #[test]
    fn it_goes_once_all_that_one_sees_of_it_is_done() {
        let mut world = World::of(&["Write to Ana", "+Book the court"]);
        world.go_on(&["Write to Ana", "+Book the court", "Close the page"], 2, 10.0);
        assert_eq!(world.parts(), [("Book the court", Part::Done)]);
        assert_eq!([14.0, 14.8].map(|at| world.seen(at)), [1.0, 0.0]);
    }

    #[test]
    fn a_list_of_the_agent_is_never_short() {
        // It wrote down two parts by itself, and they saw them.
        let mut world = World::of(&["Open the cards", "Pay it"]);
        world.go_on(&["Open the cards", "Pay it", "+Make it dark"], 0, 1.0);
        assert_eq!((world.list().is_short, world.parts().len()), (false, 3));
        // What they added turns out to be long.
        let mut world = World::of(&["Write to Ana", "+Book the court"]);
        world.go_on(&["Write to Ana", "Open the club", "Take the court", "Pay it"], 1, 1.0);
        assert_eq!((world.list().is_short, world.parts().len()), (false, 4));
    }
}
