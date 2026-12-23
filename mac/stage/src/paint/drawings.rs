//! All that the agent draws on a display.

use std::sync::Arc;
use std::time::Instant;

use freefall_system::{Display, Point, Rect};
use objc2::rc::Retained;
use objc2_quartz_core::CALayer;

use super::canvas::{Canvas, cover};
use super::drawn::Drawn;
use super::parts::close;
use crate::board::Mark;
use crate::geometry::Size;
use crate::layout::BADGE;
use crate::life::earliest;
use crate::scene::Scene;
use crate::shape::Shape;
use crate::taken::Taken;

/// One that is about to go does not take clicks any more.
const VISIBLE: f64 = 0.3;
/// How much around the pointer is its own when it is on a line.
const ON_LINE: Size = Size::new(8.0, 8.0);

pub(crate) struct Drawings {
    pub layer: Retained<CALayer>,
    canvas: Canvas,
    display: Display,
    marks: Vec<Shown>,
    close: Option<Close>,
}

struct Shown {
    mark: Arc<Mark>,
    /// Where its card is, if it is an answer.
    card: Option<Rect>,
    drawn: Drawn,
}

/// The button of the drawing with the pointer on it.
struct Close {
    number: u64,
    area: Rect,
    layer: Retained<CALayer>,
}

impl Drawings {
    pub fn new(canvas: Canvas, display: Display) -> Drawings {
        let layer = canvas.group();
        cover(&layer, display.area);
        layer.setGeometryFlipped(true);
        Drawings {
            layer,
            canvas,
            display,
            marks: Vec::new(),
            close: None,
        }
    }

    /// Whether anything of it is there now.
    pub fn are_on(scene: &Scene, display: Display, now: Instant) -> bool {
        on(scene, display, now).next().is_some()
    }

    /// `card`: the number of the answer, and where it is. Returns when it looks
    /// different the next time by itself.
    pub fn show(&mut self, scene: &Scene, card: Option<(u64, Rect)>, now: Instant) -> Option<Instant> {
        self.arrange(scene, card, now);
        let mut next = None;
        for Shown { mark, drawn, .. } in &self.marks {
            let life = mark.life.seen_with(self.canvas.look);
            drawn.show(&mark.drawing.shape, life.drawn(now), life.opacity(now));
            next = earliest([next, life.changes(now)]);
        }
        next
    }

    /// What was painted before is painted again only when it is another, or
    /// when its words have to make room.
    pub fn arrange(&mut self, scene: &Scene, card: Option<(u64, Rect)>, now: Instant) {
        let (canvas, display) = (self.canvas, self.display.area);
        // The answer and the numbers of steps have their places. The words of
        // each drawing leave those free, and the words of the ones before it.
        let badge = |mark: &Arc<Mark>| match mark.drawing.shape {
            Shape::Step(_, at) => Some(Size::new(BADGE, BADGE).around(at)),
            _ => None,
        };
        let mut taken = Taken::default();
        taken.words.extend(card.map(|(_, area)| area));
        taken.words.extend(on(scene, self.display, now).filter_map(badge));
        let mut before = std::mem::take(&mut self.marks);
        for (n, mark) in on(scene, self.display, now).enumerate() {
            let card = card.filter(|(number, _)| *number == mark.number).map(|(_, area)| area);
            let shape = &mark.drawing.shape;
            let same = |shown: &Shown| {
                let is_it = Arc::ptr_eq(&shown.mark, mark) && shown.card == card;
                is_it && !shown.drawn.gives_way(canvas, shape, display, &taken)
            };
            let shown = match before.iter().position(same) {
                Some(place) => before.swap_remove(place),
                None => {
                    let drawn = Drawn::new(canvas, &mark.drawing, display, card, &taken);
                    self.layer.addSublayer(&drawn.layer);
                    Shown {
                        mark: mark.clone(),
                        card,
                        drawn,
                    }
                }
            };
            // The last one is on top, also when an older one was made again.
            shown.drawn.layer.setZPosition(n as f64);
            taken.words.extend(shown.drawn.reach.solids());
            self.marks.push(shown);
        }
        for gone in before {
            gone.drawn.layer.removeFromSuperlayer();
        }
    }

