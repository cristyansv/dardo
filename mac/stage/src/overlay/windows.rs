//! All that is over the screen now, window by window.

use std::rc::Rc;
use std::time::Instant;

use freefall_system::{Display, OwnWindows, Point, Rect};
use objc2::MainThreadMarker;

use super::answer::OnAnswer;
use super::catcher::{Catcher, Clicked};
use super::companion::OnCompanion;
use super::cover::Cover;
use super::panel::{Level, Setting, Window};
use super::plan::OnPlan;
use super::voice_over::{self, announce};
use crate::announcer::Announcer;
use crate::geometry::display_of;
use crate::life::earliest;
use crate::motion::{Body, Motion};
use crate::paint::{Drawings, Rings};
use crate::press::Target;
use crate::scene::{Says, Scene};
use crate::taken::Taken;
use crate::theme::Look;
use crate::touch::{Touch, Waits};

pub(super) struct Windows {
    setting: Setting,
    motion: Motion,
    companion: Option<OnCompanion>,
    rings: Vec<Sheet<Rings>>,
    drawings: Vec<Sheet<Drawings>>,
    plan: OnPlan,
    answer: OnAnswer,
    catcher: Catcher,
    announcer: Announcer,
    /// What the pointer is on.
    over: Option<Waits>,
    hears: Hears,
    /// The windows with drawings that a screenshot may show.
    seen: Vec<u32>,
}

/// Who hears what the user does.
#[derive(Clone)]
pub(super) struct Hears {
    pub touch: Rc<dyn Fn(Touch)>,
    /// With VoiceOver.
    pub press: voice_over::Press,
    pub click: Clicked,
}

struct Sheet<Painter> {
    cover: Cover,
    painter: Painter,
}

impl Windows {
    /// None is there before the first [`renew`](Windows::renew).
    pub fn new(marker: MainThreadMarker, own: OwnWindows, is_unseen: bool, hears: Hears) -> Windows {
        Windows {
            setting: Setting {
                marker,
                own,
                look: Look::default(),
                displays: Rc::default(),
                is_unseen,
            },
            motion: Motion::default(),
            companion: None,
            rings: Vec::new(),
            drawings: Vec::new(),
            plan: OnPlan::default(),
            answer: OnAnswer::default(),
            catcher: Catcher::new(hears.click.clone()),
            announcer: Announcer::default(),
            over: None,
            hears,
            seen: Vec::new(),
        }
    }

    /// The Mac may look different now. `displays`: the main one first.
    pub fn renew(&mut self, look: Look, displays: Vec<Display>) {
        let look = Look {
            text_size: self.setting.look.text_size,
            ..look
        };
        if self.setting.look != look || *self.setting.displays != *displays {
            self.setting.displays = displays.into();
            self.wear(look);
        }
    }

    /// All of them are made again, to look like that.
    fn wear(&mut self, look: Look) {
        self.setting.look = look;
        self.companion = None;
        self.rings.clear();
        self.drawings.clear();
        self.plan.clear();
        self.answer.clear();
        self.catcher.lie(&self.setting, None);
    }

    /// Returns when it looks different the next time by itself.
    pub fn show(&mut self, scene: &Scene, pointer: Point, now: Instant) -> Option<Instant> {
        let look = Look {
            text_size: scene.choices.text_size,
            ..self.setting.look
        };
        if self.setting.look != look {
            self.wear(look);
        }
        let body = self.motion.step(scene, pointer, self.setting.look.is_still, now);
        let companion = self.show_companion(scene, &body, now);
        let rings = self.show_rings(scene, now);
        // Words make room for the answer that is there, and a new answer for
        // the words. Then those know what is around it.
        self.arrange_drawings(scene, now);
        let taken = |display| taken(&self.drawings, display);
        let (setting, touch) = (&self.setting, &self.hears.touch);
        let plan = self.plan.show(scene, setting, touch, body.pose.tip, taken, now);
        let list = self.plan.area();
        let taken = |display: Display| Taken {
            list: list.filter(|list| display.area.contains(list.center())),
            ..taken(display)
        };
        let answer = self.answer.show(scene, setting, touch, taken, now);
        let drawings = self.show_drawings(scene, now);
        if let Some(new) = self.announcer.read(scene, now) {
            announce(self.setting.marker, &new);
        }
        let says = self.announcer.changes(scene, now);
        earliest([body.changes, companion, plan, answer, rings, drawings, says])
    }

