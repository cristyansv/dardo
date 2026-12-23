//! The list of what the agent does, in a window of its own. The clicks of the
//! user end there, and those of the agent are for what lies under it.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use freefall_system::{Display, Point, Rect};
use objc2_foundation::NSPoint;

use super::checklist::Checklist;
use super::panel::{Level, Setting, Window};
use super::watching::hear_moves;
use crate::geometry::{Size, display_of};
use crate::layout::places;
use crate::paint::point;
use crate::plan::Plan;
use crate::scene::Scene;
use crate::sheet::Sheet;
use crate::standing::Standing;
use crate::taken::Taken;
use crate::touch::Touch;

/// Around where the agent acts, so much is worth to be seen.
const ACTS: f64 = 24.0;
/// Around the card, for its shadow. That of an answer is among the drawings.
const ROOM: f64 = 60.0;

#[derive(Default)]
pub(super) struct OnPlan(Option<Shown>);

struct Shown {
    steps: Arc<[String]>,
    card: Checklist,
    window: Window,
    /// It stays on this one.
    home: Display,
    /// By its display.
    standing: Standing<Rect>,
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
        let near = self.0.as_ref().map_or(near, |shown| shown.home.area.center());
        let list = scene.list(now).zip(display_of(near, &setting.displays));
        let Some(((plan, life), home)) = list else {
            self.clear();
            return None;
        };
        let (shown, _before) = match self.0.take() {
            Some(shown) if shown.steps == plan.steps && shown.home == home => (shown, None),
            // That one goes when this one is there.
            before => (Shown::new(setting, home, plan, touch, before.as_ref()), before),
        };
        let shown = self.0.insert(shown);
        shown.card.show(plan);
        let life = life.seen_with(setting.look);
        shown.window.fade(life.opacity(now));
        let mut taken = taken(home);
        let acts = scene.trip.as_ref().and_then(|trip| trip.to);
        taken.shapes.extend(acts.map(|at| Rect::at(at).grown(ACTS)));
        shown.place(&taken);
        // As all that is about what the agent does. The model knows it.
        shown.window.let_see(scene.choices.companion_seen);
        shown.window.show();
        life.changes(now)
    }

    pub fn clear(&mut self) {
        self.0 = None;
    }

    pub fn area(&self) -> Option<Rect> {
        self.0.as_ref().map(Shown::area)
    }

    pub fn is_at(&self, place: Point) -> bool {
        self.area().is_some_and(|area| area.contains(place))
    }

    /// `pointer`: where the user has it. `None`: Freefall took it there.
    pub fn catch(&self, pointer: Option<Point>) {
        if let Some(shown) = &self.0 {
            shown.window.take_clicks(pointer.is_some_and(|place| self.is_at(place)));
        }
    }
}

impl Shown {
    /// `before`: the one whose place it takes.
    fn new(setting: &Setting, home: Display, plan: &Plan, touch: &Rc<dyn Fn(Touch)>, before: Option<&Shown>) -> Shown {
        let canvas = setting.canvas(home);
        let card = Checklist::new(setting.marker, canvas, plan, home.area, touch.clone());
        let plate = &card.plate;
        if setting.look.is_glass() {
            plate.blur(setting.marker);
        }
        hear_moves(&plate.view);
        let whole = Size::new(plate.size.w + 2.0 * ROOM, plate.size.h + 2.0 * ROOM);
        let sheet = Sheet::new(setting.marker, whole);
        let around = plate.around(canvas);
        around.layer.setPosition(point(Point::new(ROOM, ROOM)));
        sheet.show(&around.layer);
        plate.view.setFrameOrigin(NSPoint::new(ROOM, ROOM));
        sheet.addSubview(&plate.view);
        // It is in the same corner.
        let before = before.filter(|before| before.home == home).map(Shown::area);
        let same = before.and_then(|before| {
            let shared = |place: &Rect| place.common(before).map_or(0.0, Rect::surface);
            let places = places(plate.size, home.area, None);
            places.max_by(|this, that| shared(this).total_cmp(&shared(that)))
        });
        let standing = same.map_or_else(Standing::nowhere, |same| Standing::at(home.area, same));
        Shown {
            steps: plan.steps.clone(),
            window: Window::new(setting, Level::List, &sheet, whole.at(0.0, 0.0), None),
            card,
            home,
            standing,
        }
    }

    fn area(&self) -> Rect {
        self.standing.area()
    }

    fn place(&mut self, taken: &Taken) {
        let (size, display) = (self.card.plate.size, self.home.area);
        let best = || taken.best(places(size, display, None));
        let area = self.standing.stand(display, taken, best);
        self.window.place(area.grown(ROOM));
    }
}
