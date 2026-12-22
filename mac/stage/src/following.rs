//! Drawings move with what they were drawn on, and go when that is gone.

use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_lines::drawing;
use freefall_protocol::brain::{DrawBy, DrawEvent, DrawKind};
use freefall_system::{Attribute, Desk, Display, Handle, Rect, Unanswered, Window};

use crate::board::{Board, Item, event};
use crate::geometry::display_of;
use crate::placing::{self, Ground};
use crate::shape::Shape;

/// Standing still for so long, a drawing has moved: the brain hears it once.
const SETTLED: Duration = Duration::from_millis(500);

/// What a drawing hangs on, and where that was.
#[derive(Default)]
pub(crate) enum Host {
    #[default]
    Nothing,
    Window {
        id: u32,
        area: Rect,
    },
    Element {
        element: Handle,
        area: Rect,
        /// Draws it again when the element moves.
        line: drawing::Drawing,
        window: Option<u32>,
    },
}

impl Host {
    /// An element's drawing moves with it, also inside its window.
    pub fn new(window: Option<Window>, element: Option<(&Handle, Option<Rect>)>, line: &drawing::Drawing) -> Host {
        match (element, window) {
            (Some((element, Some(area))), window) => Host::Element {
                element: element.clone(),
                area,
                line: line.clone(),
                window: window.map(|window| window.id),
            },
            (_, Some(Window { id, area, .. })) => Host::Window { id, area },
            (_, None) => Host::Nothing,
        }
    }

    pub fn window_id(&self) -> Option<u32> {
        match self {
            Host::Nothing => None,
            Host::Window { id, .. } => Some(*id),
            Host::Element { window, .. } => *window,
        }
    }

    /// What is drawn on it now that it is there. `None`: it has not moved.
    fn moved(&mut self, now: Rect, shape: &Shape, displays: &[Display]) -> Option<Shape> {
        match self {
            Host::Nothing => None,
            Host::Window { area, .. } => {
                let (dx, dy) = (now.x - area.x, now.y - area.y);
                if dx.abs().max(dy.abs()) <= 0.5 {
                    return None;
                }
                *area = now;
                Some(shape.moved(dx, dy))
            }
            Host::Element { area, line, .. } => {
                let changes = [now.x - area.x, now.y - area.y, now.w - area.w, now.h - area.h];
                if changes.iter().all(|change| change.abs() <= 1.0) {
                    return None;
                }
                *area = now;
                let display = display_of(now.center(), displays)?.area;
                placing::shape(line, Ground::Element { area: now, display })
            }
        }
    }
}

/// What the drawings hang on. Looking at it blocks, so it is for another
/// thread.
pub struct Watch(Vec<(u64, On)>);

enum On {
    Window(u32),
    Element(Handle, Option<u32>),
}

/// What a [`Watch`] saw.
pub struct Seen {
    displays: Vec<Display>,
    marks: Vec<(u64, Found)>,
}

enum Found {
    At(Rect),
    /// Closed, or out of sight.
    Gone,
    /// Its app does not say.
    Unknown,
}

impl Watch {
    /// How often to look: a drawing that lags more looks loose.
    pub const EVERY: Duration = Duration::from_millis(125);

    pub fn look(self, desk: &dyn Desk) -> Seen {
        let on_windows = |(_, on): &(u64, On)| matches!(on, On::Window(_) | On::Element(_, Some(_)));
        let windows = if self.0.iter().any(on_windows) {
            desk.windows()
        } else {
            Vec::new()
        };
        let area = |id: u32| windows.iter().find(|window| window.id == id).map(|window| window.area);
        let find = |(mark, on): (u64, On)| {
            let found = match on {
                On::Window(id) => area(id).map_or(Found::Gone, Found::At),
                On::Element(_, Some(id)) if area(id).is_none() => Found::Gone,
                On::Element(element, _) => find(&element),
            };
            (mark, found)
        };
        Seen {
            marks: self.0.into_iter().map(find).collect(),
            displays: desk.displays(),
        }
    }
}

fn find(element: &Handle) -> Found {
    let answers = element.ask(&["AXPosition", "AXSize"]);
    match &answers[..] {
        [Ok(Some(Attribute::Point(at))), Ok(Some(Attribute::Size(w, h)))] if *w > 0.0 => {
            Found::At(Rect::new(at.x, at.y, *w, *h))
        }
        _ if answers
            .iter()
            .any(|answer| matches!(answer, Err(Unanswered::NoReply | Unanswered::NotAllowed))) =>
        {
            Found::Unknown
        }
        _ => Found::Gone,
    }
}

