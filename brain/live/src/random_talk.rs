//! Random conversations, against the whole of Live. However the user pauses,
//! goes on and stops, and the internet goes and comes back: what they say is
//! done once, and after a stop not at all.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::online::Online;
use freefall_kernel::phrases::Phrases;
use freefall_kernel::speech::Samples;
use freefall_kernel::{Conversation, Frame, Job, ModelError, Recognizer, SpeechError, StreamTiming};
use futures_util::StreamExt;
use futures_util::future::{LocalBoxFuture, ready};
use futures_util::stream::{LocalBoxStream, iter};
use tokio::task::LocalSet;
use tokio::time::sleep;

use crate::desk::Ordered;
use crate::testing::{World, quiet};
use crate::{Live, Parts};

const CONVERSATIONS: u64 = 12;
const SENTENCES: usize = 10;

/// It falls the same way each time.
#[derive(Clone)]
struct Dice(Rc<Cell<u64>>);

impl Dice {
    fn roll(&self, below: u64) -> u64 {
        let last = self.0.get();
        let next = last
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0.set(next);
        (next >> 33) % below
    }

    async fn wait(&self, up_to_ms: u64) {
        sleep(Duration::from_millis(self.roll(up_to_ms))).await;
    }
}

/// The words of a sentence are its number, and the sound is as loud as that.
const LOUD: i16 = 4000;

fn sentence(n: usize, ms: usize) -> Vec<i16> {
    vec![LOUD + n as i16; 24 * ms]
}

struct Hears(Dice);

impl Recognizer for Hears {
    fn name(&self) -> &str {
        "loudness"
    }

    fn transcribe(&self, samples: Samples, _rate: u32) -> LocalBoxFuture<'_, Result<String, SpeechError>> {
        let mut said: Vec<i16> = samples.iter().map(|it| it - LOUD).filter(|n| *n >= 0).collect();
        said.dedup();
        let words: Vec<String> = said.iter().map(i16::to_string).collect();
        Box::pin(async move {
            self.0.wait(600).await;
            Ok(words.join(" "))
        })
    }
}

/// It does what it was told, and nothing that is done or may be.
struct Able(Dice);

impl Conversation for Able {
    fn name(&self) -> &str {
        "able"
    }

    fn ready(&mut self) -> LocalBoxFuture<'_, Result<bool, ModelError>> {
        Box::pin(ready(Ok(true)))
    }

    fn ask<'a>(
        &'a mut self,
        text: &'a str,
        _images: &'a [Rc<Frame>],
        _timing: &'a StreamTiming,
    ) -> LocalBoxStream<'a, Result<String, ModelError>> {
        let (mut todo, mut last) = (vec![], vec![]);
        for line in text.lines() {
            if let Some(said) = line.strip_prefix("[the user said] ") {
                last = said.split(' ').collect();
                todo.extend(last.iter().copied());
            } else if line.contains("Everything was stopped") {
                todo.clear();
            } else if line.contains("That is done") || line.contains("That was broken off") {
                todo.retain(|word| !last.contains(word));
            } else if line.ends_with("(ok)") || line.contains("(broken off") {
                todo.retain(|word| !line.starts_with(&command(word)));
            }
        }
        let commands: Vec<String> = todo.into_iter().map(command).collect();
        let lines = commands.into_iter().chain(["DONE".to_owned()]).enumerate();
        let write = async |(n, line)| {
            self.0.wait(if n == 0 { 1500 } else { 200 }).await;
            Ok(format!("{line}\n"))
        };
        iter(lines).then(write).boxed_local()
    }
}

fn command(word: &str) -> String {
    format!("type \"{word}\"")
}

/// It is never there or gone for long.
async fn comes_and_goes(online: Online, dice: Dice) {
    loop {
        dice.wait(5000).await;
        online.set(!online.is());
    }
}

async fn converse(seed: u64) {
    let (dice, world) = (Dice(Rc::new(Cell::new(seed))), World::new());
    let (needs_no_model, stops, loses_internet) = (seed % 2 == 1, seed % 4 > 1, seed % 8 > 3);
    world.desk.takes.set(Duration::from_millis(dice.roll(30)));
    if needs_no_model {
        world.desk.is_harmless.set(true);
        let mut orders = world.desk.orders.borrow_mut();
        orders.resize(2 * SENTENCES, Ordered::Done("it".into()));
    }
    let parts = Parts {
        model: Box::new(Able(dice.clone())),
        online: world.online.clone(),
        speech: Rc::new(Hears(dice.clone())),
        phrases: Phrases::default(),
        silence: Duration::from_millis(500),
        ultra_fast: dice.roll(2) == 0,
        finder: world.finder(),
    };
    let live = Live::start(parts).await.unwrap();
    let outages = loses_internet.then(|| Job::spawn(comes_and_goes(world.online.clone(), dice.clone())));
    let hear = async |sound: Vec<i16>| {
        for chunk in sound.chunks(480) {
            live.hear(chunk.into());
            sleep(Duration::from_millis(20)).await;
        }
    };
    let done = || {
        let (lines, ordered) = (world.desk.lines.borrow(), world.desk.ordered.borrow());
        let typed = lines.iter().map(|line| line.trim_matches(|c: char| !c.is_numeric()));
        let words = typed.chain(ordered.iter().flat_map(|words| words.split(' ')));
        let mut done: Vec<usize> = words.map(|word| word.parse().unwrap()).collect();
        done.sort();
        done
    };
    let (mut wanted, mut is_stopped) = (vec![], false);
    for n in 0..SENTENCES {
        if !is_stopped {
            wanted.push(n);
        }
        hear(sentence(n, 220)).await;
        let before = done();
        hear(sentence(n, dice.roll(800) as usize)).await;
        assert_eq!(done(), before, "conversation {seed}: something began over sentence {n}");
        // They go on with it after 420 ms at most, or begin another one after
        // 560: the silence that ends it is 500 ms long, more or less.
        let (from, more) = [(60, 160), (200, 220), (560, 400), (900, 2000)][dice.roll(4) as usize];
        let rest = from + dice.roll(more) as usize;
        let until = dice.roll(rest as u64) as usize;
        hear(quiet(until)).await;
        if stops && dice.roll(3) == 0 {
            live.stop();
            wanted = done();
            // The rest of it is for nobody, unless it was done already.
            is_stopped = !wanted.contains(&n);
        }
        hear(quiet(rest - until)).await;
        is_stopped &= rest < 500;
    }
    hear(quiet(600)).await;
    drop(outages);
    world.online.set(true);
    sleep(Duration::from_secs(20)).await;
    assert_eq!(done(), wanted, "conversation {seed}");
}

#[tokio::test(start_paused = true)]
async fn what_the_user_says_is_done_once() {
    for seed in 0..CONVERSATIONS {
        LocalSet::new().run_until(converse(seed)).await;
    }
}
