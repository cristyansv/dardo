//! The other apps that use a microphone, as on a call, and which of them
//! counts by now.

use std::time::Duration;

use tokio::time::Instant;

/// Shorter is no use of one: an app only tries it.
const BEGINS: Duration = Duration::from_millis(500);
/// An app that changes to another one uses none for a moment.
const ENDS: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
pub struct Others {
    /// Who began first is the first.
    users: Vec<User>,
    /// Somebody has told of them.
    is_known: bool,
}

#[derive(Debug)]
struct User {
    name: String,
    /// It has one open, or none, since then.
    is_there: bool,
    since: Instant,
    /// For so long that it counts, or for so short a time that it still does.
    counts: bool,
    /// The user wants to be heard as long as it has one.
    is_let: bool,
}

impl Others {
    /// These have one open now, and nobody else.
    pub fn are(&mut self, names: Vec<String>, at: Instant) {
        self.look(at);
        // Whoever is there from the start may have been for long.
        let is_first = !std::mem::replace(&mut self.is_known, true);
        for user in &mut self.users {
            let is_there = names.contains(&user.name);
            if is_there != user.is_there {
                (user.is_there, user.since) = (is_there, at);
            }
        }
        for name in names {
            if !self.users.iter().any(|user| user.name == name) {
                self.users.push(User {
                    name,
                    is_there: true,
                    since: at,
                    counts: is_first,
                    is_let: false,
                });
            }
        }
        self.look(at);
    }

    /// Time has gone by.
    pub fn look(&mut self, at: Instant) {
        for user in &mut self.users {
            if user.changes().is_some_and(|then| then <= at) {
                user.counts = user.is_there;
            }
        }
        self.users.retain(|user| user.is_there || user.counts);
    }

    /// When to look again, if nobody tells anything before.
    pub fn next(&self) -> Option<Instant> {
        self.users.iter().filter_map(User::changes).min()
    }

    /// Whom what they say is for.
    pub fn first(&self) -> Option<&str> {
        let mut count = self.users.iter().filter(|user| user.counts && !user.is_let);
        count.next().map(|user| user.name.as_str())
    }

    /// They want to be heard all the same, until each of these has stopped.
    pub fn let_be(&mut self) {
        for user in self.users.iter_mut().filter(|user| user.counts) {
            user.is_let = true;
        }
    }
}

impl User {
    /// When it begins or ceases to count, if it goes on like this.
    fn changes(&self) -> Option<Instant> {
        let sure = if self.is_there { BEGINS } else { ENDS };
        (self.is_there != self.counts).then(|| self.since + sure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Told in milliseconds from a start. Nobody has one open then.
    struct World {
        others: Others,
        start: Instant,
    }

    impl World {
        fn new() -> World {
            let start = Instant::now();
            let mut others = Others::default();
            others.are(vec![], start);
            World { others, start }
        }

        fn at(&self, ms: u64) -> Instant {
            self.start + Duration::from_millis(ms)
        }

        fn are(&mut self, ms: u64, names: &[&str]) {
            let names = names.iter().map(|name| name.to_string()).collect();
            self.others.are(names, self.at(ms));
        }

        /// Empty: none.
        fn first(&mut self, ms: u64) -> String {
            self.others.look(self.at(ms));
            self.others.first().unwrap_or_default().into()
        }

        /// In so many milliseconds from the start.
        fn next(&self) -> Option<u128> {
            Some(self.others.next()?.duration_since(self.start).as_millis())
        }
    }

    #[test]
    fn it_counts_once_it_has_one_for_a_while() {
        let mut world = World::new();
        assert_eq!((world.next(), &*world.first(1000)), (None, ""));
        world.are(1000, &["Zoom"]);
        assert_eq!((world.next(), &*world.first(1499)), (Some(1500), ""));
        assert_eq!(world.first(1500), "Zoom");
        world.are(9000, &["Zoom"]);
        assert_eq!((&*world.first(9000), world.next()), ("Zoom", None), "it goes on");
    }

    #[test]
    fn a_try_is_none_however_often_it_comes() {
        let mut world = World::new();
        for ms in [0, 500, 1000] {
            world.are(ms, &["Zoom"]);
            assert_eq!(world.first(ms + 400), "");
            world.are(ms + 400, &[]);
            assert_eq!((world.next(), &*world.first(ms + 499)), (None, ""));
        }
    }

    #[test]
    fn it_counts_for_a_moment_after_it_has_stopped() {
        let mut world = World::new();
        world.are(0, &["Zoom"]);
        assert_eq!(world.first(600), "Zoom");
        world.are(10_000, &[]);
        assert_eq!((&*world.first(10_999), world.next()), ("Zoom", Some(11_000)));
        // It has another one now.
        world.are(10_999, &["Zoom"]);
        assert_eq!((&*world.first(20_000), world.next()), ("Zoom", None));
        world.are(20_000, &[]);
        assert_eq!((&*world.first(21_000), world.next()), ("", None));
    }

    #[test]
    fn whoever_has_one_from_the_start_counts_at_once() {
        let start = Instant::now();
        let mut others = Others::default();
        others.are(vec!["Zoom".into()], start);
        assert_eq!((others.first(), others.next()), (Some("Zoom"), None));
        others.are(vec!["Zoom".into(), "Dictation".into()], start);
        others.let_be();
        assert_eq!(others.first(), None, "only the first time");
    }

    #[test]
    fn the_first_of_many_is_told_until_all_have_stopped() {
        let mut world = World::new();
        world.are(0, &["Zoom"]);
        world.are(100, &["Dictation", "Zoom"]);
        assert_eq!(world.first(5000), "Zoom");
        world.are(5000, &["Dictation"]);
        assert_eq!(world.first(6000), "Dictation");
        world.are(6000, &[]);
        assert_eq!(world.first(7000), "");
    }

    #[test]
    fn they_are_heard_all_the_same_until_it_has_stopped() {
        let mut world = World::new();
        world.are(0, &["Zoom"]);
        assert_eq!(world.first(500), "Zoom");
        world.others.let_be();
        assert_eq!(world.first(600), "");
        // It changes to another one.
        world.are(1000, &[]);
        world.are(1500, &["Zoom"]);
        assert_eq!((&*world.first(9000), world.next()), ("", None));
        world.are(9000, &["Zoom", "Dictation"]);
        assert_eq!(world.first(9500), "Dictation", "that is somebody else");
        world.are(10_000, &["Dictation"]);
        world.are(12_000, &["Dictation", "Zoom"]);
        world.are(13_000, &["Zoom"]);
        assert_eq!(world.first(14_000), "Zoom", "that is the next call");
    }
}