impl Board {
    /// `None`: nothing to look at.
    pub fn watch(&self) -> Option<Watch> {
        let on = |host: &Host| match host {
            Host::Nothing => None,
            Host::Window { id, .. } => Some(On::Window(*id)),
            Host::Element { element, window, .. } => Some(On::Element(element.clone(), *window)),
        };
        let watched = self
            .items
            .iter()
            .filter_map(|item| Some((item.mark.number, on(&item.host)?)));
        let watched: Vec<_> = watched.collect();
        (!watched.is_empty()).then_some(Watch(watched))
    }

    /// Returns what the brain has to hear.
    pub fn follow(&mut self, seen: Seen, now: Instant) -> Vec<DrawEvent> {
        let mut gone = Vec::new();
        for (number, found) in seen.marks {
            let Some(item) = self.items.iter_mut().find(|item| item.mark.number == number) else {
                continue;
            };
            let shape = match found {
                Found::At(area) => item.host.moved(area, &item.mark.drawing.shape, &seen.displays),
                Found::Unknown => None,
                Found::Gone => {
                    gone.push(number);
                    None
                }
            };
            if let Some(shape) = shape {
                let mark = Arc::make_mut(&mut item.mark);
                let center = shape.bounds().map(Rect::center);
                let home = center.and_then(|center| display_of(center, &seen.displays));
                mark.home = home.unwrap_or(mark.home);
                mark.drawing.shape = shape;
                item.moved = Some(now);
            }
        }
        let gone = self.take(|item| gone.contains(&item.mark.number));
        let mut events: Vec<DrawEvent> = gone.map(|names| told(DrawKind::Dismissed, names)).into_iter().collect();

        let is_over = |at: &mut Instant| now.saturating_duration_since(*at) >= SETTLED;
        let settle = |item: &mut Item| {
            let settled = item.moved.take_if(is_over);
            settled.map(|_| item.mark.drawing.name.clone())
        };
        let settled: Vec<Option<String>> = self.items.iter_mut().filter_map(settle).collect();
        let named: Vec<String> = settled.iter().flatten().cloned().collect();
        if !named.is_empty() {
            events.push(told(DrawKind::Moved, named));
        }
        if settled.contains(&None) {
            events.push(told(DrawKind::Moved, Vec::new()));
        }
        events
    }
}

fn told(kind: DrawKind, names: Vec<String>) -> DrawEvent {
    event(kind, names, DrawBy::Client)
}

#[cfg(test)]
mod tests {
    use freefall_system::Point;
    use freefall_system::testing::{FakeDesk, FakeElement};

    use super::*;
    use crate::drawing::Drawing;
    use crate::testing::drawing;

    const HOME: Display = Display {
        id: 1,
        area: Rect::new(0.0, 0.0, 1440.0, 900.0),
        scale: 2.0,
    };
    const WINDOW: Rect = Rect::new(0.0, 0.0, 600.0, 400.0);
    const BUTTON: Rect = Rect::new(100.0, 100.0, 80.0, 24.0);

    fn a_box(name: Option<&str>) -> Drawing {
        Drawing {
            name: name.map(str::to_owned),
            ..Drawing::plain(Shape::Box(BUTTON), "")
        }
    }

    fn on_window(board: &mut Board, name: Option<&str>) {
        let host = Host::Window { id: 7, area: WINDOW };
        board.add(a_box(name), HOME, host, Instant::now()).unwrap();
    }

    fn on_element(board: &mut Board, element: Handle, window: Option<u32>) {
        let line = drawing("box #1");
        let host = Host::Element {
            element,
            area: BUTTON,
            line,
            window,
        };
        board.add(a_box(Some("button")), HOME, host, Instant::now()).unwrap();
    }

    fn follow(board: &mut Board, desk: &FakeDesk, now: Instant) -> Vec<DrawEvent> {
        let seen = board.watch().unwrap().look(desk);
        board.follow(seen, now)
    }

    fn told(kind: DrawKind, ids: &[&str]) -> DrawEvent {
        super::told(kind, ids.iter().map(|id| id.to_string()).collect())
    }

    fn place(board: &Board) -> Rect {
        board.marks()[0].drawing.shape.bounds().unwrap()
    }

