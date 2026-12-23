//! A desk, a camera and accessibility that a test plays, at moments it
//! chooses.

use std::cell::Cell;
use std::process;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use freefall_picture::Picture;
use freefall_system::testing::{FakeDesk, FakeElement};
use freefall_system::{Display, Handle, OwnWindows, Rect};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::*;
use crate::camera::Refused;
use crate::camera::testing::FakeCamera;
use crate::pixels::testing::Drawing;
use crate::plan::Subject;
use crate::secrets::testing::FakeLooker;
use crate::secrets::{Focus, Page};
use crate::seen::Sight;

const APP: i32 = 42;
/// Two displays of the same size, so that the size of a picture does not
/// tell from which one it is: 160 x 120 pixels.
const FIRST: Display = Display {
    id: 1,
    area: Rect::new(-240.0, 40.0, 80.0, 60.0),
    scale: 2.0,
};
const SECOND: Display = Display {
    id: 2,
    area: Rect::new(0.0, 0.0, 80.0, 60.0),
    scale: 2.0,
};
/// With the space around it, all of the display.
const ON_FIRST: Rect = Rect::new(-232.0, 48.0, 64.0, 44.0);
const ON_SECOND: Rect = Rect::new(8.0, 8.0, 64.0, 44.0);
const WHITE: u8 = 240;

struct Stage {
    watcher: Watcher<FakeCamera, FakeLooker>,
    desk: Arc<FakeDesk>,
    own: OwnWindows,
    seen: UnboundedReceiver<Seen>,
    is_gone: Arc<AtomicBool>,
    /// The hands are at work until then, and every picture counts.
    acted: Arc<Mutex<Instant>>,
    /// How often the pixels of a picture were read.
    reads: Rc<Cell<usize>>,
    start: Instant,
}

impl Stage {
    fn of(sight: Sight) -> Stage {
        let (desk, own, start) = (Arc::new(FakeDesk::new()), OwnWindows::default(), Instant::now());
        desk.have_displays(&[FIRST, SECOND]);
        desk.open_app(APP, "Mail", "com.example.mail");
        desk.open_window(1, APP, ON_FIRST);
        let (told, seen) = unbounded_channel();
        let is_gone = Arc::new(AtomicBool::new(false));
        let audience = Audience {
            seen: told,
            is_gone: is_gone.clone(),
        };
        let aim = Aim::new(sight, 1280, desk.clone(), own.clone(), FakeCamera::new(start));
        let acted = Arc::new(Mutex::new(start + Duration::from_secs(60)));
        let hands = acted.clone();
        let pace = Pace::new(4, Box::new(move || Some(*hands.lock().unwrap())));
        let watcher = Watcher::new(aim, pace, FakeLooker::default(), desk.clone(), audience, 91, start);
        Stage {
            watcher,
            desk,
            own,
            seen,
            is_gone,
            acted,
            reads: Rc::default(),
            start,
        }
    }

    /// Of the first display.
    fn screen() -> Stage {
        let mut stage = Stage::of(Sight::Screen(None));
        stage.look(0.0).unwrap();
        stage
    }

    /// Of the windows of that app.
    fn app() -> Stage {
        let mut stage = Stage::of(Sight::App("Mail".into()));
        stage.look(0.0).unwrap();
        assert!(matches!(&stage.told()[..], [Told::Bound(APP)]));
        stage
    }

    fn at(&self, seconds: f64) -> Instant {
        self.start + Duration::from_secs_f64(seconds)
    }

    /// The hands have done nothing since then.
    fn hands_rest_since(&self, seconds: f64) {
        *self.acted.lock().unwrap() = self.at(seconds);
    }

    /// Nobody waits for a picture: the last thing they did was long ago.
    fn nobody_waits(&self) {
        *self.acted.lock().unwrap() = self.start - Duration::from_secs(60);
    }

    fn camera(&mut self) -> &mut FakeCamera {
        self.watcher.aim.camera()
    }

    fn look(&mut self, seconds: f64) -> Result<(), End> {
        let now = self.at(seconds);
        self.camera().now = now;
        self.watcher.look(now)
    }

    /// Nothing came until then.
    fn wake(&mut self, seconds: f64) -> Result<(), End> {
        let now = self.at(seconds);
        self.camera().now = now;
        self.watcher.wake(now)
    }

    /// It looks by itself when its time has come, and nothing else happens.
    fn pass_until(&mut self, seconds: f64) {
        while self.next() < seconds {
            self.wake(self.next()).unwrap();
        }
    }

    fn take(&mut self, seconds: f64, event: Event<Drawing>) -> Result<(), End> {
        let now = self.at(seconds);
        self.camera().now = now;
        self.watcher.take(event, now)
    }

    /// The stream brings what is on the screen now.
    fn picture(&mut self, seconds: f64, mut pixels: Drawing, is_new: bool) {
        pixels.reads = self.reads.clone();
        let at = self.at(seconds);
        self.take(seconds, Event::Picture { pixels, at, is_new }).unwrap();
    }

    fn change(&mut self, seconds: f64, light: u8) {
        self.picture(seconds, Drawing::new(160, 120, |_, _| light), true);
    }

    /// The stream says that nothing changed.
    fn stillness(&mut self, seconds: f64) {
        self.picture(seconds, white(), false);
    }

    /// Brings the picture that was asked for last.
    fn answer(&mut self, seconds: f64, pixels: Option<Drawing>) {
        let asked = *self.camera().asked.last().expect("a picture was asked for");
        self.take(seconds, Event::Snapshot { pixels, asked }).unwrap();
    }

