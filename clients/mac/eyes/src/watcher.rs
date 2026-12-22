//! Decides when a picture leaves and what is black in it. The camera,
//! accessibility and the time are handed to it.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use freefall_system::{Desk, Rect};
use objc2::rc::autoreleasepool;

use crate::aim::{Aim, Aimed, Start, Target};
use crate::audience::{Audience, End};
use crate::camera::{Camera, Pixels};
use crate::gate::Gate;
use crate::hold::Hold;
use crate::jpeg;
use crate::pixels::{Area, Cover, Painted};
use crate::secrets::{Found, Looker, Scope, Secrets};
use crate::seen::{Seen, Shot};

/// A picture leaves at least this often: that nothing changed is news too.
const HEARTBEAT: Duration = Duration::from_secs(1);
/// How long an app that was just opened may take to show a window.
const OPENS_WITHIN: Duration = Duration::from_secs(5);
/// When to look for it again. Also what the stream gets to bring a picture by
/// itself once it shows something else.
const SOON: Duration = Duration::from_millis(250);
/// When to ask for another picture after one that did not leave.
const RETRY: Duration = Duration::from_millis(500);
/// After this a picture that was asked for does not come any more.
const ANSWERS_WITHIN: Duration = Duration::from_secs(5);
/// How long nothing leaves before anybody hears of it: an app can be slow to
/// answer for a moment.
const PATIENCE: Duration = Duration::from_secs(2);

pub(crate) enum Event<P> {
    /// What the screen showed at that time. `is_new`: it did not before.
    Picture {
        pixels: P,
        at: Instant,
        is_new: bool,
    },
    /// The stream called, and there is nothing to see.
    Blank,
    /// The answer to [`Camera::snap`].
    Snapshot {
        pixels: Option<P>,
        asked: Instant,
    },
    /// The stream ended.
    Ended(End),
    Found(Found),
    /// Nobody looks any more.
    Closed,
}

pub(crate) struct Watcher<C, L> {
    aim: Aim<C>,
    looker: L,
    desk: Arc<dyn Desk>,
    audience: Audience,
    quality: u8,
    gives_up: Instant,
    secrets: Secrets,
    gate: Gate,
    hold: Option<Holding>,
    /// When the last picture left.
    sent: Option<Instant>,
    /// What it was, to send it once more while nothing changes.
    last: Option<(Cover, Vec<u8>)>,
    /// When the picture was asked for that has not come yet.
    asked: Option<Instant>,
    /// When to look if nothing comes until then.
    next: Instant,
}

struct Holding {
    why: Hold,
    since: Instant,
    is_told: bool,
}

impl<C: Camera, L: Looker> Watcher<C, L> {
    pub fn new(
        aim: Aim<C>,
        looker: L,
        desk: Arc<dyn Desk>,
        audience: Audience,
        quality: u8,
        now: Instant,
    ) -> Watcher<C, L> {
        Watcher {
            aim,
            looker,
            desk,
            audience,
            quality,
            gives_up: now + OPENS_WITHIN,
            secrets: Secrets::default(),
            gate: Gate::default(),
            hold: None,
            sent: None,
            last: None,
            asked: None,
            next: now,
        }
    }

    /// Until nobody looks any more or there is nothing to see.
    pub fn run(mut self, events: &Receiver<Event<C::Pixels>>) {
        let end = loop {
            let done = autoreleasepool(|_| {
                let wait = self.next.saturating_duration_since(Instant::now());
                match events.recv_timeout(wait) {
                    Ok(event) => self.take(event, Instant::now()),
                    Err(RecvTimeoutError::Timeout) => self.look(Instant::now()),
                    Err(RecvTimeoutError::Disconnected) => Err(End::Unwatched),
                }
            });
            if let Err(end) = done {
                break end;
            }
        };
        self.audience.end(end);
    }

    /// Nothing came until `next`.
    fn look(&mut self, now: Instant) -> Result<(), End> {
        self.next = now + HEARTBEAT;
        if !self.aim.is_set() {
            return self.begin(now);
        }
        let Some(target) = self.follow(now)?.filter(|target| !target.is_empty()) else {
            return Ok(());
        };
        if self.hold.is_some() && self.secrets_in(&target, now)?.is_none() {
            self.next = now + RETRY;
            return Ok(());
        }
        // The stream can stop calling altogether while nothing changes.
        self.asked = Some(now);
        self.next = now + ANSWERS_WITHIN;
        self.aim.snap(now);
        Ok(())
    }

    fn begin(&mut self, now: Instant) -> Result<(), End> {
        self.next = now + SOON;
        match self.aim.find(now)? {
            Start::App(app, process) => self.audience.tell(Seen::Bound(app, process)),
            Start::Screen => Ok(()),
            Start::Nothing if now < self.gives_up => Ok(()),
            Start::Nothing => Err(End::lost("Show the shared app's window", true)),
        }
    }

