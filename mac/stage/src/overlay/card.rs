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

use super::button::{Button, HEIGHT};
use super::buttons::Buttons;
#[cfg(any(test, feature = "testing"))]
use super::pictured::{pictured, windowed};
use super::plate::Plate;
use crate::answer::plain;
use crate::brand::NAME;
use crate::drawing::Drawing;
use crate::geometry::{Size, larger, moved};
use crate::layout::{CARD, Row, WIDE, places, room};
use crate::paint::{Canvas, Inks, Style, WORDS, begins, is_from_right, rect, sign};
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
/// To its buttons, whose corners go along with its own.
pub(super) const TOP: f64 = CARD - HEIGHT / 2.0;
pub(super) const SIDE: f64 = 18.0;
/// Over the text and under it.
const AROUND: f64 = 12.0;
/// From one button to the next, and to words beside one.
const GAP: f64 = 7.0;

pub(crate) struct Card {
    pub plate: Plate,
    pub buttons: Buttons,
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
        let is_failure = answer.shape == Shape::Failure;
        let begins = begins(&answer.words);
        let is_from_right = begins.as_ref().is_some_and(|(words, _)| is_from_right(words));
        let inks = inks(canvas.look, answer);
        let lay = |column: Column| {
            let mut text = Reading::new(column.wide, NSSize::new(SIDE, column.around), main);
            text.shorten(column.shorter, is_from_right);
            let height = text.show(&answer.words, canvas, inks);
            (text, column, height)
        };
        let highest = HIGHEST.min(room(display).h / zoom).floor();
        // What scrolls comes to rest where its letters are sharp: in each size
        // so many points are a whole number of pixels.
        let most = |column: &Column| ((highest - column.under) / WHOLE).floor() * WHOLE;
        // Its words are beside the sign when all of them fit there. What scrolls
        // would go under the buttons.
        let beside = begins
            .filter(|_| !is_failure && answer.icon.is_none())
            .map(|(_, style)| lay(Column::beside(canvas, style)))
            .filter(|(_, column, height)| *height <= most(column));
        let (text, column, height) = beside.unwrap_or_else(|| match is_failure {
            true => lay(Column::of_failure(canvas)),
            false => lay(Column::below(canvas)),
        });
        let height = height.min(most(&column));

        let on = Sheet::new(main, Size::new(WIDE, column.under + height));
        if !is_failure {
            sign_it(&on, canvas, answer, is_from_right);
        }
        let area = side(Rect::new(column.left, column.under, column.wide, height), is_from_right);
        text.fit(Rect {
            x: canvas.pixel(area.x),
            ..area
        });
        on.addSubview(&text.view);

        let (what, closes) = match is_failure {
            true => ("What did not work".to_owned(), "Dismiss it (Esc)"),
            false => (format!("{NAME}'s answer"), "Dismiss the answer (Esc)"),
        };
        let mut buttons = vec![close(main, canvas, closes, number, tell.clone())];
        if !is_failure {
            buttons.push(copy(main, canvas, &answer.words, tell));
        }
        let place = |n: usize| {
            let area = Rect::new(end(canvas, n) - HEIGHT, canvas.pixel(TOP), HEIGHT, HEIGHT);
            canvas.sharp(side(area, is_from_right))
        };
        for (n, button) in buttons.iter().enumerate() {
            button.setFrame(rect(place(n)));
            on.addSubview(button);
        }

        let plate = Plate::new(main, whole, &on);
        plate.say(&what);
        Card {
            plate,
            buttons: Buttons::new(buttons),
            cross: larger(place(0), zoom),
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

/// Where the text is on a card, for who reads from the left.
struct Column {
    left: f64,
    wide: f64,
    under: f64,
    /// Over its first line and under its last one.
    around: f64,
    /// So much its first line ends before the others.
    shorter: f64,
}

impl Column {
    /// Beside the sign, as the words of a list. `first`: how the first line is
    /// set, which is in one row with the sign, and ends before the buttons.
    fn beside(canvas: Canvas, first: Style) -> Column {
        Column {
            left: WORDS,
            wide: WIDE - WORDS,
            under: 0.0,
            around: canvas.pixel(CARD - first.letters().pitch / 2.0),
            shorter: WIDE - SIDE - end(canvas, 2),
        }
    }

    /// Under the sign and the buttons.
    fn below(canvas: Canvas) -> Column {
        Column {
            left: 0.0,
            wide: WIDE,
            under: canvas.pixel(TOP) + HEIGHT,
            around: AROUND,
            shorter: 0.0,
        }
    }

    /// Beside the button that closes it, which is the only one there. No line
    /// goes under that.
    fn of_failure(canvas: Canvas) -> Column {
        Column {
            left: 0.0,
            wide: end(canvas, 1) + SIDE,
            under: 0.0,
            around: AROUND,
            shorter: 0.0,
        }
    }
}

/// Where the next button ends when so many are there, and a line beside them.
fn end(canvas: Canvas, buttons: usize) -> f64 {
    WIDE - canvas.pixel(TOP) - buttons as f64 * (HEIGHT + GAP)
}

/// A place on a card, seen from where one begins to read.
pub(super) fn side(area: Rect, is_from_right: bool) -> Rect {
    match is_from_right {
        true => Rect {
            x: WIDE - area.right(),
            ..area
        },
        false => area,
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
fn sign_it(sheet: &Sheet, canvas: Canvas, answer: &Drawing, is_from_right: bool) {
    let mut row = Row::new(SIDE - 1.0, HEIGHT);
    let on_card = |area: Rect| side(moved(area, 0.0, canvas.pixel(TOP)), is_from_right);
    let at_sign = on_card(row.put(Size::new(18.0, 18.0)));
    sheet.show(&sign(canvas, at_sign, answer.colour));
    row.skip(7.0);
    if let Some(icon) = &answer.icon {
        let area = on_card(row.put(Size::new(16.0, 16.0)));
        let icon = canvas.symbol(icon, canvas.look.pen(answer.colour)[1], 13.0, area);
        icon.iter().for_each(|icon| sheet.show(icon));
    }
}

/// The button that takes it away.
fn close(main: MainThreadMarker, canvas: Canvas, says: &str, number: u64, tell: Rc<dyn Fn(Touch)>) -> Retained<Button> {
    let close = Button::new(main, canvas, says, move |_| {
        tell(Touch::Dismiss(number));
    });
    close.show("xmark");
    close
}

/// The button that copies its text.
fn copy(main: MainThreadMarker, canvas: Canvas, text: &str, tell: Rc<dyn Fn(Touch)>) -> Retained<Button> {
    let text = plain(text);
    let copy = Button::new(main, canvas, "Copy the answer", move |button| {
        tell(Touch::Copy(text.clone()));
        button.show("checkmark");
    });
    copy.show("doc.on.doc");
    copy
}