    /// The only window of the app is there now.
    fn place(&mut self, area: Rect) {
        self.desk.close_window(1);
        self.desk.open_window(1, APP, area);
    }

    /// When it looks by itself.
    fn next(&self) -> f64 {
        self.seconds(self.watcher.wakes())
    }

    /// When it asked for a picture.
    fn asked(&mut self) -> Vec<f64> {
        let asked = self.camera().asked.clone();
        asked.into_iter().map(|at| self.seconds(at)).collect()
    }

    fn seconds(&self, at: Instant) -> f64 {
        let since = at.saturating_duration_since(self.start);
        (since.as_secs_f64() * 1000.0).round() / 1000.0
    }

    /// Displays the camera was pointed at.
    fn shown(&mut self) -> Vec<u32> {
        self.camera().shown.iter().map(|view| view.display.id).collect()
    }

    fn told(&mut self) -> Vec<Told> {
        let mut told = Vec::new();
        while let Ok(seen) = self.seen.try_recv() {
            told.push(match seen {
                Seen::Bound(app, process) => {
                    assert_eq!(app.pid, process.pid);
                    Told::Bound(app.pid)
                }
                Seen::Shot(shot) => Told::Shot(Box::new(shot)),
                Seen::Held(why) => Told::Held(why),
                Seen::Lost { .. } => panic!("told by whoever runs the watcher"),
            });
        }
        told
    }

    fn shots(&mut self) -> Vec<Shot> {
        let shot = |told| match told {
            Told::Shot(shot) => Some(*shot),
            _ => None,
        };
        self.told().into_iter().filter_map(shot).collect()
    }

    fn holds(&mut self) -> Vec<Hold> {
        let hold = |told| match told {
            Told::Held(why) => Some(why),
            _ => None,
        };
        self.told().into_iter().filter_map(hold).collect()
    }

    fn focus(&mut self, focus: Focus) {
        self.watcher.looker.focus = focus;
    }
}

enum Told {
    Bound(i32),
    Shot(Box<Shot>),
    Held(Hold),
}

fn white() -> Drawing {
    Drawing::new(160, 120, |_, _| WHITE)
}

/// How bright a pixel of a picture is that left.
fn light(shot: &Shot, x: usize, y: usize) -> u8 {
    let picture = Picture::from_jpeg(&shot.jpeg).unwrap();
    assert_eq!((picture.width, picture.height), (160, 120));
    picture.rgb[(y * picture.width + x) * 3 + 1]
}

fn window_of(pid: i32, id: u32) -> freefall_system::Window {
    freefall_system::Window {
        id,
        pid,
        owner: String::new(),
        layer: 25,
        area: FIRST.area,
        alpha: 1.0,
    }
}

// When a picture leaves

#[test]
fn a_change_leaves_at_once_and_a_still_screen_once_a_second() {
    let mut stage = Stage::screen();
    stage.change(0.1, WHITE);
    stage.change(0.35, WHITE);
    let mut typed = white();
    typed.fill(
        Area {
            x: 60,
            y: 30,
            w: 40,
            h: 20,
        },
        0,
    );
    stage.picture(0.6, typed.clone(), true);
    stage.picture(0.85, typed.clone(), false);
    stage.picture(1.59, typed.clone(), false);
    stage.picture(1.61, typed.clone(), false);
    stage.picture(1.8, typed, true);
    let shots = stage.shots();
    let times: Vec<_> = shots.iter().map(|shot| shot.captured - stage.start).collect();
    assert_eq!(times, [0.1, 0.6, 1.61].map(Duration::from_secs_f64));
    let changed: Vec<_> = shots.iter().map(|shot| shot.changed).collect();
    assert_eq!((changed[0], changed[2]), (Some([0, 0, 160, 120]), None));
    let [x, y, w, h] = changed[1].unwrap();
    assert!((58..=61).contains(&x) && (28..=31).contains(&y), "{x}, {y}");
    assert!((38..=44).contains(&w) && (18..=24).contains(&h), "{w} x {h}");
}

#[test]
fn what_never_rests_leaves_four_times_a_second() {
    let mut stage = Stage::screen();
    stage.nobody_waits();
    let frame = 1.0 / 30.0;
    for (step, light) in (0..60).zip([0, 120, WHITE].into_iter().cycle()) {
        let now = 0.1 + f64::from(step) * frame;
        stage.pass_until(now);
        stage.change(now, light);
    }
    let times: Vec<_> = stage.shots().iter().map(|shot| shot.captured).collect();
    let mut pauses = times.windows(2).map(|two| (two[1] - two[0]).as_secs_f64());
    assert!((7..=8).contains(&times.len()) && pauses.all(|pause| pause > 0.25 - frame));
    assert!(stage.asked().is_empty(), "the stream brings all of them");
    let looks = stage.watcher.looker.scopes.len();
    assert_eq!(
        (looks, stage.reads.get()),
        (times.len(), times.len()),
        "the others cost nothing"
    );
}

#[test]
fn the_last_state_leaves_also_when_it_came_too_soon() {
    let mut stage = Stage::screen();
    stage.nobody_waits();
    stage.change(0.1, WHITE);
    stage.change(0.15, 100);
    stage.change(0.2, 0);
    assert_eq!(stage.shots().len(), 1);
    assert_eq!(stage.next(), 0.35, "a quarter of a second after the first");
    stage.wake(0.35).unwrap();
    let shot = stage.shots().remove(0);
    assert_eq!((shot.captured, shot.changed), (stage.at(0.2), Some([0, 0, 160, 120])));
    assert_eq!(stage.next(), 1.35);
    assert!(stage.asked().is_empty());
}

