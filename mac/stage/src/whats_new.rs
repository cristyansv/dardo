//! What is new, for the user to try: how long they see the list of it.

use std::iter::once;
use std::time::Instant;

use crate::life::Life;
use crate::list::{DONE, List, Part, Step};
use crate::touch::Touch;

/// Something that a version of Freefall brings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhatsNew {
    pub title: String,
    /// What the user can say to try it, and whether they have.
    pub tries: Vec<(String, bool)>,
}

/// As they see it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ToTry {
    title: String,
    /// What they can say, and when it was known that they have.
    tries: Vec<(String, Option<Instant>)>,
    since: Instant,
    /// `None`: there is nothing to see of it.
    life: Option<Life>,
    /// By the user, who does not want to see it again.
    is_closed: bool,
}

impl ToTry {
    pub fn new(new: &WhatsNew, now: Instant) -> ToTry {
        let mut to_try = ToTry {
            title: new.title.clone(),
            tries: new.tries.iter().map(|(says, _)| (says.clone(), None)).collect(),
            since: now,
            life: None,
            is_closed: false,
        };
        to_try.go_on(new, now);
        to_try
    }

    /// Whatever they have tried of it since.
    pub fn is_same(&self, new: &WhatsNew) -> bool {
        let (says, new_says) = (
            self.tries.iter().map(|(says, _)| says),
            new.tries.iter().map(|(says, _)| says),
        );
        self.title == new.title && says.eq(new_says)
    }

    /// They can try it now, and have tried so much of it. It stays until that is
    /// all.
    pub fn go_on(&mut self, new: &WhatsNew, now: Instant) {
        if self.is_closed || self.is_all_tried() {
            return;
        }
        for ((_, tried), (_, is_tried)) in self.tries.iter_mut().zip(&new.tries) {
            if *is_tried {
                tried.get_or_insert(now);
            }
        }
        let is_all_tried = self.is_all_tried();
        let life = self.life.get_or_insert(Life::open(now));
        if is_all_tried {
            life.stay(Some(DONE), now);
        }
    }

    /// They cannot try it now.
    pub fn wait(&mut self) {
        self.life = None;
    }

    pub fn close(&mut self) {
        (self.life, self.is_closed) = (None, true);
    }

    /// Whether the pointer is on it now.
    pub fn point(&mut self, is_on: bool, now: Instant) {
        if let Some(life) = &mut self.life {
            life.point(is_on, now);
        }
    }

    /// `None`: there is nothing to see of it.
    pub fn list(&self, now: Instant) -> Option<List<'_>> {
        let title = Step {
            says: &self.title,
            part: Part::Title,
            was: None,
        };
        let tries = self.tries.iter().map(|(says, tried)| Step {
            says,
            part: if tried.is_some() { Part::Done } else { Part::ToCome },
            was: tried.map(|at| (Part::ToCome, at)),
        });
        Some(List {
            since: self.since,
            steps: once(title).chain(tries).collect(),
            is_short: false,
            is_going_on: false,
            life: self.life.filter(|life| !life.is_gone(now))?,
            closes: Touch::DismissWhatsNew,
        })
    }

    fn is_all_tried(&self) -> bool {
        self.tries.iter().all(|(_, tried)| tried.is_some())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const LATER: f64 = 3600.0;

    struct World {
        to_try: ToTry,
        start: Instant,
    }

    fn numbers(tried: [bool; 2]) -> WhatsNew {
        let says = ["Say “one”", "Say “two”"].map(String::from);
        WhatsNew {
            title: "New: tabs have numbers".into(),
            tries: says.into_iter().zip(tried).collect(),
        }
    }

    impl World {
        fn new() -> World {
            let start = Instant::now();
            World {
                to_try: ToTry::new(&numbers([false; 2]), start),
                start,
            }
        }

        fn at(&self, seconds: f64) -> Instant {
            self.start + Duration::from_secs_f64(seconds)
        }

        fn tried(&mut self, tried: [bool; 2], seconds: f64) {
            self.to_try.go_on(&numbers(tried), self.at(seconds));
        }

        /// How much of it one sees then, from 0 to 1.
        fn seen(&self, seconds: f64) -> f64 {
            let now = self.at(seconds);
            self.to_try.list(now).map_or(0.0, |list| list.life.opacity(now))
        }

        fn parts(&self) -> Vec<Part> {
            let list = self.to_try.list(self.start).unwrap();
            list.steps.iter().map(|step| step.part).collect()
        }
    }

    #[test]
    fn it_stays_until_they_have_tried_all_of_it_in_any_order() {
        use Part::{Done, Title, ToCome};
        let mut world = World::new();
        assert_eq!((world.parts(), world.seen(LATER)), (vec![Title, ToCome, ToCome], 1.0));
        world.tried([false, true], 10.0);
        assert_eq!((world.parts(), world.seen(LATER)), (vec![Title, ToCome, Done], 1.0));
        let was = world.to_try.list(world.at(10.0)).unwrap().steps[2].was;
        assert_eq!(was, Some((ToCome, world.at(10.0))));
        world.tried([true, true], 20.0);
        assert_eq!([24.0, 24.4, 24.8].map(|at| world.seen(at)), [1.0, 0.5, 0.0]);
        world.tried([true, true], 30.0);
        assert_eq!(world.seen(30.5), 0.0, "it does not come back");
    }

    #[test]
    fn it_waits_while_nobody_can_try_it() {
        let mut world = World::new();
        world.tried([true, false], 1.0);
        world.to_try.wait();
        assert_eq!(world.seen(2.0), 0.0);
        world.tried([true, false], 3.0);
        assert_eq!([3.0, 3.15, LATER].map(|at| world.seen(at)), [0.0, 1.0, 1.0]);
        assert_eq!(world.parts()[1], Part::Done);
    }

    #[test]
    fn who_has_closed_it_does_not_see_it_again() {
        let mut world = World::new();
        world.to_try.close();
        world.tried([true, false], 1.0);
        world.to_try.wait();
        world.tried([true, false], 2.0);
        assert_eq!(world.seen(2.5), 0.0);
    }

    #[test]
    fn it_is_the_same_whatever_they_have_tried() {
        let world = World::new();
        assert!(world.to_try.is_same(&numbers([true, false])));
        let another = WhatsNew {
            title: "New: another thing".into(),
            ..numbers([false; 2])
        };
        assert!(!world.to_try.is_same(&another));
        let mut in_spanish = numbers([false; 2]);
        in_spanish.tries[0].0 = "Di «uno»".into();
        assert!(!world.to_try.is_same(&in_spanish));
    }

    #[test]
    fn it_waits_for_the_pointer() {
        let mut world = World::new();
        world.to_try.point(true, world.at(1.0));
        world.tried([true, true], 2.0);
        assert_eq!(world.seen(LATER), 1.0);
        world.to_try.point(false, world.at(LATER));
        assert_eq!([3.0, 3.8].map(|at| world.seen(LATER + at)), [1.0, 0.0]);
    }
}