    fn take(&mut self, event: Event<C::Pixels>, now: Instant) -> Result<(), End> {
        match event {
            Event::Picture { pixels, at, is_new } => {
                self.called(now);
                if is_new || self.hold.is_some() || self.is_due(now) {
                    self.consider(&pixels, at, now)?;
                }
            }
            Event::Blank => self.called(now),
            Event::Snapshot { pixels, asked } if self.asked == Some(asked) => {
                self.asked = None;
                self.next = now + RETRY;
                if let Some(pixels) = pixels
                    && self.consider(&pixels, asked, now)?
                {
                    self.next = now + HEARTBEAT;
                }
            }
            Event::Snapshot { .. } => {}
            Event::Found(found) => {
                let is_good_news = self.secrets.learn(found, now);
                if is_good_news && self.hold.is_some() && self.asked.is_none() {
                    self.next = now;
                }
            }
            Event::Ended(end) => {
                self.aim.app_runs()?;
                return Err(end);
            }
            Event::Closed => return Err(End::Unwatched),
        }
        Ok(())
    }

    /// The stream speaks for the screen itself: a picture that was asked for
    /// before is older than what it says.
    fn called(&mut self, now: Instant) {
        self.asked = None;
        self.next = now + HEARTBEAT;
    }

    fn is_due(&self, now: Instant) -> bool {
        self.sent.is_none_or(|sent| now.duration_since(sent) >= HEARTBEAT)
    }

    /// What a picture taken now shows. `None`: nothing that may leave.
    fn follow(&mut self, now: Instant) -> Result<Option<Target>, End> {
        match self.aim.follow(now)? {
            Aimed::At(target) => return Ok(Some(target)),
            Aimed::Later => return Ok(None),
            Aimed::Soon => self.next = now + SOON,
            Aimed::Refused => self.hold_back(Hold::CannotFollow, now)?,
        }
        self.gate.forget();
        Ok(None)
    }

    /// The password fields to hide in a picture taken now. `None`: it cannot
    /// leave.
    fn secrets_in(&mut self, target: &Target, now: Instant) -> Result<Option<Vec<Rect>>, End> {
        let scope = match target.app {
            Some(app) => Scope::App(app.pid),
            None => Scope::Screen {
                front: self.desk.front().map(|front| front.pid),
            },
        };
        match self.secrets.verdict(scope, now, &mut self.looker) {
            Ok(secrets) => Ok(Some(secrets)),
            Err(why) => self.hold_back(why, now).map(|()| None),
        }
    }

    /// Whether it left.
    fn consider(&mut self, pixels: &C::Pixels, at: Instant, now: Instant) -> Result<bool, End> {
        let Some(target) = self.follow(now)?.filter(|target| !target.is_empty()) else {
            return Ok(false);
        };
        if at < target.since {
            // The next one shows it, unless nothing changes any more.
            self.next = now + SOON;
            return Ok(false);
        }
        let Some(secrets) = self.secrets_in(&target, now)? else {
            return Ok(false);
        };
        self.hold = None;
        let view = target.view;
        let cover = Cover::new(view.mapping, target.windows.as_deref(), &secrets);
        let size = [view.mapping.width, view.mapping.height].map(|side| side as usize);
        let is_due = self.is_due(now);
        let encoded = pixels.read(|planes| {
            if [planes.width, planes.height] != size {
                return None;
            }
            let picture = Painted::new(planes, &cover)?;
            let changed = self.gate.changed(&picture);
            let jpeg = match &self.last {
                _ if changed.is_none() && !is_due => return None,
                Some((before, jpeg)) if changed.is_none() && *before == cover => jpeg.clone(),
                _ => jpeg::encode(&picture, self.quality)?,
            };
            Some((jpeg, changed))
        });
        let Some((jpeg, changed)) = encoded.flatten() else {
            return Ok(false);
        };
        // The app can have ended meanwhile.
        self.aim.app_runs()?;
        self.audience.tell(Seen::Shot(Shot {
            jpeg: jpeg.clone(),
            mapping: view.mapping,
            scale: view.display.scale,
            cropped: view.is_cropped(),
            windows: cover.windows().map(|windows| windows as u32),
            changed: changed.map(Area::numbers),
            captured: at,
        }))?;
        self.sent = Some(now);
        self.last = Some((cover, jpeg));
        Ok(true)
    }

    fn hold_back(&mut self, why: Hold, now: Instant) -> Result<(), End> {
        let before = self.hold.take();
        let since = before.as_ref().map_or(now, |hold| hold.since);
        let was_told = before.is_some_and(|hold| hold.is_told && hold.why == why);
        let is_told = was_told || why.needs_help() || now.duration_since(since) >= PATIENCE;
        self.hold = Some(Holding { why, since, is_told });
        match is_told && !was_told {
            true => self.audience.tell(Seen::Held { why, since }),
            false => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