#[test]
fn a_picture_that_waits_is_as_new_as_the_stream_says() {
    let mut stage = Stage::screen();
    stage.nobody_waits();
    stage.change(0.1, 0);
    stage.change(0.2, WHITE);
    stage.stillness(0.3);
    assert_eq!(stage.next(), 0.35);
    stage.wake(0.35).unwrap();
    let captured: Vec<_> = stage.shots().iter().map(|shot| shot.captured).collect();
    assert_eq!(captured, [stage.at(0.1), stage.at(0.3)]);

    stage.change(0.4, 0);
    stage.take(0.5, Event::Blank).unwrap();
    assert_eq!(stage.next(), 1.5, "what waited is no longer there");
}

#[test]
fn a_change_that_was_taken_back_is_no_news() {
    let mut stage = Stage::screen();
    stage.nobody_waits();
    stage.change(0.1, WHITE);
    stage.change(0.2, 0);
    stage.change(0.3, WHITE);
    stage.wake(0.35).unwrap();
    assert_eq!(stage.shots().len(), 1);
    assert_eq!(stage.next(), 1.1, "when it leaves once more");
}

/// macOS paints all of the screen anew for a picture that is asked for, and the
/// stream calls that new. Asking because of it would never end.
#[test]
fn a_picture_that_was_asked_for_is_no_reason_to_ask_for_another() {
    let mut stage = Stage::screen();
    stage.nobody_waits();
    stage.change(0.1, WHITE);
    stage.wake(1.1).unwrap();
    stage.answer(1.15, Some(white()));
    assert_eq!(stage.shots().len(), 2);
    stage.change(1.16, WHITE);
    stage.change(1.2, WHITE);
    stage.pass_until(2.1);
    assert_eq!(stage.shots().len(), 0);
    assert_eq!(stage.asked(), [1.1]);
}

/// The answer about the keys is about now, and a field can have moved since the
/// picture was taken.
#[test]
fn a_picture_that_waited_does_not_leave_when_the_keys_went_elsewhere() {
    let mut stage = Stage::screen();
    stage.nobody_waits();
    stage.change(0.1, WHITE);
    stage.change(0.15, 0);
    stage.focus(Focus::Password(Rect::new(-230.0, 50.0, 20.0, 10.0)));
    stage.wake(0.35).unwrap();
    assert_eq!(stage.shots().len(), 1);
    assert_eq!(stage.asked(), [0.35], "a new one comes at once");
    stage.answer(0.4, Some(Drawing::new(160, 120, |_, _| 0)));
    assert_eq!(stage.shots().len(), 1);
    assert!(stage.holds().is_empty());
}

#[test]
fn every_picture_leaves_while_the_hands_act_and_a_while_after() {
    let mut stage = Stage::screen();
    stage.nobody_waits();
    stage.change(0.1, WHITE);
    stage.hands_rest_since(0.15);
    let times = [0.2, 0.23, 0.26, 1.6, 1.63, 1.66, 1.7];
    for (now, light) in times.into_iter().zip([0, WHITE].into_iter().cycle()) {
        stage.change(now, light);
    }
    let left: Vec<_> = stage.shots().iter().map(|shot| shot.captured).collect();
    assert_eq!(left, [0.1, 0.2, 0.23, 0.26, 1.6, 1.63].map(|seconds| stage.at(seconds)));
}

#[test]
fn a_held_picture_is_looked_at_as_often_as_any_other() {
    let mut stage = Stage::screen();
    stage.nobody_waits();
    stage.focus(Focus::Unsure(Hold::FocusUnknown));
    for step in 0..10 {
        stage.change(0.1 + 0.03 * f64::from(step), WHITE);
    }
    assert_eq!(stage.watcher.looker.scopes.len(), 2);
}

/// A look can take longer than a picture: an app is slow to say who has the
/// keys just when it has something to do.
#[test]
fn a_picture_that_waited_too_long_gives_way_to_a_newer_one() {
    let picture = |light, is_new| Event::Picture {
        pixels: light,
        at: Instant::now(),
        is_new,
    };
    let left = |events: Vec<Event<i32>>| -> Vec<_> {
        let name = |event| match event {
            Event::Picture { pixels, .. } => pixels,
            _ => -1,
        };
        newest(events).map(name).collect()
    };
    let events = vec![picture(1, true), Event::Blank, picture(2, true), picture(3, false)];
    assert_eq!(
        left(events),
        [-1, 2, 3],
        "one that says that nothing changed is no other"
    );
    assert_eq!(left(vec![picture(1, false), Event::Blank]), [1, -1]);
}

/// Encoding one takes longer than all the rest.
#[test]
fn a_still_screen_is_the_same_picture_once_more() {
    let mut stage = Stage::screen();
    stage.change(0.1, 4);
    stage.change(1.2, 5);
    let field = Rect::new(-230.0, 50.0, 20.0, 10.0);
    stage.focus(Focus::Password(field));
    stage.change(2.3, 5);
    let shots = stage.shots();
    assert_eq!(shots.iter().filter(|shot| shot.changed.is_none()).count(), 2);
    assert_eq!(shots[0].jpeg, shots[1].jpeg);
    assert_ne!(shots[1].jpeg, shots[2].jpeg, "there is something to hide now");
}

