//! The microphone while the user talks: for as long as they hold the keys, or
//! for as long as Live is on.

use std::future::pending;
use std::time::Duration;

use freefall_kernel::job::unless;
use freefall_protocol::media::RATE;
use freefall_voice::{Alarm, Heard, Samples, Watch};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::{Instant, sleep_until};

use crate::ports::Running;

/// Of what they say with the keys held, in samples: two minutes.
const KEPT: usize = 120 * RATE as usize;

pub struct Microphone {
    /// `None`: they have let go, and the last sound is on its way.
    open: Option<Running>,
    heard: UnboundedReceiver<Heard>,
    /// What they said so far. `None`: this is Live, which nobody says again.
    said: Option<Vec<i16>>,
    since: Instant,
    watch: Watch,
    is_shut: bool,
    hears: bool,
}

#[derive(Debug, PartialEq)]
pub enum News {
    /// It is open, and this is its name.
    Opened(String),
    /// What they say reaches it from now on.
    Hears,
    Sound {
        samples: Samples,
        /// How loud, from 0 to 1.
        level: f64,
        /// The first after a silence that was told.
        is_back: bool,
    },
    /// No sound comes from it.
    Silent,
    /// Nor will any, for as long as the lid is closed.
    Shut,
    /// They let go of the keys. This is what they said.
    Said(Vec<i16>),
    /// It does not hear any more. What they said until then still counts.
    Lost { why: String, said: Vec<i16> },
}

impl Microphone {
    pub fn new((open, heard): (Running, UnboundedReceiver<Heard>), is_live: bool) -> Microphone {
        Microphone {
            open: Some(open),
            heard,
            said: (!is_live).then(Vec::new),
            since: Instant::now(),
            watch: Watch::new(0.0),
            is_shut: false,
            hears: false,
        }
    }

    pub fn is_live(&self) -> bool {
        self.said.is_none()
    }

    /// It stays open for Live, and what it heard is for nobody.
    pub fn goes_live(&mut self) {
        self.said = None;
    }

    /// The user still talks to it.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// It is behind a closed lid, and waits until it hears again.
    pub fn is_shut(&self) -> bool {
        self.is_shut
    }

    /// What they say reaches it. A headset takes a moment for that each time
    /// that it opens.
    pub fn hears(&self) -> bool {
        self.hears
    }

    /// The last sound still comes, and then [`News::Said`].
    pub fn release(&mut self) {
        self.open = None;
    }

    pub async fn next(&mut self) -> News {
        loop {
            let look = self.watch.next().filter(|_| self.is_open() && !self.is_shut);
            let look = look.map(|at| self.since + Duration::from_secs_f64(at));
            let alarm = async {
                match look {
                    Some(at) => sleep_until(at).await,
                    None => pending().await,
                }
            };
            let heard = unless(alarm, self.heard.recv()).await;
            let now = self.since.elapsed().as_secs_f64();
            return match heard {
                Ok(Some(Heard::Opened(name))) => {
                    self.hears = false;
                    if std::mem::take(&mut self.is_shut) {
                        self.watch.knows(now);
                    }
                    News::Opened(name)
                }
                Ok(Some(Heard::Hears)) => {
                    self.hears = true;
                    News::Hears
                }
                Ok(Some(Heard::Shut)) => {
                    self.is_shut = true;
                    self.watch.knows(now);
                    News::Shut
                }
                Ok(Some(Heard::Sound { samples, level })) => {
                    self.is_shut = false;
                    if let Some(said) = &mut self.said {
                        let room = KEPT - said.len();
                        said.extend_from_slice(&samples[..samples.len().min(room)]);
                    }
                    let is_back = self.watch.heard(now);
                    News::Sound {
                        samples,
                        level,
                        is_back,
                    }
                }
                Ok(Some(Heard::Lost(why))) => self.lost(why),
                Ok(None) => News::Said(self.said.take().unwrap_or_default()),
                Err(()) => match self.watch.look(now) {
                    Some(Alarm::Silent) => News::Silent,
                    Some(Alarm::Dead) => self.lost("no sound comes from it".into()),
                    None => continue,
                },
            };
        }
    }

