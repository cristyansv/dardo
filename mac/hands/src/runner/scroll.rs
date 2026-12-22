//! How far a scroll goes in the app that is there. A line knows only the
//! picture: a page is what can be seen of what scrolls, and a section is where
//! its heading is.

use std::time::{Duration, Instant};

use freefall_lines::Reach;
use freefall_system::{Display, Handle, Point, Rect};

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

/// How far from the middle of a screen that of its picture can be: a dot of it
/// is some points wide on a large one.
const A_DOT: f64 = 4.0;

/// Further than any page is long.
const TO_THE_END: f64 = 1_000_000.0;

/// Chrome tells only twice a second where things are now.
const TELLS_WITHIN: Duration = Duration::from_millis(550);

/// A page jumps to what is brought into view, and tells so by then.
const JUMPS_WITHIN: Duration = Duration::from_millis(120);

/// Or it glides there. Chrome takes a second and a half for a long way, and
/// turns no wheel meanwhile.
const GLIDES_WITHIN: Duration = Duration::from_secs(2);

/// What glides comes to the middle, but for a few points of rounding and of the
/// way that is left. For those it takes no longer than this.
const ARRIVED: f64 = 2.0;
const COMES_TO_REST: Duration = Duration::from_millis(100);

const NO_SUCH_TEXT: &str = "no_such_text: nothing on the page there has these words; scroll X Y down and look";

impl Runner {
    /// The same scroll by its distance in points, over what it is about.
    /// `None`: it is no scroll. `app`: the only one it is for.
    pub(super) fn measured(
        &self,
        action: &Action,
        app: Option<i32>,
        ticket: &Ticket,
    ) -> Result<Option<Action>, Refusal> {
        let Action::Scroll { at, by, reach } = action else {
            return Ok(None);
        };
        let (at, app) = match app {
            Some(app) => (*at, Some(app)),
            None => self.meant(*at),
        };
        let scroll = |at, by| Some(Action::Scroll { at, by, reach: None });
        let Some(reach) = reach else {
            return Ok(scroll(at, *by));
        };
        if let (Some(scrolled), Reach::NextSection | Reach::PreviousSection | Reach::Words(_)) = (self.scrolled, reach)
        {
            ticket.rest(TELLS_WITHIN.saturating_sub(scrolled.elapsed()));
        }
        let view = app.and_then(|app| View::at(&self.desk.glance(app), at));
        // Where nothing scrolls the wheel would turn for nothing.
        let inside = view.as_ref().map_or(at, |view| match view.seen.contains(at) {
            true => at,
            false => view.seen.center(),
        });
        if let Some((area, far)) = view.as_ref().and_then(|view| part_of(view, reach, ticket)) {
            return Ok(scroll(over(area, inside), (0.0, far)));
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
        // The brain's own distance is better than none.
        let by = far.map_or(*by, |far| (0.0, far));
        Ok(scroll(inside, by))
    }

    /// Whose page scrolls there. A line that nobody told where goes to the
    /// middle of the screen, and means the app in front: its window may be
    /// beside that.
    fn meant(&self, at: Point) -> (Point, Option<i32>) {
        let me = std::process::id() as i32;
        let there = self.desk.app_at(at, me);
        let is_middle = |display: Display| {
            let middle = display.area.center();
            (at.x - middle.x).abs() <= A_DOT && (at.y - middle.y).abs() <= A_DOT
        };
        let in_front = || {
            let front = self
                .desk
                .front()
                .filter(|app| app.pid != me && Some(app.pid) != there)?;
            let mut windows = self.desk.windows().into_iter();
            windows.find(|window| window.pid == front.pid && window.layer == 0)
        };
        match self.desk.display_at(at).is_some_and(is_middle).then(in_front).flatten() {
            Some(window) => (window.area.center(), Some(window.pid)),
            None => (at, there),
        }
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
    let asked = Instant::now();
    let mut last = (None, asked);
    while asked.elapsed() < GLIDES_WITHIN && ticket.rest(LOOK) {
        let now = area();
        if last.0 != now {
            last = (now, Instant::now());
        }
        let Some(there) = now else { continue };
        let left = (there.center().y - seen.center().y).abs();
        if left < seen.h / 4.0 && asked.elapsed() < JUMPS_WITHIN {
            return now;
        }
        if left <= ARRIVED {
            ticket.rest(COMES_TO_REST);
            break;
        }
        // At the end of a page nothing comes to the middle.
        if last.1.elapsed() > TELLS_WITHIN {
            break;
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