#[test]
fn a_picture_says_what_it_is_of() {
    let mut stage = Stage::screen();
    stage.change(0.1, WHITE);
    let shot = stage.shots().remove(0);
    assert_eq!((shot.mapping.display, shot.mapping.area), (1, FIRST.area));
    assert_eq!(shot.windows, None);

    let mut stage = Stage::of(Sight::App("mail".into()));
    stage.desk.close_window(1);
    let corner = Rect::new(-240.0, 40.0, 30.0, 20.0);
    stage.desk.open_window(2, APP, corner);
    stage.look(0.0).unwrap();
    stage.picture(0.1, Drawing::blank(76, 56), true);
    let shot = stage.shots().remove(0);
    assert_eq!(shot.mapping.area, Rect::new(-240.0, 40.0, 38.0, 28.0));
    assert_eq!(shot.windows, Some(1));
}

#[test]
fn a_silent_stream_is_asked_for_a_new_picture() {
    let mut stage = Stage::screen();
    stage.change(0.1, WHITE);
    assert_eq!(stage.next(), 1.1);
    stage.look(1.1).unwrap();
    stage.answer(1.15, Some(white()));
    let shots = stage.shots();
    assert_eq!(shots[1].captured, stage.at(1.1), "no older than the question");
    assert_eq!((shots.len(), shots[1].changed), (2, None));
    assert_eq!(stage.next(), 2.15);
}

#[test]
fn a_stream_that_calls_is_not_asked() {
    let mut stage = Stage::screen();
    assert_eq!(stage.next(), 0.25, "it brings the first picture by itself");
    stage.change(0.1, WHITE);
    stage.stillness(0.9);
    assert_eq!(stage.next(), 1.9);
    stage.take(1.7, Event::Blank).unwrap();
    assert_eq!(stage.next(), 2.7);
    assert_eq!((stage.shots().len(), stage.camera().asked.len()), (1, 0));
}

#[test]
fn only_the_newest_picture_that_was_asked_for_counts() {
    let mut stage = Stage::screen();
    stage.look(1.0).unwrap();
    assert_eq!(stage.next(), 6.0, "one at a time");
    stage.stillness(1.05);
    assert_eq!(stage.shots().len(), 1);
    stage.answer(1.1, Some(Drawing::new(160, 120, |_, _| 0)));
    assert!(stage.shots().is_empty(), "the stream spoke since");

    stage.look(2.1).unwrap();
    let first = stage.at(2.1);
    stage.look(7.1).unwrap();
    let late = Event::Snapshot {
        pixels: Some(white()),
        asked: first,
    };
    stage.take(7.15, late).unwrap();
    assert!(stage.shots().is_empty());
    stage.answer(7.2, Some(white()));
    assert_eq!(stage.shots().len(), 1);
}

#[test]
fn a_picture_that_was_asked_for_is_held_like_any_other() {
    let mut stage = Stage::screen();
    stage.look(1.0).unwrap();
    stage.answer(1.1, None);
    assert_eq!(stage.next(), 1.6, "it failed: once more");
    stage.focus(Focus::Unsure(Hold::FocusUnknown));
    stage.look(1.6).unwrap();
    stage.answer(1.7, Some(white()));
    assert!(stage.shots().is_empty());
    assert_eq!(stage.next(), 2.2);
    stage.look(2.2).unwrap();
    assert_eq!(stage.camera().asked.len(), 2, "none is taken that could not leave");
    assert_eq!(stage.next(), 2.7);
    stage.focus(Focus::Harmless);
    stage.look(2.7).unwrap();
    stage.answer(2.8, Some(white()));
    assert_eq!(stage.shots().len(), 1);
}

#[test]
fn nothing_is_told_to_somebody_who_left() {
    let mut stage = Stage::screen();
    stage.is_gone.store(true, Ordering::Release);
    let event = |stage: &Stage| Event::Picture {
        pixels: white(),
        at: stage.at(0.1),
        is_new: true,
    };
    let on_its_way = event(&stage);
    assert_eq!(stage.take(0.1, on_its_way), Err(End::Unwatched));
    assert!(stage.told().is_empty());
    assert_eq!(stage.take(0.2, Event::Closed), Err(End::Unwatched));

    let mut stage = Stage::screen();
    stage.seen.close();
    let on_its_way = event(&stage);
    assert_eq!(stage.take(0.1, on_its_way), Err(End::Unwatched));
}

// What must not be seen

#[test]
fn password_fields_are_black() {
    let mut stage = Stage::screen();
    stage.desk.bring_forward(APP);
    stage.focus(Focus::Password(Rect::new(-220.0, 45.0, 20.0, 12.0)));
    let half_off = Rect::new(-250.0, 80.0, 20.0, 15.0);
    stage
        .take(0.0, Event::Found(Found::Fields(APP, vec![half_off]), stage.start))
        .unwrap();
    stage.change(0.1, WHITE);
    let shot = stage.shots().remove(0);
    assert!(light(&shot, 60, 20) < 10 && light(&shot, 8, 96) < 10);
    assert!(light(&shot, 60, 96) > 200 && light(&shot, 150, 5) > 200);
    assert_eq!(stage.watcher.looker.scopes, [Scope::Screen { front: Some(APP) }]);
}

#[test]
fn only_the_windows_of_the_app_are_in_its_pictures() {
    let mut stage = Stage::app();
    stage.desk.open_window(7, 9, FIRST.area);
    stage.change(0.1, WHITE);
    let shot = stage.shots().remove(0);
    assert_eq!(shot.windows, Some(1));
    assert!(light(&shot, 80, 60) > 200);
    assert!(light(&shot, 4, 4) < 10 && light(&shot, 156, 116) < 10);
    assert_eq!(stage.watcher.looker.scopes, [Scope::App(APP)]);
}