    fn show_companion(&mut self, scene: &Scene, body: &Body, now: Instant) -> Option<Instant> {
        // A click is seen where it lands, also when the companion is not.
        let is_there = scene.shows_companion() || body.ripple.is_some();
        let display = display_of(body.pose.tip, &self.setting.displays).filter(|_| is_there);
        if self.companion.as_ref().map(|shown| shown.cover.display) != display {
            self.companion = display.map(|display| OnCompanion::new(&self.setting, display));
        }
        let shown = self.companion.as_mut()?;
        shown.show(scene, body, &self.setting, &self.hears.press, now)
    }

    fn show_rings(&mut self, scene: &Scene, now: Instant) -> Option<Instant> {
        let make = |display| {
            let painter = Rings::new(self.setting.canvas(display), display);
            let cover = Cover::new(&self.setting, Level::Drawings, display, &painter.layer);
            Sheet { cover, painter }
        };
        let is_on = |display| Rings::are_on(scene, display, now);
        keep(&mut self.rings, &self.setting.displays, is_on, make);
        let mut next = None;
        for Sheet { cover, painter } in &mut self.rings {
            next = earliest([next, painter.show(scene, now)]);
            // They are for the user: the model knows where it looks.
            cover.window.let_see(scene.choices.companion_seen);
            cover.window.show();
        }
        next
    }

    fn arrange_drawings(&mut self, scene: &Scene, now: Instant) {
        let make = |display| {
            let painter = Drawings::new(self.setting.canvas(display), display);
            let cover = Cover::new(&self.setting, Level::Drawings, display, &painter.layer);
            Sheet { cover, painter }
        };
        let is_on = |display| Drawings::are_on(scene, display, now);
        keep(&mut self.drawings, &self.setting.displays, is_on, make);
        for Sheet { painter, .. } in &mut self.drawings {
            painter.arrange(scene, self.answer.area(), now);
        }
    }

    fn show_drawings(&mut self, scene: &Scene, now: Instant) -> Option<Instant> {
        let mut next = None;
        for Sheet { cover, painter } in &mut self.drawings {
            next = earliest([next, painter.show(scene, self.answer.area(), now)]);
            cover.tell_notes(painter.notes(), &self.setting);
            cover.window.let_see(scene.choices.drawings_seen);
            cover.window.show();
        }
        next
    }

    /// `pointer`: where the user has it. `None`: Freefall took it there, and
    /// its clicks are for the apps. Returns when it looks different the next
    /// time by itself.
    pub fn hover(&mut self, scene: &Scene, pointer: Option<Point>, now: Instant) -> Option<Instant> {
        let on = pointer.and_then(|place| self.at(place, now));
        let drawing = match on {
            Some((Target::Drawing(number), _)) => Some(number),
            _ => None,
        };
        for sheet in &mut self.drawings {
            sheet.painter.hover(drawing);
        }
        self.catcher.lie(&self.setting, on.map(|(_, area)| area));
        self.plan.catch(pointer);
        let is_on_pill = matches!(on, Some((Target::Pill(_), _)));
        let over = pointer.and_then(|place| self.waits(scene, place, is_on_pill, now));
        if self.over != over {
            self.over = over;
            (self.hears.touch)(Touch::Over(over));
        }
        self.tell_seen(scene);
        let look = self.setting.look;
        let answer = self.answer.hover(matches!(over, Some(Waits::Answer(_))), look, now);
        earliest([answer, self.plan.hover(over == Some(Waits::Plan), look, now)])
    }