    /// What an answer should leave free.
    pub fn taken(&self) -> Taken {
        let marks = self.marks.iter().filter(|shown| !shown.mark.drawing.is_answer());
        Taken {
            words: marks.clone().flat_map(|shown| shown.drawn.reach.solids()).collect(),
            shapes: marks.filter_map(|shown| shown.mark.drawing.shape.bounds()).collect(),
            list: None,
        }
    }

    /// The number of each note, its words and where it is.
    pub fn notes(&self) -> impl Iterator<Item = (u64, &str, Rect)> + Clone {
        let is_note = |shown: &&Shown| matches!(shown.mark.drawing.shape, Shape::Note(_));
        self.marks.iter().filter(is_note).flat_map(|Shown { mark, drawn, .. }| {
            let areas = drawn.reach.solids();
            areas.map(|area| (mark.number, mark.drawing.words.as_str(), area))
        })
    }

    /// The drawing with the pointer on it has a button that closes it.
    pub fn hover(&mut self, number: Option<u64>) {
        let place = |shown: &Shown| Some((shown.mark.number, shown.drawn.reach.close?));
        let hovered = self
            .marks
            .iter()
            .filter(|shown| Some(shown.mark.number) == number)
            .find_map(place);
        if self.close.as_ref().map(|close| (close.number, close.area)) == hovered {
            return;
        }
        if let Some(old) = self.close.take() {
            old.layer.removeFromSuperlayer();
        }
        self.close = hovered.map(|(number, area)| {
            let layer = close(self.canvas, area);
            layer.setZPosition(self.marks.len() as f64);
            self.layer.addSublayer(&layer);
            Close { number, area, layer }
        });
    }

    /// The drawing at a place, by its number, and how much around that place
    /// is on it too: the top one, but first the one whose button shows.
    pub fn at(&self, place: Point, now: Instant) -> Option<(u64, Rect)> {
        let button = self.close.as_ref().map(|close| (close.number, close.area.grown(3.0)));
        let on = |shown: &Shown| {
            let reach = &shown.drawn.reach;
            let area = reach.solid_at(place);
            let area = area.or_else(|| reach.is_on_line(place).then(|| ON_LINE.around(place)))?;
            (shown.mark.life.opacity(now) > VISIBLE).then_some((shown.mark.number, area))
        };
        button
            .filter(|(_, area)| area.contains(place))
            .or_else(|| self.marks.iter().rev().find_map(on))
    }
}