#[test]
fn an_app_that_shows_no_window_is_not_shown() {
    let mut stage = Stage::app();
    stage.desk.close_window(1);
    stage.desk.open_window(2, 9, ON_FIRST);
    stage.change(0.1, WHITE);
    stage.stillness(1.2);
    stage.look(2.2).unwrap();
    assert!(stage.told().is_empty() && stage.camera().asked.is_empty());
    assert!(stage.watcher.looker.scopes.is_empty(), "nobody has to ask the app");
    assert_eq!(stage.shown(), [1], "and the picture does not grow to the whole display");
    stage.desk.open_window(1, APP, ON_FIRST);
    stage.stillness(2.4);
    assert_eq!(stage.shots().len(), 1);
}

#[test]
fn a_window_that_jumps_out_of_the_picture_leaves_no_black_one() {
    let mut stage = Stage::of(Sight::App("Mail".into()));
    stage.desk.close_window(1);
    stage.desk.open_window(2, APP, Rect::new(-232.0, 48.0, 20.0, 44.0));
    stage.look(0.0).unwrap();
    stage.told();
    stage.desk.close_window(2);
    stage.desk.open_window(2, APP, Rect::new(-190.0, 48.0, 20.0, 44.0));
    stage.look(0.5).unwrap();
    assert!(stage.camera().asked.is_empty());
    stage.picture(0.52, Drawing::blank(72, 120), true);
    assert!(stage.shots().is_empty());
    assert_eq!(stage.shown(), [1], "it may still be on its way");
    stage.wake(0.54).unwrap();
    assert_eq!(stage.shown(), [1, 1]);
}

#[test]
fn a_held_picture_does_not_leave_and_the_reason_is_told_once() {
    let mut stage = Stage::screen();
    stage.focus(Focus::Unsure(Hold::NoBounds));
    stage.change(0.5, WHITE);
    stage.change(1.0, 200);
    stage.stillness(2.4);
    assert!(stage.told().is_empty(), "it is often over soon");
    for seconds in [2.5, 2.75, 3.0] {
        stage.stillness(seconds);
    }
    assert_eq!(stage.holds(), [Hold::NoBounds]);
    // Whoever has to do something about it hears of it at once.
    stage.focus(Focus::Unsure(Hold::NoAccess));
    stage.stillness(3.25);
    stage.stillness(3.5);
    assert_eq!(stage.holds(), [Hold::NoAccess]);
    stage.focus(Focus::Password(Rect::new(-220.0, 45.0, 20.0, 12.0)));
    stage.stillness(3.75);
    let shots = stage.shots();
    assert!(shots.len() == 1 && light(&shots[0], 60, 20) < 10);
    stage.focus(Focus::Unsure(Hold::NoBounds));
    stage.change(4.0, 0);
    stage.change(5.9, 0);
    assert!(stage.told().is_empty(), "a new one");
    stage.change(6.0, 0);
    assert_eq!(stage.holds(), [Hold::NoBounds]);
}

#[test]
fn what_changed_while_pictures_were_held_is_still_news() {
    let mut stage = Stage::screen();
    stage.change(0.1, WHITE);
    stage.focus(Focus::Unsure(Hold::FocusUnknown));
    stage.change(0.4, 0);
    stage.focus(Focus::Harmless);
    let pixels = Drawing::new(160, 120, |_, _| 0);
    stage.picture(0.6, pixels, false);
    let changed: Vec<_> = stage.shots().iter().map(|shot| shot.changed).collect();
    assert_eq!(changed, [Some([0, 0, 160, 120]); 2]);
}

#[test]
fn a_page_that_turns_out_harmless_is_shown_at_once() {
    let page: Handle = FakeElement::new("AXWebArea").titled("News");
    let mut stage = Stage::screen();
    stage.focus(Focus::Page(page.clone()));
    stage.change(0.1, WHITE);
    let start = stage.start;
    let found = |page: &Handle, found| Event::Found(Found::InPage(page.clone(), found), start);
    stage.take(0.2, found(&page, Page::HasPassword)).unwrap();
    assert_eq!(stage.next(), 1.1, "a new picture would be held too");
    stage.take(0.3, found(&page, Page::Clean)).unwrap();
    assert_eq!(stage.next(), 0.3);
    stage.look(0.3).unwrap();
    stage.take(0.32, found(&page, Page::Clean)).unwrap();
    assert_eq!(stage.next(), 5.3, "one at a time");
    stage.answer(0.35, Some(white()));
    assert_eq!(stage.shots().len(), 1);
    stage.take(0.4, found(&page, Page::Clean)).unwrap();
    assert_eq!(stage.next(), 1.35, "nothing is held any more");
}

/// Whoever waits for an app hears of a check later than it was done.
#[test]
fn a_page_is_harmless_for_a_while_after_it_was_checked() {
    let page: Handle = FakeElement::new("AXWebArea").titled("News");
    let mut stage = Stage::screen();
    stage.focus(Focus::Page(page.clone()));
    stage.change(0.05, WHITE);
    let checked = Event::Found(Found::InPage(page, Page::Clean), stage.at(0.1));
    stage.take(0.9, checked).unwrap();
    stage.change(1.0, WHITE);
    assert_eq!(stage.shots().len(), 1);
    stage.change(1.2, 0);
    assert!(stage.shots().is_empty());
}

