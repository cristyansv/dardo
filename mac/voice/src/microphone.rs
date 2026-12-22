//! The microphone, open for as long as somebody holds it. It listens on a
//! thread of its own: a device takes its time to open, and the thread that the
//! Mac calls with the sound only leaves it in a ring.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::chunks::{Chunks, Samples, level};
use crate::inputs::CoreAudio;
use crate::ring::Ring;

/// Devices come and go in steps: for so long, no microphone at all is only a
/// change that has not ended.
const PATIENCE: Duration = Duration::from_secs(2);
const AGAIN: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// It hears from now on, and this is its name. It comes again when another
    /// device goes on in its place.
    Opened(String),
    /// 40 ms at [`RATE`](crate::RATE), one channel, and how loud: 0 to 1. The
    /// last one is shorter.
    Sound { samples: Samples, level: f64 },
    /// It does not hear any more, and why.
    Lost(String),
}

/// Open for as long as this lives. macOS shows its orange dot meanwhile.
pub struct Microphone {
    bell: Option<Bell>,
}

impl Microphone {
    /// `input`: the `id` of one of [`inputs`](crate::inputs). While that one
    /// is not there, it is the one that the Mac uses.
    ///
    /// Nothing waits for the device: what goes wrong is [`Heard::Lost`].
    /// Without the permission macOS gives silence.
    pub fn open(input: Option<&str>) -> (Microphone, UnboundedReceiver<Heard>) {
        listen(CoreAudio, input, PATIENCE)
    }
}

/// What it heard until then still comes, and then the end.
impl Drop for Microphone {
    fn drop(&mut self) {
        if let Some(bell) = &self.bell {
            bell.signals.is_closed.store(true, Ordering::Release);
            bell.ring();
        }
    }
}

/// The microphones of a Mac.
pub trait Inputs: Send + 'static {
    /// One that is open. It is closed when this is dropped.
    type Device;

    /// Rings the bell when there is enough sound in the ring, and when
    /// something changed.
    fn open(&self, input: Option<&str>, bell: &Bell) -> Result<Line<Self::Device>, String>;

    /// Whether `open` would give the same again.
    fn is_current(&self, device: &Self::Device, input: Option<&str>) -> bool;
}

pub struct Line<D> {
    pub device: D,
    pub name: String,
    /// Where its sound comes, and how many samples in a second.
    pub ring: Arc<Ring>,
    pub rate: u32,
}

/// Wakes the thread that listens, and never waits for it.
#[derive(Clone)]
pub struct Bell {
    thread: Thread,
    signals: Arc<Signals>,
}

#[derive(Default)]
struct Signals {
    is_closed: AtomicBool,
    is_changed: AtomicBool,
}

impl Bell {
    /// There is sound.
    pub fn ring(&self) {
        self.thread.unpark();
    }

    /// The devices are not what they were.
    pub fn changed(&self) {
        self.signals.is_changed.store(true, Ordering::Release);
        self.ring();
    }

    fn is_closed(&self) -> bool {
        self.signals.is_closed.load(Ordering::Acquire)
    }
}

fn listen<I: Inputs>(inputs: I, input: Option<&str>, patience: Duration) -> (Microphone, UnboundedReceiver<Heard>) {
    let (told, heard) = unbounded_channel();
    let signals = Arc::new(Signals::default());
    let (input, tell, heed) = (input.map(String::from), told.clone(), signals.clone());
    let listen = move || {
        let bell = Bell {
            thread: thread::current(),
            signals: heed,
        };
        let listener = Listener {
            inputs,
            input,
            bell,
            told: tell,
            chunks: Chunks::default(),
        };
        listener.run(patience);
    };
    let bell = match thread::Builder::new().name("microphone".into()).spawn(listen) {
        Ok(thread) => Some(Bell {
            thread: thread.thread().clone(),
            signals,
        }),
        Err(why) => {
            let _ = told.send(Heard::Lost(why.to_string()));
            None
        }
    };
    (Microphone { bell }, heard)
}

struct Listener<I> {
    inputs: I,
    input: Option<String>,
    bell: Bell,
    told: UnboundedSender<Heard>,
    chunks: Chunks,
}

impl<I: Inputs> Listener<I> {
    fn run(mut self, patience: Duration) {
        let end = self.listen(patience);
        for samples in std::mem::take(&mut self.chunks).finish() {
            self.tell(samples);
        }
        if let Err(why) = end {
            let _ = self.told.send(Heard::Lost(why));
        }
    }

    /// Until it is closed, or there is nothing left to open.
    fn listen(&mut self, patience: Duration) -> Result<(), String> {
        let mut line = self.inputs.open(self.input.as_deref(), &self.bell)?;
        self.tell_name(&line);
        loop {
            // First what the bell may have rung for already, and then it waits.
            let is_over = self.bell.is_closed() || self.told.is_closed();
            if is_over || self.is_another(&line) {
                let Line { device, ring, rate, .. } = line;
                drop(device);
                self.hear(&ring, rate);
                if is_over {
                    return Ok(());
                }
                line = self.open_again(patience)?;
                self.tell_name(&line);
            } else {
                self.hear(&line.ring, line.rate);
                thread::park();
            }
        }
    }

