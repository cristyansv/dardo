//! The list of what the agent does, or of what is new, in a window of its own.
//! The clicks of the user end there, and those of the agent are for what lies
//! under it.

use std::rc::Rc;
use std::time::{Duration, Instant};

use freefall_system::{Display, Point, Rect};
use objc2_foundation::NSPoint;

use super::checklist::Checklist;
use super::panel::{Level, Setting, Window};
use super::watching::hear_moves;
use crate::geometry::{Size, display_of};
use crate::layout::places;
use crate::life::{Presence, earliest, ease_out, share};
use crate::list::List;
use crate::paint::{Around, point};
use crate::scene::Scene;
use crate::sheet::Sheet;
use crate::standing::Standing;
use crate::taken::Taken;
use crate::theme::Look;
use crate::touch::Touch;

/// Around where the agent acts, so much is worth to be seen.
const ACTS: f64 = 24.0;
/// Around the card, for its shadow. That of an answer is among the drawings.
const ROOM: f64 = 60.0;
/// How long it takes to be as large as other parts need.
const GROWS: Duration = Duration::from_millis(200);

#[derive(Default)]
pub(super) struct OnPlan {
    shown: Option<Shown>,
    /// Of the button on its card, also when a list with other parts comes in
    /// its place.
    button: Presence,
}

struct Shown {
    says: Vec<String>,
    is_short: bool,
    card: Checklist,
    around: Around,
    window: Window,
    /// It stays on this one.
    home: Display,
    /// By its display.
    standing: Standing<Rect>,
    /// Where the one before it was, and until when.
    before: Option<(Rect, Instant)>,
    /// Where one sees it.
    at: Rect,
}

impl OnPlan {
    /// `near`: where the companion is, for a list that comes up. `taken`: what
    /// it leaves free on each display. Returns when it looks different the next
    /// time by itself.
    pub fn show(
        &mut self,
        scene: &Scene,
        setting: &Setting,
        touch: &Rc<dyn Fn(Touch)>,
        near: Point,
        taken: impl Fn(Display) -> Taken,
        now: Instant,
    ) -> Option<Instant> {
        let near = self.shown.as_ref().map_or(near, |shown| shown.home.area.center());
        let list = scene.list(now).zip(display_of(near, &setting.displays));
        let Some((list, home)) = list else {
            self.clear();
            return None;
        };
        let (shown, _before) = match self.shown.take() {
            Some(shown) if shown.is_of(&list) && shown.home == home => (shown, None),
            // That one goes when this one is there.
            before => (Shown::new(setting, home, &list, touch, before.as_ref(), now), before),
        };
        let shown = self.shown.insert(shown);
        let turns = shown.card.show(&list, now);
        let life = list.life.seen_with(setting.look);
        shown.window.fade(life.opacity(now));
        let mut taken = taken(home);
        let acts = scene.trip.as_ref().and_then(|trip| trip.to);
        taken.shapes.extend(acts.map(|at| Rect::at(at).grown(ACTS)));
        let grows = shown.place(&taken, now);
        // As all that is about what the agent does. The model knows it.
        shown.window.let_see(scene.choices.companion_seen);
        shown.window.show();
        earliest([life.changes(now), turns, grows])
    }

    pub fn clear(&mut self) {
        *self = OnPlan::default();
    }

    /// `is_on`: the user has the pointer on it. Returns when it looks different
    /// the next time by itself.
    pub fn hover(&mut self, is_on: bool, look: Look, now: Instant) -> Option<Instant> {
        let card = &mut self.shown.as_mut()?.card;
        card.follow(is_on, &mut self.button, look, now)
    }

    pub fn area(&self) -> Option<Rect> {
        self.shown.as_ref().map(|shown| shown.standing.area())
    }

    pub fn is_at(&self, place: Point) -> bool {
        self.area().is_some_and(|area| area.contains(place))
    }

    /// `pointer`: where the user has it. `None`: Freefall took it there.
    pub fn catch(&self, pointer: Option<Point>) {
        if let Some(shown) = &self.shown {
            shown.window.take_clicks(pointer.is_some_and(|place| self.is_at(place)));
        }
    }
}

impl Shown {
    /// `before`: the one whose place it takes.
    fn new(
        setting: &Setting,
        home: Display,
        list: &List,
        touch: &Rc<dyn Fn(Touch)>,
        before: Option<&Shown>,
        now: Instant,
    ) -> Shown {
        let canvas = setting.canvas(home);
        let card = Checklist::new(setting.marker, canvas, list, home.area, touch.clone());
        let plate = &card.plate;
        if setting.look.is_glass() {
            plate.blur(setting.marker);
        }
        hear_moves(&plate.view);
        let whole = Size::new(plate.size.w + 2.0 * ROOM, plate.size.h + 2.0 * ROOM);
        let sheet = Sheet::new(setting.marker, whole);
        let around = plate.around(canvas);
        sheet.show(&around.layer);
        sheet.addSubview(&plate.view);
        // It is in the same corner.
        let before = before.filter(|before| before.home == home).map(|before| before.at);
        let same = before.and_then(|before| {
            let shared = |place: &Rect| place.common(before).map_or(0.0, Rect::surface);
            let places = places(plate.size, home.area, None);
            places.max_by(|this, that| shared(this).total_cmp(&shared(that)))
        });
        let standing = same.map_or_else(Standing::nowhere, |same| Standing::at(home.area, same));
        Shown {
            says: list.says().map(String::from).collect(),
            is_short: list.is_short,
            window: Window::new(setting, Level::List, &sheet, whole.at(0.0, 0.0), None),
            card,
            around,
            home,
            standing,
            before: before.filter(|_| !setting.look.is_still).map(|before| (before, now)),
            at: Rect::default(),
        }
    }

    fn is_of(&self, list: &List) -> bool {
        list.says().eq(&self.says) && list.is_short == self.is_short
    }

    /// Returns when it is somewhere else by itself.
    fn place(&mut self, taken: &Taken, now: Instant) -> Option<Instant> {
        let (size, display) = (self.card.plate.size, self.home.area);
        let best = || taken.best(places(size, display, None));
        let area = self.standing.stand(display, taken, best);
        let way = self.before.map_or(1.0, |(_, since)| share(since, GROWS, now));
        // It does not fly from one corner to another.
        let is_near = |from: &Rect| {
            let is_beside = from.x == area.x || from.right() == area.right();
            is_beside && (from.y == area.y || from.bottom() == area.bottom())
        };
        let from = self.before.map(|(before, _)| before);
        let from = from.filter(|from| way < 1.0 && is_near(from)).unwrap_or(area);
        let along = |from: f64, to: f64| from + (to - from) * ease_out(way);
        let at = Rect {
            x: along(from.x, area.x),
            y: along(from.y, area.y),
            w: along(from.w, area.w),
            h: along(from.h, area.h),
        };
        if self.at != at {
            self.at = at;
            self.window.place(from.with(area).grown(ROOM));
            let window = self.window.area();
            let place = Point::new(at.x - window.x, at.y - window.y);
            self.card.plate.view.setFrameOrigin(NSPoint::new(place.x, place.y));
            self.around.layer.setPosition(point(place));
            self.card.plate.fit(Size::new(at.w, at.h), &self.around);
        }
        (from != area).then_some(now)
    }
}