/// Nobody knows what had the keys then.
#[test]
fn a_picture_that_waited_for_long_does_not_leave_at_once() {
    let mut stage = Stage::screen();
    let taken = Event::Picture {
        pixels: white(),
        at: stage.at(0.1),
        is_new: true,
    };
    stage.take(0.5, taken).unwrap();
    assert!(stage.shots().is_empty());
}

/// On a busy Mac every app can be. The first picture has nothing to go by.
#[test]
fn pictures_leave_though_the_app_with_the_keys_is_always_late() {
    let mut stage = Stage::screen();
    stage.watcher.looker.took = Duration::from_millis(400);
    for (seconds, light) in [(0.1, WHITE), (0.6, 0), (1.1, WHITE)] {
        stage.change(seconds, light);
    }
    assert_eq!(stage.shots().len(), 2);

    let mut still = Stage::screen();
    still.watcher.looker.took = Duration::from_millis(400);
    still.change(0.1, WHITE);
    still.look(1.1).unwrap();
    still.answer(1.2, Some(white()));
    assert_eq!(still.shots().len(), 1);
    assert!(still.holds().is_empty());
}

#[test]
fn what_is_typed_into_a_password_field_does_not_count_as_a_change() {
    let mut stage = Stage::screen();
    stage.focus(Focus::Password(Rect::new(-220.0, 45.0, 20.0, 12.0)));
    stage.change(0.1, WHITE);
    let mut typed = white();
    typed.fill(
        Area {
            x: 44,
            y: 14,
            w: 20,
            h: 12,
        },
        0,
    );
    stage.picture(0.4, typed, true);
    assert_eq!(stage.shots().len(), 1);
}

#[test]
fn a_password_field_that_is_found_later_changes_a_still_picture() {
    let mut stage = Stage::app();
    stage.change(0.1, WHITE);
    let field = Rect::new(-220.0, 60.0, 20.0, 12.0);
    let found = Event::Found(Found::Fields(APP, vec![field]), stage.start);
    stage.take(0.2, found).unwrap();
    stage.stillness(1.2);
    let shots = stage.shots();
    assert!(light(&shots[1], 60, 50) < 10);
    assert!(shots[1].changed.is_some());
}

// Freefall itself

#[test]
fn a_drawing_comes_and_goes_with_whoever_may_see_it() {
    let mut stage = Stage::screen();
    let but_show = |stage: &mut Stage| match &stage.camera().shown.last().unwrap().of {
        Subject::Screen { but_show } => but_show.iter().copied().collect::<Vec<_>>(),
        Subject::App(_) => panic!("a screen"),
    };
    assert!(but_show(&mut stage).is_empty());
    stage.own.draw_on([7]);
    stage.change(1.1, WHITE);
    assert_eq!(but_show(&mut stage), [7]);
    assert!(stage.shots().is_empty(), "it is of before");
    stage.change(1.2, WHITE);
    stage.own.draw_on([]);
    stage.change(1.3, 0);
    stage.change(2.0, WHITE);
    assert_eq!(stage.shots().len(), 1, "never with a drawing that is not for the agent");
    stage.look(2.1).unwrap();
    assert!(but_show(&mut stage).is_empty());
    stage.change(2.2, WHITE);
    assert_eq!(stage.shots().len(), 1);
}

#[test]
fn a_window_of_freefall_that_the_camera_does_not_know_is_not_shown() {
    let us = process::id() as i32;
    let mut stage = Stage::of(Sight::Screen(None));
    stage.camera().hides_us = false;
    stage.look(0.0).unwrap();
    stage.change(0.1, WHITE);
    assert_eq!(stage.shots().len(), 1, "there is none");
    stage.own.draw_on([8]);
    stage.look(1.0).unwrap();
    stage.desk.show(window_of(us, 8));
    stage.change(1.1, WHITE);
    assert_eq!(stage.shots().len(), 1, "a drawing may be seen");
    stage.desk.show(window_of(us, 9));
    stage.change(1.2, 0);
    assert!(stage.shots().is_empty());
    stage.camera().hides_us = true;
    stage.look(2.2).unwrap();
    stage.change(2.3, 0);
    assert_eq!((stage.shown().len(), stage.shots().len()), (3, 1));
}

// Where it looks

#[test]
fn a_picture_of_something_else_is_dropped() {
    let mut stage = Stage::app();
    let older = Event::Picture {
        pixels: white(),
        at: stage.start - Duration::from_millis(1),
        is_new: true,
    };
    stage.take(0.1, older).unwrap();
    stage.picture(0.2, Drawing::blank(160, 118), true);
    assert!(stage.told().is_empty());
    stage.change(0.3, WHITE);
    let first = stage.shots().remove(0);
    assert_eq!(first.changed, Some([0, 0, 160, 120]), "the others left no trace");
}

#[test]
fn the_app_is_followed_to_another_display() {
    let mut stage = Stage::app();
    stage.change(0.1, WHITE);
    assert_eq!(stage.shots()[0].mapping.display, 1);
    stage.desk.close_window(1);
    stage.desk.open_window(1, APP, ON_SECOND);
    stage.change(1.2, WHITE);
    assert_eq!(stage.shown(), [1, 2]);
    assert_eq!(stage.next(), 1.45, "the stream gets a moment to bring one");
    let queued = Event::Picture {
        pixels: white(),
        at: stage.at(1.19),
        is_new: true,
    };
    stage.take(1.25, queued).unwrap();
    assert!(stage.told().is_empty(), "nothing of the first display leaves any more");
    assert_eq!(stage.next(), 1.5, "it says nothing of the second one");
    stage.change(1.3, WHITE);
    let shot = stage.shots().remove(0);
    assert_eq!((shot.mapping.display, shot.windows), (2, Some(1)));
    assert_eq!(shot.changed, Some([0, 0, 160, 120]));
    assert_eq!(stage.shown(), [1, 2]);
}

