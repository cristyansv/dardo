//! Plays the voice of the agent as it comes. On a thread of its own: a speaker
//! takes its time to start, and an answer can come faster than it is spoken.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use freefall_protocol::media::RATE;

use crate::ring::Ring;
use crate::speaker::Speaker;

/// Half a second, or a little more: the thread wakes up twice in that time
/// while there is more to play.
const ROOM: usize = RATE as usize / 2;

/// How long the speaker runs with nothing to play. An answer comes in pieces,
/// and starting again between two of them would be heard as a pause.
const LINGER: Duration = Duration::from_secs(1);

/// The speaker takes sound in slices, which are shorter than this.
const SLICE: Duration = Duration::from_millis(20);

/// Nothing runs while nothing plays. Dropped, it is silent at once.
pub struct Player {
    orders: Sender<Order>,
}

enum Order {
    Play(Vec<i16>),
    Flush,
}

impl Player {
    pub fn new() -> Player {
        let (orders, todo) = channel();
        let work = move || {
            let ring = Arc::new(Ring::new(ROOM));
            Playing::new(Speaker::new(ring.clone()), ring).work(&todo);
        };
        // Without a thread there is no voice, and everything else works.
        let _ = thread::Builder::new().name("voice".into()).spawn(work);
        Player { orders }
    }

    /// 24 kHz, one channel. It comes after what is still to be played.
    pub fn play(&self, sound: &[i16]) {
        let _ = self.orders.send(Order::Play(sound.into()));
    }

    /// The user speaks: what was not played yet is not heard any more.
    pub fn flush(&self) {
        let _ = self.orders.send(Order::Flush);
    }
}

impl Default for Player {
    fn default() -> Player {
        Player::new()
    }
}

/// Plays what is in the ring while it is on, and silence when that is empty.
pub trait Output {
    fn start(&mut self) -> Result<(), String>;
    /// When it returns, nobody reads the ring.
    fn stop(&mut self);
}

struct Playing<O> {
    output: O,
    ring: Arc<Ring>,
    /// What the ring has no room for yet.
    waiting: VecDeque<i16>,
    is_on: bool,
    /// Since when there is nothing to play.
    quiet: Option<Instant>,
}

impl<O: Output> Playing<O> {
    fn new(output: O, ring: Arc<Ring>) -> Playing<O> {
        Playing {
            output,
            ring,
            waiting: VecDeque::new(),
            is_on: false,
            quiet: None,
        }
    }

