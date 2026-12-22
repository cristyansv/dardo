//! What takes the pictures, as the rest of the crate knows it.

use std::time::Instant;

use crate::audience::End;
use crate::pixels::Planes;
use crate::plan::View;

pub(crate) trait Camera {
    type Pixels: Pixels;

    /// Shows that from now on, and waits until it does.
    fn show(&mut self, view: &View) -> Result<Live, Refused>;

    /// Asks for one picture of it. It comes back with `now`, to tell it from
    /// one that was asked for earlier.
    fn snap(&mut self, now: Instant);
}

pub(crate) trait Pixels {
    /// `None`: nobody can read them.
    fn read<T>(&self, read: impl FnOnce(Planes) -> T) -> Option<T>;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Live {
    /// A picture from before may be one of something else.
    pub since: Instant,
    /// Freefall's own windows are left out, also those that open later.
    pub hides_us: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Refused {
    /// The user does not let Freefall record the screen.
    NotAllowed,
    /// That app or display is not there.
    Gone,
    Failed,
}

impl From<Refused> for End {
    fn from(why: Refused) -> End {
        match why {
            Refused::NotAllowed => End::lost("Check Screen Recording permission", false),
            Refused::Gone | Refused::Failed => End::lost("Screen capture failed. Try reconnecting.", true),
        }
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use crate::pixels::testing::Drawing;

    impl Pixels for Drawing {
        fn read<T>(&self, read: impl FnOnce(Planes) -> T) -> Option<T> {
            self.reads.update(|reads| reads + 1);
            Some(read(self.planes()))
        }
    }

    /// Does what it is told at once, and remembers it.
    pub(crate) struct FakeCamera {
        pub now: Instant,
        pub refuses: Option<Refused>,
        pub hides_us: bool,
        pub shown: Vec<View>,
        pub asked: Vec<Instant>,
    }

    impl FakeCamera {
        pub fn new(now: Instant) -> FakeCamera {
            FakeCamera {
                now,
                refuses: None,
                hides_us: true,
                shown: Vec::new(),
                asked: Vec::new(),
            }
        }
    }

    impl Camera for FakeCamera {
        type Pixels = Drawing;

        fn show(&mut self, view: &View) -> Result<Live, Refused> {
            self.shown.push(view.clone());
            match self.refuses {
                Some(why) => Err(why),
                None => Ok(Live {
                    since: self.now,
                    hides_us: self.hides_us,
                }),
            }
        }

        fn snap(&mut self, now: Instant) {
            self.asked.push(now);
        }
    }
}
