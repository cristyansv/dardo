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
use crate::link::Link;
use crate::ring::Ring;

/// Devices come and go in steps: for so long, no microphone at all is only a
/// change that has not ended.
const PATIENCE: Duration = Duration::from_secs(2);
const AGAIN: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// It is open, and this is its name. It comes again when another device
    /// goes on in its place, and when a headset is called once more.
    Opened(String),
    /// What they say reaches it from now on: once each time that it opens. What
    /// was said to a headset before that is lost.
    Hears,
    /// 40 ms at [`RATE`](freefall_protocol::media::RATE), one channel, and how loud: 0 to 1. The
    /// last one is shorter.
    Sound { samples: Samples, level: f64 },
    /// It is the one of the Mac itself, and the lid is closed. The next sound
    /// comes when it is open again, or from another device.
    Shut,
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

    /// Whether it is behind a closed lid. The Mac cuts it off then, so that
    /// nobody listens, and it goes on giving zeros.
    fn is_shut(&self, device: &Self::Device) -> bool;

    /// Whether it can hang up while the Mac goes on listening to it.
    fn is_wireless(&self, device: &Self::Device) -> bool;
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
            is_shut: false,
            hears: false,
            link: Link::default(),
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
    is_shut: bool,
    /// They were told so.
    hears: bool,
    link: Link,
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
        self.begin(&line, Link::new(line.rate));
        loop {
            // First what the bell may have rung for already, and then it waits.
            let is_over = self.bell.is_closed() || self.told.is_closed();
            let is_another = !is_over && self.is_another(&line);
            if is_over || is_another || self.has_hung_up(&line) {
                let Line { device, ring, rate, .. } = line;
                drop(device);
                self.hear(&ring, rate, None);
                if is_over {
                    return Ok(());
                }
                line = self.open_again(patience)?;
                self.begin(
                    &line,
                    match is_another {
                        true => Link::new(line.rate),
                        false => self.link.again(line.rate),
                    },
                );
            } else {
                self.hear(&line.ring, line.rate, Some(&line.device));
                thread::park();
            }
        }
    }

    fn is_another(&self, line: &Line<I::Device>) -> bool {
        self.bell.signals.is_changed.swap(false, Ordering::AcqRel)
            && !self.inputs.is_current(&line.device, self.input.as_deref())
    }

    fn has_hung_up(&self, line: &Line<I::Device>) -> bool {
        self.link.is_over() && self.inputs.is_wireless(&line.device)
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

    /// `device`: while it is open.
    fn hear(&mut self, ring: &Ring, rate: u32, device: Option<&I::Device>) {
        let mut sound = [0.0; 1_024];
        loop {
            let sound = match ring.read(&mut sound) {
                0 => break,
                count => &sound[..count],
            };
            self.link.hears(sound);
            if self.link.is_up() {
                self.hears();
            }
            if !self.is_cut_off(sound, device) {
                self.chunks.feed(sound, rate);
            }
        }
        while let Some(samples) = self.chunks.next() {
            self.tell(samples);
        }
    }

    /// Zeros alone say nothing: some headsets give them between two words. And
    /// nobody has to look at the lid while there is sound.
    fn is_cut_off(&mut self, sound: &[f32], device: Option<&I::Device>) -> bool {
        let is_nothing = sound.iter().all(|sample| *sample == 0.0);
        let was_shut = self.is_shut;
        self.is_shut = is_nothing && (was_shut || device.is_some_and(|device| self.inputs.is_shut(device)));
        if self.is_shut && !was_shut {
            let _ = self.told.send(Heard::Shut);
        }
        self.is_shut
    }

    /// This one is open, and what was known of the last one is over.
    fn begin(&mut self, line: &Line<I::Device>, link: Link) {
        (self.is_shut, self.hears, self.link) = (false, false, link);
        let _ = self.told.send(Heard::Opened(line.name.clone()));
        // One with a wire has no link that has to come up.
        if !self.inputs.is_wireless(&line.device) {
            self.hears();
        }
    }

    fn hears(&mut self) {
        if !std::mem::replace(&mut self.hears, true) {
            let _ = self.told.send(Heard::Hears);
        }
    }

    fn tell(&self, samples: Samples) {
        let level = level(&samples);
        let _ = self.told.send(Heard::Sound { samples, level });
    }
}