    fn work(mut self, orders: &Receiver<Order>) {
        let mut wait = None;
        loop {
            let order = match wait {
                Some(wait) => orders.recv_timeout(wait),
                None => orders.recv().map_err(RecvTimeoutError::from),
            };
            match order {
                Ok(Order::Play(sound)) => self.waiting.extend(sound),
                Ok(Order::Flush) => self.flush(),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            wait = self.turn(Instant::now());
        }
        self.stop();
    }

    fn flush(&mut self) {
        self.stop();
        self.ring.clear();
    }

    /// Does what is due. How long until something is again, if there is no
    /// order before.
    fn turn(&mut self, now: Instant) -> Option<Duration> {
        let waiting = &mut self.waiting;
        let sound = std::iter::from_fn(|| waiting.pop_front());
        self.ring.write(sound.map(|sample| f32::from(sample) / 32_768.0));
        let ready = self.ring.waiting();
        if ready > 0 {
            self.quiet = None;
            if !self.is_on && self.output.start().is_err() {
                // There is nothing to play it on now. The next piece tries
                // again.
                self.flush();
                return None;
            }
            self.is_on = true;
            let played = if self.waiting.is_empty() { ready } else { ready / 2 };
            return Some(Duration::from_secs(1) * played as u32 / RATE + SLICE);
        }
        if !self.is_on {
            return None;
        }
        let quiet = now - *self.quiet.get_or_insert(now);
        if quiet >= LINGER {
            self.stop();
            return None;
        }
        Some(LINGER - quiet)
    }

    fn stop(&mut self) {
        if std::mem::take(&mut self.is_on) {
            self.output.stop();
        }
        self.quiet = None;
        // A long answer took a lot of room.
        self.waiting = VecDeque::new();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    /// A speaker that a test hears.
    #[derive(Clone, Default)]
    struct Fake {
        is_broken: bool,
        done: Rc<RefCell<Vec<&'static str>>>,
    }

    impl Output for Fake {
        fn start(&mut self) -> Result<(), String> {
            self.done.borrow_mut().push("start");
            if self.is_broken {
                Err("there is no speaker".into())
            } else {
                Ok(())
            }
        }

        fn stop(&mut self) {
            self.done.borrow_mut().push("stop");
        }
    }

    impl Playing<Fake> {
        fn with(fake: Fake) -> Playing<Fake> {
            Playing::new(fake, Arc::new(Ring::new(ROOM)))
        }

        fn play(&mut self, sound: impl IntoIterator<Item = i16>, now: Instant) -> Option<Duration> {
            self.waiting.extend(sound);
            self.turn(now)
        }

        /// What the speaker takes in that time.
        fn heard(&self, time: Duration) -> Vec<i16> {
            let mut sound = vec![0.0; (time.as_secs_f64() * f64::from(RATE)).round() as usize];
            let count = self.ring.read(&mut sound);
            sound[..count].iter().map(|sample| (sample * 32_768.0) as i16).collect()
        }

        fn done(&self) -> Vec<&'static str> {
            self.output.done.take()
        }
    }

    const LONG: Duration = Duration::from_secs(9);

    #[test]
    fn it_speaks_with_the_first_piece() {
        let now = Instant::now();
        let mut voice = Playing::with(Fake::default());
        assert_eq!(voice.turn(now), None, "nothing to do until something comes");
        assert!(voice.play(1..=3, now).is_some());
        assert!(voice.play(4..=6, now).is_some());
        assert_eq!(voice.done(), ["start"]);
        assert_eq!(voice.heard(LONG), [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn an_answer_that_comes_at_once_is_spoken_without_a_gap() {
        let answer: Vec<i16> = (0..5 * RATE).map(|at| (at % 30_000) as i16).collect();
        let mut now = Instant::now();
        let mut voice = Playing::with(Fake::default());
        let mut heard = Vec::new();
        let mut wait = voice.play(answer.iter().copied(), now);
        let mut turns = 0;
        while heard.len() < answer.len() {
            let time = wait.expect("there is more to play");
            now += time;
            let sound = voice.heard(time);
            let is_over = heard.len() + sound.len() == answer.len();
            assert!(
                is_over || sound.len() == (time.as_secs_f64() * f64::from(RATE)).round() as usize,
                "a gap"
            );
            heard.extend(sound);
            wait = voice.turn(now);
            turns += 1;
        }
        assert!(heard == answer);
        assert!(turns < 20, "{turns}");
        assert_eq!(voice.done(), ["start"]);
    }

    #[test]
    fn when_the_user_speaks_it_stops_and_the_next_answer_is_heard() {
        let now = Instant::now();
        let mut voice = Playing::with(Fake::default());
        voice.play(std::iter::repeat_n(1, 100_000), now);
        voice.heard(Duration::from_millis(100));
        voice.flush();
        assert_eq!(voice.done(), ["start", "stop"]);
        assert_eq!(voice.turn(now), None);
        assert!(voice.heard(LONG).is_empty());
        voice.play([7; 5], now);
        assert_eq!((voice.done(), voice.heard(LONG)), (vec!["start"], vec![7; 5]));
        voice.flush();
        voice.flush();
        assert_eq!(voice.done(), ["stop"], "once is enough");
    }

    #[test]
    fn nothing_runs_while_nothing_plays() {
        let mut now = Instant::now();
        let mut voice = Playing::with(Fake::default());
        let played = voice.play([1; 2_400], now).unwrap();
        assert_eq!(played, Duration::from_millis(100) + SLICE);
        now += played;
        voice.heard(played);
        assert_eq!(voice.turn(now), Some(LINGER));
        now += LINGER / 2;
        assert_eq!(voice.turn(now), Some(LINGER / 2));
        assert_eq!(voice.done(), ["start"]);
        now += LINGER / 2;
        assert_eq!((voice.turn(now), voice.done()), (None, vec!["stop"]));
    }

    #[test]
    fn it_goes_on_over_a_pause_between_two_pieces() {
        let mut now = Instant::now();
        let mut voice = Playing::with(Fake::default());
        for _ in 0..3 {
            now += voice.play([1; 2_400], now).unwrap();
            assert_eq!(voice.heard(LONG).len(), 2_400);
            assert_eq!(voice.turn(now), Some(LINGER), "each pause counts from its start");
            now += LINGER / 10 * 9;
        }
        assert_eq!(voice.done(), ["start"]);
    }

    #[test]
    fn without_a_speaker_nothing_piles_up() {
        let now = Instant::now();
        let mut voice = Playing::with(Fake {
            is_broken: true,
            ..Fake::default()
        });
        for _ in 0..2 {
            assert_eq!(voice.play([1; 50_000], now), None);
            assert!(voice.waiting.is_empty() && voice.ring.waiting() == 0);
        }
        assert_eq!(voice.done(), ["start", "start"], "there may be one by now");
        voice.output.is_broken = false;
        voice.play([1; 5], now);
        assert_eq!(voice.heard(LONG), [1; 5]);
    }
}