    fn is_another(&self, line: &Line<I::Device>) -> bool {
        self.bell.signals.is_changed.swap(false, Ordering::AcqRel)
            && !self.inputs.is_current(&line.device, self.input.as_deref())
    }

    fn open_again(&self, patience: Duration) -> Result<Line<I::Device>, String> {
        let since = Instant::now();
        loop {
            let line = self.inputs.open(self.input.as_deref(), &self.bell);
            if line.is_ok() || self.bell.is_closed() || since.elapsed() >= patience {
                return line;
            }
            thread::park_timeout(AGAIN);
        }
    }

    fn hear(&mut self, ring: &Ring, rate: u32) {
        let mut sound = [0.0; 1_024];
        loop {
            match ring.read(&mut sound) {
                0 => break,
                count => self.chunks.feed(&sound[..count], rate),
            }
        }
        while let Some(samples) = self.chunks.next() {
            self.tell(samples);
        }
    }

    fn tell_name(&self, line: &Line<I::Device>) {
        let _ = self.told.send(Heard::Opened(line.name.clone()));
    }

    fn tell(&self, samples: Samples) {
        let level = level(&samples);
        let _ = self.told.send(Heard::Sound { samples, level });
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::sync::{Mutex, PoisonError};

    use super::*;

    type There = Result<(&'static str, u32), &'static str>;

    /// Microphones that hear what a test says.
    #[derive(Clone)]
    struct Fake {
        /// The one to open now, and its rate.
        now: Arc<Mutex<There>>,
        /// Whoever holds it keeps a device from opening.
        opening: Arc<Mutex<()>>,
        events: Sender<Event>,
    }

    enum Event {
        Opened(Test),
        Refused,
        Closed(&'static str),
    }

    /// The test's end of a microphone that is open.
    struct Test {
        name: &'static str,
        ring: Arc<Ring>,
        bell: Bell,
    }

    struct Device {
        is: (&'static str, u32),
        events: Sender<Event>,
    }

    impl Drop for Device {
        fn drop(&mut self) {
            let _ = self.events.send(Event::Closed(self.is.0));
        }
    }

    impl Fake {
        fn new(now: There) -> (Fake, Receiver<Event>) {
            let (events, seen) = channel();
            let (now, opening) = (Arc::new(Mutex::new(now)), Arc::default());
            (Fake { now, opening, events }, seen)
        }

        fn now(&self) -> There {
            *self.now.lock().unwrap_or_else(PoisonError::into_inner)
        }

        fn becomes(&self, now: There) {
            *self.now.lock().unwrap_or_else(PoisonError::into_inner) = now;
        }
    }

    impl Inputs for Fake {
        type Device = Device;

        fn open(&self, _: Option<&str>, bell: &Bell) -> Result<Line<Device>, String> {
            let now = self.now();
            let Ok(is) = now else {
                let _ = self.events.send(Event::Refused);
                return Err(now.unwrap_err().into());
            };
            let ring = Arc::new(Ring::new(is.1 as usize));
            let _ = self.events.send(Event::Opened(Test {
                name: is.0,
                ring: ring.clone(),
                bell: bell.clone(),
            }));
            drop(self.opening.lock());
            // Whatever waits in there takes the bell for its own.
            thread::park_timeout(Duration::ZERO);
            let events = self.events.clone();
            Ok(Line {
                device: Device { is, events },
                name: is.0.into(),
                ring,
                rate: is.1,
            })
        }

        fn is_current(&self, device: &Device, _: Option<&str>) -> bool {
            self.now() == Ok(device.is)
        }
    }

    fn opened(events: &Receiver<Event>) -> Test {
        match events.recv().unwrap() {
            Event::Opened(test) => test,
            Event::Refused => panic!("refused"),
            Event::Closed(name) => panic!("closed {name}"),
        }
    }

    fn is_closed(events: &Receiver<Event>, name: &str) -> bool {
        matches!(events.recv().unwrap(), Event::Closed(closed) if closed == name)
    }

    /// How long each piece of sound is, until there is no more or it is lost.
    fn rest(heard: &mut UnboundedReceiver<Heard>) -> (Vec<usize>, Option<String>) {
        let mut lengths = Vec::new();
        while let Some(heard) = heard.blocking_recv() {
            match heard {
                Heard::Opened(_) => {}
                Heard::Sound { samples, .. } => lengths.push(samples.len()),
                Heard::Lost(why) => return (lengths, Some(why)),
            }
        }
        (lengths, None)
    }

    fn says_it_is(name: &str, heard: &mut UnboundedReceiver<Heard>) -> bool {
        heard.blocking_recv() == Some(Heard::Opened(name.into()))
    }

    #[test]
    fn it_gives_what_it_hears_and_its_last_words() {
        let (fake, events) = Fake::new(Ok(("desk", 48_000)));
        let (microphone, mut heard) = listen(fake, None, PATIENCE);
        let test = opened(&events);
        test.ring.write([0.5; 4_800]);
        test.bell.ring();
        assert!(says_it_is("desk", &mut heard));
        let Some(Heard::Sound { samples, level }) = heard.blocking_recv() else {
            panic!("no sound");
        };
        assert_eq!((samples.len(), samples[500]), (960, 16_384));
        assert!((0.8..0.9).contains(&level));
        // Nobody says that these came.
        test.ring.write([0.5; 100]);
        drop(microphone);
        assert_eq!(rest(&mut heard), (vec![960, 530], None));
        assert!(is_closed(&events, "desk"));
    }

    #[test]
    fn another_device_goes_on_and_says_which_it_is() {
        let (fake, events) = Fake::new(Ok(("desk", 48_000)));
        let (microphone, mut heard) = listen(fake.clone(), None, PATIENCE);
        let desk = opened(&events);
        desk.ring.write([0.1; 4_800]);
        fake.becomes(Ok(("headset", 16_000)));
        desk.bell.changed();
        assert!(is_closed(&events, "desk"), "one at a time");
        let headset = opened(&events);
        assert_eq!(headset.name, "headset");
        headset.ring.write([0.1; 1_600]);
        drop(microphone);
        assert!(says_it_is("desk", &mut heard));
        for _ in 0..2 {
            assert!(matches!(heard.blocking_recv(), Some(Heard::Sound { .. })));
        }
        assert!(says_it_is("headset", &mut heard));
        assert_eq!(rest(&mut heard), (vec![960; 3], None));
    }

    #[test]
    fn a_change_of_other_devices_is_none_of_its_business() {
        let (fake, events) = Fake::new(Ok(("desk", 48_000)));
        let (microphone, mut heard) = listen(fake, None, PATIENCE);
        let test = opened(&events);
        test.ring.write([0.1; 2_048]);
        test.bell.changed();
        assert!(says_it_is("desk", &mut heard));
        assert!(matches!(heard.blocking_recv(), Some(Heard::Sound { .. })));
        assert!(events.try_recv().is_err(), "it stays open");
        drop(microphone);
        assert!(is_closed(&events, "desk"));
    }

    #[test]
    fn without_a_microphone_it_says_so_at_once() {
        let (fake, _events) = Fake::new(Err("there is no microphone"));
        let (_microphone, mut heard) = listen(fake, None, PATIENCE);
        assert_eq!(rest(&mut heard), (vec![], Some("there is no microphone".into())));
        assert_eq!(heard.blocking_recv(), None);
    }

    #[test]
    fn the_next_one_may_take_a_moment() {
        let (fake, events) = Fake::new(Ok(("desk", 48_000)));
        let (_microphone, _heard) = listen(fake.clone(), None, Duration::from_secs(600));
        let desk = opened(&events);
        fake.becomes(Err("there is no microphone"));
        desk.bell.changed();
        assert!(is_closed(&events, "desk"));
        assert!(matches!(events.recv(), Ok(Event::Refused)));
        fake.becomes(Ok(("headset", 16_000)));
        let mut next = events.iter().filter(|event| !matches!(event, Event::Refused));
        assert!(matches!(next.next(), Some(Event::Opened(test)) if test.name == "headset"));
    }

    #[test]
    fn it_is_lost_when_none_comes_and_what_it_heard_is_not() {
        let (fake, events) = Fake::new(Ok(("desk", 48_000)));
        let (_microphone, mut heard) = listen(fake.clone(), None, Duration::ZERO);
        let desk = opened(&events);
        desk.ring.write([0.1; 4_800]);
        fake.becomes(Err("it does not open"));
        desk.bell.changed();
        assert_eq!(rest(&mut heard), (vec![960, 960, 480], Some("it does not open".into())));
        assert_eq!(heard.blocking_recv(), None);
    }

    #[test]
    fn closed_while_it_opens_it_does_not_stay_open() {
        let (fake, events) = Fake::new(Ok(("desk", 48_000)));
        let opening = fake.opening.clone();
        let wait = opening.lock();
        let (microphone, mut heard) = listen(fake, None, PATIENCE);
        opened(&events);
        drop(microphone);
        drop(wait);
        assert_eq!(rest(&mut heard), (vec![], None));
        assert!(is_closed(&events, "desk"));
    }

    #[test]
    fn nobody_who_listens_closes_it_too() {
        let (fake, events) = Fake::new(Ok(("desk", 48_000)));
        let (_microphone, heard) = listen(fake, None, PATIENCE);
        let test = opened(&events);
        drop(heard);
        test.bell.ring();
        assert!(is_closed(&events, "desk"));
    }
}
