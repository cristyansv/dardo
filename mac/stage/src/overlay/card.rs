//! The card of an answer: its text scrolls, and can be selected and copied.

use std::rc::Rc;

use freefall_system::Rect;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
#[cfg(any(test, feature = "testing"))]
use objc2_app_kit::NSView;
#[cfg(any(test, feature = "testing"))]
use objc2_core_foundation::CGPoint;
use objc2_foundation::NSSize;
#[cfg(any(test, feature = "testing"))]
use objc2_quartz_core::CALayer;

use super::button::{Button, Face, HEIGHT};
#[cfg(any(test, feature = "testing"))]
use super::pictured::{pictured, windowed};
use super::plate::Plate;
use crate::answer::{is_one_line, plain};
use crate::brand::NAME;
use crate::drawing::Drawing;
use crate::geometry::{Size, larger, moved};
use crate::layout::{self, Row, WIDE, places, room};
use crate::paint::{Canvas, Inks, rect, sign};
#[cfg(any(test, feature = "testing"))]
use crate::paint::{cut, grown};
use crate::reading::Reading;
#[cfg(any(test, feature = "testing"))]
use crate::reading::Scroll;
use crate::shape::Shape;
use crate::sheet::Sheet;
use crate::taken::Taken;
use crate::theme::Look;
use crate::touch::Touch;

/// A longer answer scrolls, and one that would not fit on its display.
const HIGHEST: f64 = 420.0;
const WHOLE: f64 = 4.0;
/// To its buttons, whose corners go along with its own. The text begins under
/// them.
pub(super) const TOP: f64 = layout::CARD - HEIGHT / 2.0;
pub(super) const SIDE: f64 = 18.0;
/// Over the text and under it.
const AROUND: f64 = 12.0;
/// From one button to the next, and to words beside one.
const GAP: f64 = 7.0;

pub(crate) struct Card {
    pub plate: Plate,
    /// Where the button is that closes it.
    pub cross: Rect,
    text: Reading,
}

impl Card {
    /// For that display. `tell` hears what the user does with it.
    pub fn new(
        main: MainThreadMarker,
        canvas: Canvas,
        number: u64,
        answer: &Drawing,
        display: Rect,
        tell: Rc<dyn Fn(Touch)>,
    ) -> Card {
        let zoom = canvas.zoom();
        let whole = canvas;
        let canvas = canvas.zoomed();
        let top = canvas.pixel(TOP);
        // What did not work begins beside the button that closes it, which is
        // the only one there.
        let is_failure = answer.shape == Shape::Failure;
        let (wide, under) = match is_failure {
            true => (WIDE - top - HEIGHT - GAP + SIDE, 0.0),
            false => (WIDE, top + HEIGHT),
        };
        let mut text = Reading::new(wide, NSSize::new(SIDE, AROUND), main);
        let inks = inks(canvas.look, answer);
        let highest = HIGHEST.min(room(display).h / zoom).floor();
        // What scrolls comes to rest where its letters are sharp: in each size
        // so many points are a whole number of pixels.
        let most = ((highest - under) / WHOLE).floor() * WHOLE;
        let height = text.show(&answer.words, canvas, inks).min(most);

        let on = Sheet::new(main, Size::new(WIDE, under + height));
        if !is_failure {
            sign_it(&on, canvas, answer, top);
        }
        text.fit(Rect::new(0.0, under, wide, height));
        on.addSubview(&text.view);

        // From the right to the left.
        let mut right = WIDE - top;
        let mut put = |button: &Button| {
            let width = button.frame().size.width;
            let area = canvas.sharp(Rect::new(right - width, top, width, HEIGHT));
            button.setFrame(rect(area));
            right = area.x - GAP;
            on.addSubview(button);
            area
        };
        let (what, closes) = match is_failure {
            true => ("What did not work".to_owned(), "Dismiss it (Esc)"),
            false => (format!("{NAME}'s answer"), "Dismiss the answer (Esc)"),
        };
        let cross = put(&close(main, canvas, closes, number, tell.clone()));
        if !is_failure {
            for button in uses(main, canvas, &answer.words, tell) {
                put(&button);
            }
        }

        let plate = Plate::new(main, whole, &on);
        plate.say(&what);
        Card {
            plate,
            cross: larger(cross, zoom),
            text,
        }
    }

    /// So much of each line under what it is about.
    pub fn underline(&self, share: f64) {
        self.text.underline(share);
    }