    /// What the pointer is on there, and does not go meanwhile.
    fn waits(&self, scene: &Scene, place: Point, is_on_pill: bool, now: Instant) -> Option<Waits> {
        if let Some(question) = scene.question.as_ref().filter(|_| is_on_pill) {
            return Some(Waits::Question(question.wait.since));
        }
        let answer = self.answer.area().filter(|(_, area)| area.contains(place));
        if let Some((number, _)) = answer {
            return Some(Waits::Answer(number));
        }
        if self.plan.is_at(place) {
            return Some(Waits::Plan);
        }
        self.companion.as_ref().filter(|shown| shown.says_at(place))?;
        to_read(scene, now).map(Waits::Words)
    }

    /// What there is to press at a place, and how much around it is on that
    /// too.
    pub fn at(&self, place: Point, now: Instant) -> Option<(Target, Rect)> {
        let pill = self.companion.as_ref().and_then(|shown| shown.at(place));
        // A card lies over the drawings, and takes its clicks itself.
        let is_on_answer = self.answer.area().is_some_and(|(_, area)| area.contains(place));
        if pill.is_some() || is_on_answer || self.plan.is_at(place) {
            return pill;
        }
        let drawing = self.drawings.iter().find_map(|sheet| sheet.painter.at(place, now));
        drawing.map(|(number, area)| (Target::Drawing(number), area))
    }

    fn tell_seen(&mut self, scene: &Scene) {
        let covers = self.drawings.iter().map(|sheet| &sheet.cover.window);
        let drawn_on = covers.chain(self.answer.window()).map(Window::number);
        let seen: Vec<_> = drawn_on.filter(|_| scene.choices.drawings_seen).collect();
        if seen != self.seen {
            self.setting.own.draw_on(seen.iter().copied());
            self.seen = seen;
        }
    }

    /// Whether it matters where the pointer goes.
    pub fn follows_pointer(&self, scene: &Scene, now: Instant) -> bool {
        let companion = self.companion.as_ref();
        scene.shows_companion() && scene.follows_pointer(scene.moods.at(now).mood)
            || companion.is_some_and(OnCompanion::has_pill)
            || companion.is_some() && to_read(scene, now).is_some()
            || self.answer.area().is_some()
            || self.plan.area().is_some()
            || !self.drawings.is_empty()
    }

    /// Where most of it moves. `None`: there is no display at all.
    pub fn display(&self) -> Option<Display> {
        let companion = self.companion.as_ref().map(|shown| shown.cover.display);
        companion
            .or_else(|| self.drawings.first().map(|sheet| sheet.cover.display))
            .or_else(|| self.setting.displays.first().copied())
    }

    /// The main display.
    pub fn main(&self) -> Rect {
        self.setting.main()
    }
}

/// When the words by the companion came up, if they are there to be read.
fn to_read(scene: &Scene, now: Instant) -> Option<Instant> {
    match scene.says(now)? {
        Says::Bubble(bubble) if bubble.is_to_read() => Some(bubble.up),
        _ => None,
    }
}

/// What the agent has drawn on a display.
fn taken(drawings: &[Sheet<Drawings>], display: Display) -> Taken {
    let there = drawings.iter().find(|sheet| sheet.cover.display == display);
    there.map(|sheet| sheet.painter.taken()).unwrap_or_default()
}

/// One for each display where there is something to paint.
fn keep<Painter>(
    sheets: &mut Vec<Sheet<Painter>>,
    displays: &[Display],
    is_on: impl Fn(Display) -> bool,
    make: impl Fn(Display) -> Sheet<Painter>,
) {
    sheets.retain(|sheet| is_on(sheet.cover.display));
    for display in displays {
        if is_on(*display) && !sheets.iter().any(|sheet| sheet.cover.display == *display) {
            sheets.push(make(*display));
        }
    }
}