    fn lost(&mut self, why: String) -> News {
        let said = self.said.as_mut().map(std::mem::take).unwrap_or_default();
        News::Lost { why, said }
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

    use super::*;

    /// What a test says into it, and what is dropped when it closes.
    fn open(is_live: bool) -> (Microphone, UnboundedSender<Heard>, Rc<()>) {
        let (told, heard) = unbounded_channel();
        let device = Rc::new(());
        (
            Microphone::new((Box::new(device.clone()), heard), is_live),
            told,
            device,
        )
    }

    fn sound(samples: &[i16]) -> Heard {
        Heard::Sound {
            samples: samples.into(),
            level: 0.5,
        }
    }

    fn news(samples: &[i16], is_back: bool) -> News {
        News::Sound {
            samples: samples.into(),
            level: 0.5,
            is_back,
        }
    }

    fn lost(why: &str, said: &[i16]) -> News {
        News::Lost {
            why: why.into(),
            said: said.into(),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn what_was_on_its_way_comes_after_they_let_go() {
        let (mut microphone, told, device) = open(false);
        told.send(sound(&[1, 2])).unwrap();
        assert_eq!(microphone.next().await, news(&[1, 2], false));
        assert!(microphone.is_open() && !microphone.is_live());
        microphone.release();
        assert_eq!((microphone.is_open(), Rc::strong_count(&device)), (false, 1));
        told.send(sound(&[3])).unwrap();
        drop(told);
        assert_eq!(microphone.next().await, news(&[3], false));
        assert_eq!(microphone.next().await, News::Said(vec![1, 2, 3]));
    }

    #[tokio::test(start_paused = true)]
    async fn one_that_gives_no_sound_is_told_and_then_given_up() {
        let (mut microphone, told, _device) = open(true);
        let start = Instant::now();
        assert_eq!(microphone.next().await, News::Silent);
        assert_eq!(start.elapsed(), Duration::from_secs(2));
        told.send(sound(&[0])).unwrap();
        assert_eq!(microphone.next().await, news(&[0], true));
        assert_eq!(microphone.next().await, News::Silent);
        assert_eq!(microphone.next().await, lost("no sound comes from it", &[]));
        assert_eq!(start.elapsed(), Duration::from_secs(2 + 12));
    }

    #[tokio::test(start_paused = true)]
    async fn one_behind_a_closed_lid_is_kept_until_it_hears_again() {
        let (mut microphone, told, _device) = open(true);
        told.send(Heard::Shut).unwrap();
        assert_eq!(microphone.next().await, News::Shut);
        assert!(microphone.is_shut());
        let hour = sleep_until(Instant::now() + Duration::from_secs(3_600));
        assert_eq!(unless(hour, microphone.next()).await, Err(()), "all of it is said");
        told.send(sound(&[1])).unwrap();
        assert_eq!(microphone.next().await, news(&[1], true));
        assert!(!microphone.is_shut());
        // Another one in its place gives no sound either.
        told.send(Heard::Shut).unwrap();
        assert_eq!(microphone.next().await, News::Shut);
        told.send(Heard::Opened("headset".into())).unwrap();
        assert_eq!(microphone.next().await, News::Opened("headset".into()));
        assert!(!microphone.is_shut());
        let start = Instant::now();
        assert_eq!(microphone.next().await, lost("no sound comes from it", &[]));
        assert_eq!(start.elapsed(), Duration::from_secs(12));
    }

    #[tokio::test(start_paused = true)]
    async fn it_hears_once_it_says_so_each_time_that_it_opens() {
        let (mut microphone, told, _device) = open(true);
        assert!(!microphone.hears(), "it opens still");
        for name in ["AirPods", "desk"] {
            told.send(Heard::Opened(name.into())).unwrap();
            assert_eq!(microphone.next().await, News::Opened(name.into()));
            assert!(!microphone.hears());
            told.send(sound(&[0])).unwrap();
            assert_eq!(microphone.next().await, news(&[0], false));
            assert!(!microphone.hears(), "it may be nothing but zeros");
            told.send(Heard::Hears).unwrap();
            assert_eq!(microphone.next().await, News::Hears);
            assert!(microphone.hears());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_one_says_why() {
        let (mut microphone, told, _device) = open(true);
        told.send(Heard::Lost("it was unplugged".into())).unwrap();
        assert_eq!(microphone.next().await, lost("it was unplugged", &[]));
    }

    #[tokio::test(start_paused = true)]
    async fn what_they_said_before_it_was_lost_is_not() {
        let (mut microphone, told, _device) = open(false);
        told.send(sound(&[1, 2])).unwrap();
        told.send(Heard::Lost("it was unplugged".into())).unwrap();
        assert_eq!(microphone.next().await, news(&[1, 2], false));
        assert_eq!(microphone.next().await, lost("it was unplugged", &[1, 2]));
    }

    #[tokio::test(start_paused = true)]
    async fn of_a_long_speech_only_the_start_is_kept() {
        let (mut microphone, told, _device) = open(false);
        for _ in 0..3 {
            told.send(sound(&vec![1; KEPT / 2])).unwrap();
        }
        drop(told);
        for _ in 0..3 {
            assert!(matches!(microphone.next().await, News::Sound { samples, .. } if samples.len() == KEPT / 2));
        }
        assert!(matches!(microphone.next().await, News::Said(said) if said.len() == KEPT));
    }
}