#[cfg(test)]
mod tests {
    use std::iter;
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
        is_shut: Arc<AtomicBool>,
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
            let fake = Fake {
                now: Arc::new(Mutex::new(now)),
                opening: Arc::default(),
                is_shut: Arc::default(),
                events,
            };
            (fake, seen)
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

        fn is_shut(&self, device: &Device) -> bool {
            device.is.0 == "Mac" && self.is_shut.load(Ordering::Relaxed)
        }

        fn is_wireless(&self, device: &Device) -> bool {
            device.is.0 == "headset"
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
                Heard::Opened(_) | Heard::Hears | Heard::Shut => {}
                Heard::Sound { samples, .. } => lengths.push(samples.len()),
                Heard::Lost(why) => return (lengths, Some(why)),
            }
        }
        (lengths, None)
    }

    /// With a wire it hears as soon as it is open.
    fn says_it_is(name: &str, heard: &mut UnboundedReceiver<Heard>) -> bool {
        heard.blocking_recv() == Some(Heard::Opened(name.into()))
            && (name == "headset" || heard.blocking_recv() == Some(Heard::Hears))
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

    /// Then it goes on giving zeros.
    #[test]
    fn behind_a_closed_lid_it_hears_nothing_and_says_so_once() {
        let (fake, events) = Fake::new(Ok(("Mac", 24_000)));
        fake.is_shut.store(true, Ordering::Relaxed);
        let (microphone, mut heard) = listen(fake.clone(), None, PATIENCE);
        let mac = opened(&events);
        assert!(says_it_is("Mac", &mut heard));
        for _ in 0..3 {
            mac.ring.write([0.0; 960]);
            mac.bell.ring();
        }
        assert_eq!(heard.blocking_recv(), Some(Heard::Shut));
        // The lid opens, and it is a quiet room.
        mac.ring.write([1e-7; 1_920]);
        mac.bell.ring();
        assert!(matches!(heard.blocking_recv(), Some(Heard::Sound { .. })));
        mac.ring.write([0.0; 960]);
        mac.bell.ring();
        let is_sound = |heard: &Heard| matches!(heard, Heard::Sound { .. });
        let next = iter::from_fn(|| heard.blocking_recv()).find(|heard| !is_sound(heard));
        assert_eq!(next, Some(Heard::Shut), "again");
        // They put a headset on. Its zeros are a pause between two words.
        fake.becomes(Ok(("headset", 24_000)));
        mac.bell.changed();
        assert!(is_closed(&events, "Mac"));
        opened(&events).ring.write([0.0; 1_920]);
        drop(microphone);
        assert!(says_it_is("headset", &mut heard));
        let (lengths, _) = rest(&mut heard);
        assert!(lengths.iter().sum::<usize>() >= 1_920, "{lengths:?}");
    }

    /// All that it told of so many samples of each of these.
    fn told_of(name: &'static str, sounds: &[(f32, usize)]) -> Vec<Heard> {
        let (fake, events) = Fake::new(Ok((name, 24_000)));
        let (microphone, mut heard) = listen(fake, None, PATIENCE);
        let test = opened(&events);
        for (sample, count) in sounds {
            for piece in vec![*sample; *count].chunks(960) {
                test.ring.write(piece.iter().copied());
                test.bell.ring();
                while test.ring.waiting() > 0 {
                    thread::yield_now();
                }
            }
        }
        drop(microphone);
        iter::from_fn(|| heard.blocking_recv()).collect()
    }

    fn times_it_hears(told: &[Heard]) -> usize {
        told.iter().filter(|heard| **heard == Heard::Hears).count()
    }

    /// Its link takes up to a second, and it gives zeros until then.
    #[test]
    fn a_headset_says_that_it_hears_before_its_first_sound() {
        let told = told_of("headset", &[(0.0, 20_000), (0.1, 4_800), (0.0, 4_800), (0.1, 4_800)]);
        let is_sound = |heard: &Heard| matches!(heard, Heard::Sound { level, .. } if *level > 0.0);
        let first = told.iter().find(|heard| **heard == Heard::Hears || is_sound(heard));
        assert_eq!((first, times_it_hears(&told)), (Some(&Heard::Hears), 1));
    }

    /// Some give zeros for as long as nobody talks: they would wait for each
    /// other.
    #[test]
    fn a_headset_with_nothing_but_zeros_says_so_after_a_second_and_a_half() {
        assert_eq!(times_it_hears(&told_of("headset", &[(0.0, 35_999)])), 0);
        assert_eq!(times_it_hears(&told_of("headset", &[(0.0, 36_000)])), 1);
    }

    #[test]
    fn one_with_a_wire_hears_as_soon_as_it_is_open() {
        let told = told_of("desk", &[(0.0, 960), (0.1, 960)]);
        assert_eq!(told[..2], [Heard::Opened("desk".into()), Heard::Hears]);
        assert_eq!(times_it_hears(&told), 1);
    }

    /// A second of this, and it stays open for all of it.
    fn takes_a_second(test: &Test, sample: f32, events: &Receiver<Event>) {
        test.ring.write([sample; 24_000]);
        test.bell.ring();
        while test.ring.waiting() > 0 {
            assert!(events.try_recv().is_err());
            thread::yield_now();
        }
    }

    /// AirPods do that after three seconds when the Mac sends them nothing.
    #[test]
    fn a_headset_that_hangs_up_is_called_again() {
        let (fake, events) = Fake::new(Ok(("headset", 24_000)));
        let (microphone, mut heard) = listen(fake, None, PATIENCE);
        let hangs_up = |sounds: &[f32]| {
            let headset = opened(&events);
            let (last, before) = sounds.split_last().unwrap();
            for sample in before {
                takes_a_second(&headset, *sample, &events);
            }
            headset.ring.write([*last; 24_000]);
            headset.bell.ring();
            while headset.ring.waiting() > 0 {
                thread::yield_now();
            }
            // It would go on giving zeros.
            headset.bell.ring();
            assert!(is_closed(&events, "headset"), "{sounds:?}");
        };
        hangs_up(&[0.1, 0.0, 0.1, 0.0, 0.0]);
        hangs_up(&[0.1, 0.0, 0.0]);
        // Now it does not answer.
        hangs_up(&[0.0; 3]);
        hangs_up(&[0.0; 6]);
        hangs_up(&[0.0; 12]);
        let headset = opened(&events);
        for _ in 0..15 {
            takes_a_second(&headset, 0.0, &events);
        }
        drop(microphone);
        assert!(is_closed(&events, "headset"));
        let told = iter::from_fn(|| heard.blocking_recv()).filter(|heard| !matches!(heard, Heard::Sound { .. }));
        let each_time = [Heard::Opened("headset".into()), Heard::Hears];
        assert_eq!(told.collect::<Vec<_>>(), vec![each_time; 6].concat());
    }

    #[test]
    fn one_with_a_wire_may_be_silent_for_as_long_as_it_likes() {
        let (fake, events) = Fake::new(Ok(("desk", 24_000)));
        let (_microphone, _heard) = listen(fake, None, PATIENCE);
        let desk = opened(&events);
        for sample in [0.1, 0.0, 0.0, 0.0, 0.0] {
            takes_a_second(&desk, sample, &events);
        }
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