    /// On a display: always in the same corner, or below the list there, unless
    /// it hides what it is about, or what is `taken`.
    pub fn place(&self, about: Option<Rect>, display: Rect, taken: &Taken) -> Rect {
        let mut taken = taken.clone();
        taken.shapes.extend(about);
        let best = taken.best(places(self.plate.size, display, taken.list));
        best.expect("there are four")
    }

    /// For a picture: a layer that shows it. `above`: how much of a long text is
    /// above what shows.
    #[cfg(any(test, feature = "testing"))]
    pub fn picture(&self, main: MainThreadMarker, canvas: Canvas, above: f64) -> Retained<CALayer> {
        let Plate { view, size, .. } = &self.plate;
        let _window = windowed(main, view, *size);
        let text = text_in(view).expect("each has its text");
        text.scroll(above);
        // A picture of a view knows nothing of what its layer hides.
        text.setHidden(true);
        let card = pictured(view, canvas);
        text.setHidden(false);
        let words = pictured(&text, canvas.zoomed());
        words.setGeometryFlipped(true);
        cut(&words, text.seen());
        // The layer of the card counts from its bottom.
        let area = view.convertRect_fromView(text.bounds(), Some(&text));
        words.setAnchorPoint(CGPoint::ZERO);
        words.setPosition(CGPoint::new(area.origin.x, size.h - area.max().y));
        words.setAffineTransform(grown(canvas.zoom()));
        card.addSublayer(&words);
        card
    }
}

#[cfg(any(test, feature = "testing"))]
fn text_in(view: &NSView) -> Option<Retained<Scroll>> {
    let parts = view.subviews().to_vec();
    parts.into_iter().find_map(|part| match part.downcast::<Scroll>() {
        Ok(text) => Some(text),
        Err(part) => text_in(&part),
    })
}

/// What did not work is red, and so is the sign before each thing that was
/// tried.
fn inks(look: Look, card: &Drawing) -> Inks {
    let answer = Inks {
        words: look.answer(),
        stressed: look.stressed(),
        names: look.ink(),
        signs: card.colour.unwrap_or(look.accent()),
        sign: "•",
    };
    match card.shape {
        Shape::Failure => Inks {
            words: look.ink(),
            stressed: look.wrong(),
            signs: look.wrong(),
            sign: "✕",
            ..answer
        },
        _ => answer,
    }
}

/// The sign of who says it.
fn sign_it(sheet: &Sheet, canvas: Canvas, answer: &Drawing, top: f64) {
    let mut row = Row::new(SIDE - 1.0, HEIGHT);
    let at_sign = moved(row.put(Size::new(18.0, 18.0)), 0.0, top);
    sheet.show(&sign(canvas, at_sign, answer.colour));
    row.skip(7.0);
    if let Some(icon) = &answer.icon {
        let area = moved(row.put(Size::new(16.0, 16.0)), 0.0, top);
        let icon = canvas.symbol(icon, canvas.look.pen(answer.colour)[1], 13.0, area);
        icon.iter().for_each(|icon| sheet.show(icon));
    }
}

/// The button that takes it away.
fn close(main: MainThreadMarker, canvas: Canvas, says: &str, number: u64, tell: Rc<dyn Fn(Touch)>) -> Retained<Button> {
    let close = Button::new(main, canvas, says, move |_| {
        tell(Touch::Dismiss(number));
    });
    close.show(Face::Symbol("xmark"));
    close
}

/// Those that do something with its text.
fn uses(main: MainThreadMarker, canvas: Canvas, text: &str, tell: Rc<dyn Fn(Touch)>) -> Vec<Retained<Button>> {
    let text = plain(text);
    let telling = |touch: Touch| {
        let tell = tell.clone();
        move || tell(touch.clone())
    };
    let copy = telling(Touch::Copy(text.clone()));
    let copy = Button::new(main, canvas, "Copy the answer", move |button| {
        copy();
        button.show(Face::Symbol("checkmark"));
    });
    copy.show(Face::Symbol("doc.on.doc"));
    let mut buttons = vec![copy];
    if is_one_line(&text) {
        let insert = telling(Touch::Insert(text));
        let insert = Button::new(main, canvas, "Type the answer where you are", move |_| insert());
        insert.show(Face::Title("Insert"));
        buttons.push(insert);
    }
    buttons
}