fn on(scene: &Scene, display: Display, now: Instant) -> impl Iterator<Item = &Arc<Mark>> {
    let is_on = move |mark: &&Arc<Mark>| mark.home.id == display.id && !mark.life.is_gone(now);
    scene.marks.iter().filter(is_on)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::choices::TextSize;
    use crate::testing::drawn;
    use crate::theme::Look;

    const CANVAS: Canvas = Canvas {
        look: Look {
            is_dark: false,
            is_strong: false,
            is_still: false,
            is_opaque: false,
            text_size: TextSize::Standard,
        },
        scale: 2.0,
        still_at: None,
    };

    /// Painted a second after that, and that moment.
    fn painted(lines: &[&str]) -> (Drawings, Scene, Instant) {
        let start = Instant::now();
        let (scene, display) = drawn(lines, start);
        let now = start + Duration::from_secs(1);
        let mut drawings = Drawings::new(CANVAS, display);
        drawings.show(&scene, None, now);
        (drawings, scene, now)
    }

    fn at(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    fn hit(drawings: &Drawings, x: f64, y: f64, now: Instant) -> Option<u64> {
        drawings.at(at(x, y), now).map(|(number, _)| number)
    }

    #[test]
    fn the_inside_of_a_box_belongs_to_the_app_under_it() {
        let (mut drawings, scene, now) = painted(&["box 100 100 200 80 \"Save\""]);
        let number = Some(scene.marks[0].number);
        assert_eq!(hit(&drawings, 100.0, 140.0, now), number, "its line");
        assert_eq!(hit(&drawings, 200.0, 140.0, now), None);
        assert_eq!(hit(&drawings, 320.0, 140.0, now), number, "its words");
        assert_eq!(hit(&drawings, 309.0, 91.0, now), None, "no button shows there yet");
        drawings.hover(number);
        assert_eq!(hit(&drawings, 309.0, 91.0, now), number);
        drawings.hover(None);
        assert_eq!(hit(&drawings, 309.0, 91.0, now), None, "it goes with the pointer");
    }

    #[test]
    fn what_is_on_top_is_hit_first() {
        let (mut drawings, scene, now) = painted(&["box 100 100 200 80", "card 60 90 \"In front of it\""]);
        let [below, card] = [0, 1].map(|n| Some(scene.marks[n].number));
        assert_eq!(hit(&drawings, 100.0, 120.0, now), card, "a card is solid");
        assert_eq!(hit(&drawings, 300.0, 160.0, now), below);
        drawings.hover(below);
        assert_eq!(hit(&drawings, 300.0, 100.0, now), below, "its button");
        let late = now + Duration::from_millis(6200);
        assert_eq!(hit(&drawings, 100.0, 120.0, late), None, "they have nearly gone");
    }

    #[test]
    fn what_takes_the_click_is_no_larger_than_what_was_hit() {
        let (drawings, _, now) = painted(&["box 100 100 200 80 \"Save\""]);
        let area = |x: f64, y: f64| drawings.at(at(x, y), now).unwrap().1;
        let words = area(320.0, 140.0);
        assert_eq!(words, area(322.0, 141.0), "all of its words");
        assert!(words.contains(at(320.0, 140.0)) && !words.contains(at(200.0, 140.0)));
        let line = area(100.0, 140.0);
        assert_eq!(
            (line.center(), line.w, line.h),
            (at(100.0, 140.0), 8.0, 8.0),
            "around the pointer"
        );
    }

    #[test]
    fn its_button_moves_with_the_drawing() {
        let (mut drawings, mut scene, now) = painted(&["box 100 100 200 80"]);
        let number = Some(scene.marks[0].number);
        drawings.hover(number);
        let mut moved = (*scene.marks[0]).clone();
        moved.drawing.shape = moved.drawing.shape.moved(50.0, 0.0);
        scene.marks = [Arc::new(moved)].into();
        drawings.show(&scene, None, now);
        drawings.hover(number);
        assert_eq!(drawings.close.as_ref().unwrap().area.center(), at(350.0, 100.0));
    }

    /// Where the words of each drawing are.
    fn said(drawings: &Drawings) -> Vec<Rect> {
        drawings.marks.iter().filter_map(|shown| shown.drawn.said).collect()
    }

    #[test]
    fn no_words_touch_others_whoever_comes_first() {
        let lines = [
            "box 40 40 90 28 \"Search\"",
            "arrow 260 60 380 130 \"Send it\"",
            "step 1 60 220 \"Type the name\"",
            "step 2 170 220 \"Press it\"",
            "label 180 48 \"Here\"",
            "card 150 30 \"Sends to the whole team.\"",
        ];
        let mut turned = lines;
        turned.reverse();
        for lines in [lines, turned] {
            let (drawings, ..) = painted(&lines);
            assert_eq!(said(&drawings).len(), lines.len());
            for (n, one) in drawings.taken().words.iter().enumerate() {
                let all = &drawings.taken().words;
                for other in &all[..n] {
                    assert_eq!(one.grown(3.9).common(*other), None, "{one:?} {other:?}");
                }
            }
        }
    }

    #[test]
    fn words_stay_where_they_are_while_others_come_and_go() {
        let start = Instant::now();
        let (all, display) = drawn(
            &["box 40 40 90 28 \"Search\"", "box 40 80 90 28", "label 180 48 \"Here\""],
            start,
        );
        let now = start + Duration::from_secs(1);
        let mut drawings = Drawings::new(CANVAS, display);
        let mut show = |marks: &[usize], card: Option<Rect>| {
            let scene = Scene {
                marks: marks.iter().map(|n| all.marks[*n].clone()).collect(),
                ..all.clone()
            };
            drawings.show(&scene, card.map(|card| (99, card)), now);
            said(&drawings)
        };
        let first = show(&[0], None);
        let both = show(&[0, 1, 2], None);
        assert_eq!(both[0], first[0]);
        assert_eq!(show(&[2], None), [both[1]], "it does not jump back");
        let card = first[0].grown(20.0);
        let aside = show(&[0, 2], Some(card));
        assert!(aside.iter().all(|words| words.common(card).is_none()), "{aside:?}");
    }

    #[test]
    fn it_paints_only_what_is_on_its_display() {
        let start = Instant::now();
        let (scene, display) = drawn(&["box 100 100 200 80"], start);
        let other = Display { id: 99, ..display };
        assert!(Drawings::are_on(&scene, display, start));
        assert!(!Drawings::are_on(&scene, other, start));
        assert!(
            !Drawings::are_on(&scene, display, start + Duration::from_secs(10)),
            "gone by then"
        );
        let mut drawings = Drawings::new(CANVAS, other);
        assert_eq!(drawings.show(&scene, None, start), None);
    }

    #[test]
    fn it_tells_when_it_changes_next() {
        let start = Instant::now();
        let (scene, display) = drawn(&["box 100 100 200 80"], start);
        let mut drawings = Drawings::new(CANVAS, display);
        let mut next = |ms: u64| {
            let next = drawings.show(&scene, None, start + Duration::from_millis(ms));
            next.map(|next| (next - start).as_millis())
        };
        assert_eq!(next(100), Some(100), "it is being drawn");
        assert_eq!(next(1000), Some(6450), "then it stands still until it fades");
        assert_eq!(next(6500), Some(6500));
        assert_eq!(next(8000), None);
    }

    #[test]
    fn what_is_around_a_card_is_drawn_here() {
        let start = Instant::now();
        let parts = |line: &str, card: Option<Rect>| {
            let (scene, display) = drawn(&[line], start);
            assert!(Drawings::are_on(&scene, display, start));
            let mut drawings = Drawings::new(CANVAS, display);
            let card = card.map(|card| (scene.marks[0].number, card));
            drawings.show(&scene, card, start);
            // SAFETY: nobody changes them meanwhile.
            unsafe { drawings.marks[0].drawn.layer.sublayers() }.map_or(0, |parts| parts.len())
        };
        let card = Some(Rect::new(400.0, 40.0, 380.0, 120.0));
        let (done, this) = ("answer \"It is done.\"", "answer 100 100 \"It is this one.\"");
        assert_eq!([parts(done, None), parts(done, card)], [0, 1], "its shadow");
        assert_eq!(parts(this, card), 2, "and a line to what it is about");
    }

    #[test]
    fn what_is_around_a_larger_card_has_its_corners() {
        let start = Instant::now();
        let round = |text_size: TextSize| {
            let (scene, display) = drawn(&["answer \"It is done.\""], start);
            let look = Look {
                text_size,
                ..CANVAS.look
            };
            let mut drawings = Drawings::new(Canvas { look, ..CANVAS }, display);
            let card = Rect::new(400.0, 40.0, 380.0, 120.0);
            drawings.show(&scene, Some((scene.marks[0].number, card)), start);
            let last = |layer: &CALayer| {
                // SAFETY: nobody changes them meanwhile.
                let parts = unsafe { layer.sublayers() };
                parts.and_then(|parts| parts.lastObject()).expect("it has some")
            };
            last(&last(&drawings.marks[0].drawn.layer)).cornerRadius()
        };
        let more = round(TextSize::ExtraLarge) - round(TextSize::Standard);
        assert_eq!(more, 0.5 * crate::layout::CARD);
    }
}
