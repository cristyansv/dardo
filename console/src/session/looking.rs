//! What the brain is shown: the screen or one app, and the elements of that app.

use std::mem;
use std::time::{Duration, Instant};

use freefall_picture::Picture;
use freefall_protocol::brain::{AxElement, AxResult, FrameMeta};
use freefall_protocol::{AxQuery, ev};

use super::{Client, Terms};
use crate::backend::Backends;
use crate::plan::Mapping;
use crate::privacy::{CapturePlan, element_table, plan_capture};

/// How often the brain sees the screen while it works.
pub(super) const PICTURE_EVERY: Duration = Duration::from_secs(1);

/// How often there is a look at it after something was done, until something
/// changes, and for how long: the brain waits for that, and no longer.
pub(super) const LOOK_AGAIN: Duration = Duration::from_millis(100);

const PATIENCE: Duration = Duration::from_millis(1500);

/// Of the JPEG, out of 100: that of the program for the Mac.
const QUALITY: u8 = 70;

/// A picture as it is sent, what it is of, and when it was taken.
struct Look {
    plan: CapturePlan,
    captured: f64,
    picture: Picture,
}

impl Client {
    /// Shows the brain the screen, or the app it is bound to, as it is now.
    pub(super) fn show(&mut self) -> Result<(), String> {
        let look = self.look()?;
        let is_new = look
            .as_ref()
            .is_some_and(|look| self.seen.as_ref() != Some(&look.picture));
        let waits = !is_new && self.expects.is_some_and(|end| Instant::now() < end);
        match look {
            // Nothing came of it yet.
            Some(_) if waits => {}
            Some(look) => self.send(look)?,
            None => self.say_it_is_hidden(),
        }
        if !waits {
            self.expects = None;
        }
        self.due = Instant::now() + if waits { LOOK_AGAIN } else { PICTURE_EVERY };
        Ok(())
    }

    fn send(&mut self, look: Look) -> Result<(), String> {
        self.hidden = false;
        let Look {
            plan,
            captured,
            picture,
        } = look;
        let [width, height] = [picture.width as u32, picture.height as u32];
        let mapping = Mapping {
            region: plan.region,
            frame: [width, height],
        };
        let number = self.shown.picture(mapping);
        let details = FrameMeta {
            seq: number.into(),
            display: Some(self.terms.scope.display()),
            region: Some(plan.region),
            changed_rect: None,
            windows: plan.windows,
            captured: Some(captured),
        };
        self.link.wire.show(number, &picture.to_jpeg(QUALITY));
        self.link.wire.tell(ev::FRAME_META, &details);
        self.seen = Some(picture);
        if let Some(elements) = self.elements(mapping)?
            && let Some(news) = self.shown.table(elements)
        {
            self.link.wire.tell(ev::AX_ELEMENTS, &news);
        }
        Ok(())
    }

    fn say_it_is_hidden(&mut self) {
        if !mem::replace(&mut self.hidden, true) {
            let app = self.terms.scope.app().unwrap_or("the app");
            self.words
                .push(format!("nothing to show: {app} has no visible window on its display"));
        }
    }

    /// Something was done: the brain waits to see what comes of it.
    pub(super) fn expect_a_change(&mut self) {
        self.due = Instant::now() + LOOK_AGAIN;
        self.expects = Some(Instant::now() + PATIENCE);
    }

    /// `None`: nothing of the app it is bound to is on the screen.
    fn look(&mut self) -> Result<Option<Look>, String> {
        let Terms { scope, max_width, .. } = &self.terms;
        let Backends { capture, probe, .. } = &mut self.backends;
        scope.check(probe.as_ref())?;
        // The user may have moved a display since the last one.
        capture.refresh();
        let display = scope.display();
        let displays = capture.displays();
        let bounds = displays.get(display as usize - 1).ok_or("the display is gone")?;
        let Some(plan) = plan_capture(scope, *bounds, &capture.windows()) else {
            return Ok(None);
        };
        // Whatever was done before this moment is in the picture, and nothing
        // is done until it is taken.
        let captured = self.link.wire.clock.now();
        let Some(frame) = capture.grab(display, &plan)? else {
            return Ok(None);
        };
        if frame.owner != scope.binding() {
            return Err("a picture was not of the app you picked, so it was not sent".into());
        }
        scope.check(probe.as_ref())?;
        Ok(Some(Look {
            plan,
            captured,
            picture: frame.picture.shrunk(*max_width),
        }))
    }

    /// The elements of the app it is bound to, and of no other, in the pixels
    /// of a picture; whether there are more.
    pub(super) fn elements(&mut self, picture: Mapping) -> Result<Option<(Vec<AxElement>, bool)>, String> {
        let Some(target) = self.terms.scope.binding() else {
            return Ok(None);
        };
        let tree = self.backends.ax.tree(target, &picture)?;
        Ok(Some(element_table(&tree, target, picture.frame)))
    }

    pub(super) fn list(&mut self, query: &AxQuery) -> Result<(), String> {
        let picture = self.shown.last();
        let elements = match picture {
            Some(picture) => self.elements(picture)?,
            None => None,
        };
        let list = AxResult {
            query_id: query.query_id.clone(),
            elements: elements.map(|(rows, _)| rows).unwrap_or_default(),
            ..AxResult::default()
        };
        self.link.wire.tell(ev::AX_RESULT, &list);
        Ok(())
    }
}
