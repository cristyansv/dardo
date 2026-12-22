//! How far a scroll goes in the app that is there. A line knows only the
//! picture: a page is what can be seen of what scrolls, and a section is where
//! its heading is.

use std::time::{Duration, Instant};

use freefall_lines::Reach;
use freefall_system::{Handle, Point, Rect};

use super::Runner;
use super::send::LOOK;
use crate::brake::Ticket;
use crate::order::{Action, Refusal};
use crate::sections;
use crate::view::{View, is_in_view};

/// As much as can be seen, less a little that stays to read on from. A heading
/// that was asked for stands as far from the top: many pages have a bar there.
const PAGE: f64 = 0.9;

/// Of a window that does not say what in it scrolls. Its bars are in it too.
const PAGE_OF_WINDOW: f64 = 0.7;

/// Further than any page is long.
const TO_THE_END: f64 = 1_000_000.0;

/// Chrome tells only twice a second where things are now.
const TELLS_WITHIN: Duration = Duration::from_millis(550);

/// A page jumps to what is brought into view, and tells so by then.
const JUMPS_WITHIN: Duration = Duration::from_millis(250);

/// Or it glides there, for up to 720 ms, and then tells so.
const GLIDES_WITHIN: Duration = Duration::from_millis(1300);

const NO_SUCH_TEXT: &str = "no_such_text: nothing on the page there has these words; scroll X Y down and look";

impl Runner {
    /// The same scroll by its distance in points. `None`: there is nothing to
    /// measure, or the app does not say. `app`: the only one it is for.
    pub(super) fn measured(
        &self,
        action: &Action,
        app: Option<i32>,
        ticket: &Ticket,
    ) -> Result<Option<Action>, Refusal> {
        let Action::Scroll {
            at, reach: Some(reach), ..
        } = action
        else {
            return Ok(None);
        };
        let at = *at;
        if let (Some(scrolled), Reach::NextSection | Reach::PreviousSection | Reach::Words(_)) = (self.scrolled, reach)
        {
            ticket.rest(TELLS_WITHIN.saturating_sub(scrolled.elapsed()));
        }
        let app = app.or_else(|| self.desk.app_at(at, std::process::id() as i32));
        let view = app.and_then(|app| View::at(&self.desk.glance(app), at));
        // Where nothing scrolls the wheel would turn for nothing.
        let inside = view.as_ref().map_or(at, |view| match view.seen.contains(at) {
            true => at,
            false => view.seen.center(),
        });
        let scroll = |at, far| {
            Some(Action::Scroll {
                at,
                by: (0.0, far),
                reach: None,
            })
        };
        if let Some((area, far)) = view.as_ref().and_then(|view| part_of(view, reach, ticket)) {
            return Ok(scroll(over(area, inside), far));
        }
        let page = || match &view {
            Some(view) => Some(view.seen.h * PAGE),
            None => Some(self.window_height(app?, at)? * PAGE_OF_WINDOW),
        };
        let far = match reach {
            Reach::Words(_) => return Err(Refusal::new(NO_SUCH_TEXT)),
            Reach::Top => Some(-TO_THE_END),
            Reach::Bottom => Some(TO_THE_END),
            Reach::Pages(pages) => page().map(|page| page * pages),
            // Without headings the next part is what comes next.
            Reach::NextSection => page(),
            Reach::PreviousSection => page().map(|page| -page),
            Reach::Pixels(..) => None,
        };
        Ok(far.and_then(|far| scroll(inside, far)))
    }

    fn window_height(&self, app: i32, at: Point) -> Option<f64> {
        let mut windows = self.desk.windows().into_iter();
        let window = windows.find(|window| window.pid == app && window.area.contains(at))?;
        Some(window.area.h)
    }
}

/// Where the part is that was asked for, and how far from where it is to be.
fn part_of(view: &View, reach: &Reach, ticket: &Ticket) -> Option<(Rect, f64)> {
    let top = view.seen.y + view.seen.h * (1.0 - PAGE);
    let area = in_view(&sections::find(view, reach, top)?, view.seen, ticket)?;
    Some((area, area.y - top))
}

/// Where it is. What is out of view comes into it first when its browser does
/// not say how far away that is.
fn in_view(part: &Handle, seen: Rect, ticket: &Ticket) -> Option<Rect> {
    let area = || part.facts()?.area.filter(|area| is_in_view(*area));
    if let Some(area) = area() {
        return Some(area);
    }
    if !part.perform("AXScrollToVisible") {
        return None;
    }
    // It comes to about the middle. Halfway there it is no place to count from.
    let is_there = |area: &Rect| (area.center().y - seen.center().y).abs() < seen.h / 4.0;
    let asked = Instant::now();
    while asked.elapsed() < GLIDES_WITHIN && ticket.rest(LOOK) {
        let there = area().filter(|area| asked.elapsed() < JUMPS_WITHIN && is_there(area));
        if there.is_some() {
            return there;
        }
    }
    area()
}

/// The wheel turns over the column of the part: beside it something else may
/// scroll.
fn over(area: Rect, at: Point) -> Point {
    match (area.x..area.right()).contains(&at.x) {
        true => at,
        false => Point::new(area.center().x, at.y),
    }
}