#[test]
fn an_app_that_cannot_be_followed_is_tried_again_and_told_of_once() {
    let mut stage = Stage::app();
    stage.desk.close_window(1);
    stage.desk.open_window(1, APP, ON_SECOND);
    stage.camera().refuses = Some(Refused::Failed);
    stage.change(1.1, WHITE);
    assert_eq!(stage.next(), 2.1);
    stage.change(1.5, WHITE);
    stage.look(2.1).unwrap();
    stage.change(2.2, WHITE);
    assert_eq!(stage.shown(), [1, 2, 2], "once a second");
    assert_eq!(stage.holds(), [Hold::CannotFollow]);
    assert!(stage.camera().asked.is_empty());
    // It comes back. What the camera was told in between is unknown.
    stage.desk.close_window(1);
    stage.desk.open_window(1, APP, ON_FIRST);
    stage.camera().refuses = None;
    stage.change(3.0, WHITE);
    assert!(stage.shots().is_empty());
    stage.look(3.1).unwrap();
    stage.change(3.2, WHITE);
    assert_eq!(stage.shown(), [1, 2, 2, 1]);
    assert_eq!(stage.shots()[0].mapping.display, 1);
}

#[test]
fn a_picture_asked_for_before_the_app_moved_is_dropped() {
    let mut stage = Stage::app();
    stage.look(1.1).unwrap();
    stage.desk.close_window(1);
    stage.desk.open_window(1, APP, ON_SECOND);
    stage.answer(1.2, Some(white()));
    assert_eq!(stage.shown(), [1, 2]);
    stage.answer(1.3, Some(white()));
    assert!(stage.shots().is_empty());
}

/// From the left edge of the first display, with the space around it.
fn wide(points: f64) -> Rect {
    Rect::new(-232.0, 48.0, points - 16.0, 44.0)
}

fn shown_wide(stage: &mut Stage) -> Vec<f64> {
    let views = stage.camera().shown.iter();
    views.map(|view| view.mapping.area.w).collect()
}

/// It has its full size only then.
#[test]
fn a_window_that_opens_is_shown_whole_once_it_has_grown() {
    let mut stage = Stage::of(Sight::App("Mail".into()));
    stage.place(wide(40.0));
    stage.look(0.0).unwrap();
    for (step, points) in (0..).zip([60.0, 68.0, 74.0, 78.0, 80.0]) {
        stage.place(wide(points));
        stage.picture(2.0 + f64::from(step) / 32.0, Drawing::blank(80, 120), true);
    }
    assert_eq!(shown_wide(&mut stage), [40.0]);
    // Nothing moves any more, so no picture comes that could tell.
    assert_eq!(stage.next(), 2.165);
    stage.wake(2.165).unwrap();
    assert_eq!(shown_wide(&mut stage), [40.0, 80.0]);
    assert!(stage.camera().asked.is_empty(), "the stream brings one");
    stage.shots();
    stage.change(2.2, WHITE);
    assert_eq!(stage.shots()[0].mapping.area, FIRST.area);
    assert_eq!(stage.next(), 3.2);
}

#[test]
fn a_window_that_went_back_is_where_the_camera_looks() {
    let mut stage = Stage::app();
    stage.place(wide(56.0));
    stage.change(0.5, WHITE);
    stage.place(wide(60.0));
    stage.wake(0.54).unwrap();
    assert_eq!(stage.next(), 0.58, "it was still on its way");
    stage.place(ON_FIRST);
    stage.wake(0.58).unwrap();
    assert_eq!((stage.next(), stage.shown().len()), (1.5, 1));
    assert!(stage.camera().asked.is_empty(), "the list of windows says it all");
}

#[test]
fn a_window_that_is_dragged_is_followed_once_a_second() {
    let mut stage = Stage::app();
    stage.place(wide(56.0));
    stage.change(0.5, WHITE);
    let shot = stage.shots().remove(0);
    assert_eq!(shot.mapping.area, FIRST.area, "it is on its way");
    assert!(
        light(&shot, 110, 60) < 10 && light(&shot, 60, 60) > 200,
        "black where it was"
    );
    for step in 1..56 {
        stage.place(wide(24.0 + f64::from(step)));
        stage.change(0.5 + f64::from(step) / 32.0, WHITE);
    }
    assert_eq!(shown_wide(&mut stage), [80.0, 56.0]);
}

#[test]
fn a_display_that_changes_is_measured_again_and_one_that_goes_away_is_lost() {
    let mut stage = Stage::screen();
    let sharper = Display { scale: 1.0, ..FIRST };
    stage.desk.have_displays(&[sharper, SECOND]);
    stage.change(1.1, WHITE);
    assert!(stage.shots().is_empty());
    stage.picture(1.2, Drawing::blank(80, 60), true);
    assert_eq!(stage.shots()[0].mapping.width, 80);
    stage.desk.have_displays(&[Display { scale: 1.5, ..FIRST }]);
    stage.picture(1.3, Drawing::new(80, 60, |_, _| 0), true);
    assert!(stage.shots().is_empty(), "its places would be wrong");
    stage.desk.have_displays(&[SECOND]);
    let end = stage.look(2.2).unwrap_err();
    assert_eq!(end, End::lost("Screen capture failed. Try reconnecting.", true));

    let mut stage = Stage::of(Sight::Screen(Some(2)));
    stage.look(0.0).unwrap();
    assert_eq!(stage.shown(), [2]);
    let mut stage = Stage::of(Sight::Screen(Some(3)));
    assert_eq!(stage.look(0.0), Err(end), "never another one instead");
}