    #[test]
    fn the_brain_hears_of_a_move_once_when_it_is_over() {
        let desk = FakeDesk::new();
        let mut board = Board::default();
        on_window(&mut board, Some("save"));
        on_window(&mut board, None);
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        for step in 0..=8u32 {
            desk.close_window(7);
            desk.open_window(7, 50, Rect::new(f64::from(step) * 5.0, 0.0, 600.0, 400.0));
            assert_eq!(
                follow(&mut board, &desk, at(u64::from(step) * 125)),
                [],
                "it still moves"
            );
        }
        assert_eq!(place(&board), Rect::new(140.0, 100.0, 80.0, 24.0));
        assert_eq!(follow(&mut board, &desk, at(1499)), []);
        assert_eq!(
            follow(&mut board, &desk, at(1500)),
            [told(DrawKind::Moved, &["save"]), told(DrawKind::Moved, &[])]
        );
        assert_eq!(follow(&mut board, &desk, at(3000)), []);
    }

    #[test]
    fn it_goes_with_its_window() {
        let desk = FakeDesk::new();
        desk.open_window(7, 50, WINDOW);
        let mut board = Board::default();
        on_window(&mut board, Some("a"));
        on_window(&mut board, Some("b"));
        let now = Instant::now();
        assert_eq!(follow(&mut board, &desk, now), []);
        desk.close_window(7);
        assert_eq!(follow(&mut board, &desk, now), [told(DrawKind::Dismissed, &["a", "b"])]);
        assert!(board.watch().is_none());
    }

    #[test]
    fn it_follows_its_element_inside_the_window() {
        let desk = FakeDesk::new();
        desk.open_window(7, 50, WINDOW);
        let button = FakeElement::new("AXButton").placed(BUTTON);
        let mut board = Board::default();
        on_element(&mut board, button.clone(), Some(7));
        let now = Instant::now();
        assert_eq!(follow(&mut board, &desk, now), []);
        assert_eq!(place(&board), BUTTON, "as it was drawn, while nothing moves");
        assert_eq!(button.reads(), 1, "in one message");
        button.clone().placed(Rect::new(100.0, 60.0, 80.0, 24.0));
        follow(&mut board, &desk, now);
        assert_eq!(
            place(&board),
            Rect::new(96.0, 56.0, 88.0, 32.0),
            "around it, where it is now"
        );
        button.forget();
        assert_eq!(follow(&mut board, &desk, now), [told(DrawKind::Dismissed, &["button"])]);
    }

    #[test]
    fn an_app_that_does_not_answer_keeps_its_drawing() {
        let desk = FakeDesk::new();
        let mut board = Board::default();
        for why in [Unanswered::NoReply, Unanswered::NotAllowed] {
            let button = FakeElement::new("AXButton").placed(BUTTON).silent_on("AXPosition", why);
            on_element(&mut board, button, None);
            assert_eq!(follow(&mut board, &desk, Instant::now()), []);
            assert_eq!(board.marks().len(), 1);
        }
        for gone in [
            FakeElement::new("AXButton")
                .placed(BUTTON)
                .silent_on("AXSize", Unanswered::Failed),
            FakeElement::new("AXButton").placed(Rect::at(Point::new(5.0, 5.0))),
        ] {
            on_element(&mut board, gone, None);
            follow(&mut board, &desk, Instant::now());
            assert!(board.marks().is_empty());
        }
    }

    #[test]
    fn an_element_goes_with_its_window() {
        let desk = FakeDesk::new();
        let mut board = Board::default();
        on_element(&mut board, FakeElement::new("AXButton").placed(BUTTON), Some(7));
        follow(&mut board, &desk, Instant::now());
        assert!(
            board.marks().is_empty(),
            "a window in the Dock still tells where its buttons were"
        );
    }

    #[test]
    fn it_takes_its_words_to_the_other_display() {
        let desk = FakeDesk::new();
        let right = Display {
            id: 2,
            area: Rect::new(1440.0, 0.0, 1000.0, 900.0),
            scale: 1.0,
        };
        desk.add_display(right);
        desk.open_window(7, 50, Rect::new(1500.0, 0.0, 600.0, 400.0));
        let mut board = Board::default();
        on_window(&mut board, None);
        follow(&mut board, &desk, Instant::now());
        assert_eq!(board.marks()[0].home, right);
    }

    #[test]
    fn what_was_seen_is_not_about_a_newer_drawing() {
        let desk = FakeDesk::new();
        let mut board = Board::default();
        on_window(&mut board, Some("a"));
        let before = board.watch().unwrap().look(&desk);
        on_window(&mut board, Some("a"));
        assert_eq!(board.follow(before, Instant::now()), []);
        assert_eq!(board.marks().len(), 1);
    }

    #[test]
    fn nothing_is_looked_at_for_a_drawing_on_nothing() {
        let mut board = Board::default();
        assert!(board.watch().is_none());
        board.add(a_box(None), HOME, Host::Nothing, Instant::now()).unwrap();
        assert!(board.watch().is_none());
    }
}
