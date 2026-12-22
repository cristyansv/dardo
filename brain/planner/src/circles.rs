//! Notice a model that goes round in circles: it opens a menu, closes it and
//! opens it again. It may write as many replies as a request takes, so nothing
//! else would end that.

use std::collections::VecDeque;
use std::rc::Rc;

use freefall_kernel::Frame;
use freefall_kernel::job::off_thread;
use freefall_picture::Gray;

/// So many of the last replies are looked through: a circle of eight, twice.
const KEPT: usize = 16;
/// A pixel changed by more levels than a JPEG changes on its own.
const VISIBLY: u8 = 24;
/// So much of a screen changes by itself: a clock, a caret.
const BY_ITSELF: f64 = 0.0005;

/// For the model, when it is [`Round::Again`].
pub const AGAIN: &str = "You did exactly the same on the same screen before, and it did not get you there. Do \
                         something different, or say what is blocking you.";

/// What a reply is, next to the ones before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Round {
    /// Nothing like it, as far as anybody remembers.
    New,
    /// The same, on a screen that looks the same.
    Again,
    /// For the third time.
    Stuck,
}

#[derive(Debug, Default)]
pub struct Circles {
    /// What was done, and on which screen. There may have been none to see.
    done: VecDeque<(String, Option<Rc<Frame>>)>,
}

impl Circles {
    /// A reply ended. `did`: its lines, of which one acts at least.
    pub async fn turn(&mut self, did: String, on: Option<Rc<Frame>>) -> Round {
        let mut before = 0;
        for (_, then) in self.done.iter().filter(|(what, _)| *what == did) {
            before += usize::from(look_the_same(then.as_ref(), on.as_ref()).await);
        }
        self.done.push_back((did, on));
        if self.done.len() > KEPT {
            self.done.pop_front();
        }
        match before {
            0 => Round::New,
            1 => Round::Again,
            _ => Round::Stuck,
        }
    }
}

async fn look_the_same(then: Option<&Rc<Frame>>, now: Option<&Rc<Frame>>) -> bool {
    let (Some(then), Some(now)) = (then, now) else {
        return then.is_none() && now.is_none();
    };
    if then.jpeg == now.jpeg {
        return true;
    }
    let (then, now) = (then.jpeg.clone(), now.jpeg.clone());
    off_thread(move || match (Gray::from_jpeg(&then), Gray::from_jpeg(&now)) {
        (Ok(then), Ok(now)) => {
            let is_as_large = (then.width, then.height) == (now.width, now.height);
            is_as_large && then.changed(&now, then.whole(), VISIBLY) <= BY_ITSELF
        }
        _ => false,
    })
    .await
}

#[cfg(test)]
mod tests {
    use freefall_picture::Area;

    use super::Round::{Again, New, Stuck};
    use super::*;
    use crate::testing::{HEIGHT, WIDTH, screen};

    /// With a white square of so many pixels to each side.
    fn with(size: usize) -> Option<Rc<Frame>> {
        let white = Area::within(300, 200, size as i64, size as i64, WIDTH as usize, HEIGHT as usize);
        Some(Rc::new(screen(1, 0.0, white)))
    }

    async fn rounds(replies: impl IntoIterator<Item = (&str, Option<Rc<Frame>>)>) -> Vec<Round> {
        let mut circles = Circles::default();
        let mut rounds = vec![];
        for (did, on) in replies {
            rounds.push(circles.turn(did.into(), on).await);
        }
        rounds
    }

    #[tokio::test]
    async fn a_menu_that_opens_and_closes_is_a_circle() {
        let (menu, none) = (with(200), with(0));
        let opens = || ("click 1 1", none.clone());
        let closes = || ("press escape", menu.clone());
        let replies = [opens(), closes(), opens(), closes(), opens()];
        assert_eq!(rounds(replies).await, [New, New, Again, Again, Stuck]);
    }

    #[tokio::test]
    async fn the_same_on_another_screen_gets_somewhere() {
        let pages = [100, 150, 200, 250, 300].map(|size| ("scroll 1 1 down", with(size)));
        assert_eq!(rounds(pages).await, [New; 5]);
    }

    #[tokio::test]
    async fn a_clock_does_not_make_it_another_screen() {
        // 15 pixels to each side are less than a thousandth of this screen.
        let replies = [with(0), with(15), with(0)].map(|on| ("click 1 1", on));
        assert_eq!(rounds(replies).await, [New, Again, Stuck]);
    }

    #[tokio::test]
    async fn without_a_picture_only_the_lines_count() {
        let blind = || ("press tab", None);
        assert_eq!(
            rounds([blind(), ("press tab", with(0)), blind()]).await,
            [New, New, Again]
        );
    }

    #[tokio::test]
    async fn what_was_long_ago_is_forgotten() {
        let others: Vec<String> = (0..KEPT).map(|n| format!("click {n} 1")).collect();
        let first = ("press tab", None);
        let replies = [first.clone()].into_iter();
        let replies = replies
            .chain(others.iter().map(|line| (line.as_str(), None)))
            .chain([first]);
        assert_eq!(rounds(replies).await.last(), Some(&New));
    }
}