#[test]
fn nothing_leaves_while_the_displays_are_asleep() {
    for sight in [Sight::Screen(None), Sight::App("Mail".into())] {
        let mut stage = Stage::of(sight);
        stage.look(0.0).unwrap();
        // The window is on its way when they go.
        stage.place(wide(56.0));
        stage.stillness(0.08);
        stage.place(ON_FIRST);
        stage.shots();
        stage.desk.have_displays(&[]);
        stage.change(0.1, WHITE);
        stage.look(1.1).unwrap();
        assert!(stage.shots().is_empty() && stage.camera().asked.is_empty());
        assert_eq!(stage.next(), 2.1);
        stage.desk.have_displays(&[FIRST, SECOND]);
        stage.look(2.1).unwrap();
        stage.answer(2.2, Some(white()));
        assert_eq!(stage.shots().len(), 1);
    }
}

// How it begins and ends

#[test]
fn an_app_gets_a_moment_to_show_its_window() {
    for name in ["Mail", "com.example.mail", "42"] {
        let mut stage = Stage::of(Sight::App(name.into()));
        stage.desk.quit(APP);
        stage.look(0.0).unwrap();
        assert_eq!(stage.next(), 0.25);
        stage.desk.open_app(APP, "Mail", "com.example.mail");
        stage.look(0.25).unwrap();
        assert!(stage.told().is_empty() && stage.shown().is_empty());
        stage.desk.open_window(1, APP, ON_FIRST);
        stage.camera().refuses = Some(Refused::Gone);
        stage.look(0.5).unwrap();
        stage.camera().refuses = None;
        stage.look(0.75).unwrap();
        assert!(matches!(&stage.told()[..], [Told::Bound(APP)]));
    }
    let mut stage = Stage::of(Sight::App("Mail".into()));
    stage.desk.close_window(1);
    stage.look(4.9).unwrap();
    let end = End::lost("Show the shared app's window", true);
    assert_eq!(stage.look(5.0), Err(end));
}

#[test]
fn a_capture_that_cannot_start_says_what_would_help() {
    for sight in [Sight::Screen(None), Sight::App("Mail".into())] {
        let start = |refuses| {
            let mut stage = Stage::of(sight.clone());
            stage.camera().refuses = Some(refuses);
            stage.look(0.0).unwrap_err()
        };
        let permission = End::lost("Check Screen Recording permission", false);
        assert_eq!(start(Refused::NotAllowed), permission);
        let failed = End::lost("Screen capture failed. Try reconnecting.", true);
        assert_eq!(start(Refused::Failed), failed);
    }
    let mut stage = Stage::app();
    stage.camera().refuses = Some(Refused::NotAllowed);
    stage.desk.close_window(1);
    stage.desk.open_window(1, APP, ON_SECOND);
    let end = stage.look(1.0).unwrap_err();
    assert!(matches!(end, End::Lost { again: false, .. }), "taken back while it ran");
}

#[test]
fn a_window_that_is_mostly_off_the_displays_is_shown_on_the_main_one() {
    let mut stage = Stage::of(Sight::App("Mail".into()));
    stage.desk.close_window(1);
    stage.desk.open_window(1, APP, Rect::new(-300.0, 40.0, 100.0, 60.0));
    stage.look(0.0).unwrap();
    assert_eq!(stage.shown(), [1]);
}

#[test]
fn nothing_of_an_app_leaves_once_it_has_ended() {
    let mut stage = Stage::app();
    let desk = stage.desk.clone();
    stage.watcher.looker.meanwhile = Box::new(move || desk.quit(APP));
    let picture = Event::Picture {
        pixels: white(),
        at: stage.at(0.1),
        is_new: true,
    };
    let end = stage.take(0.1, picture).unwrap_err();
    assert!(matches!(end, End::Lost { why, .. } if why.contains("the target app exited")));
    assert!(stage.told().is_empty());
}

#[test]
fn an_app_that_ended_is_not_looked_for_again() {
    let gone = |again| Err(End::lost("capture stopped: the target app exited", again));
    // A name can come back; a process id would be somebody else.
    for (name, again) in [("Mail", true), ("42", false)] {
        let mut stage = Stage::of(Sight::App(name.into()));
        stage.look(0.0).unwrap();
        stage.desk.quit(APP);
        assert_eq!(stage.look(1.0), gone(again));
        stage.desk.open_app(APP, "Mail", "com.example.mail");
        stage.desk.open_window(1, APP, ON_FIRST);
        assert_eq!(stage.look(1.1), gone(again), "not even with the same id");
        let end = Event::Ended(End::lost("capture stopped: gone", true));
        assert_eq!(stage.take(1.2, end), gone(again), "that is why the stream ended");
    }
}

#[test]
fn a_stream_that_ends_says_why() {
    let mut stage = Stage::screen();
    let end = || End::lost("capture stopped: by the user", false);
    assert_eq!(stage.take(1.0, Event::Ended(end())), Err(end()));
}
