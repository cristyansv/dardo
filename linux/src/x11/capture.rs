//! Pictures: of the whole screen from the root window, and with one app
//! chosen from the pixmaps of its own windows (Composite), never from the
//! screen.

use std::cell::RefCell;
use std::collections::HashMap;
use std::iter;
use std::thread::sleep;
use std::time::{Duration, Instant};

use freefall_console::backend::{Capture, Frame};
use freefall_console::canvas::Canvas;
use freefall_console::privacy::{CapturePlan, TargetBinding, WindowInfo};
use freefall_picture::Picture;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::Event;
use x11rb::protocol::composite::{self, ConnectionExt as _};
use x11rb::protocol::damage::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{ChangeWindowAttributesAux, ConnectionExt as _, EventMask, Window};
use x11rb::wrapper::ConnectionExt as _;

use super::{X11, e};
use crate::proc::ProcProbe;
use crate::windows::{self, Owned, PaintTracker, X11Window};

/// How long an app has to draw its window again before it is looked at later.
const DRAWS_IN: Duration = Duration::from_millis(300);

pub struct X11Capture {
    x: X11,
    probe: ProcProbe,
    /// Private mode: the only app instance frames may be built from.
    target: Option<TargetBinding>,
    /// Frames this capture redirected (Automatic) with their Damage object;
    /// unredirected and destroyed on drop.
    redirected: RefCell<HashMap<Window, u32>>,
    /// Which redirected frames hold only their app's own pixels.
    paint: RefCell<PaintTracker>,
}

impl X11Capture {
    pub fn new(x: X11, target: Option<TargetBinding>) -> Result<X11Capture, String> {
        let has = |name: &'static str| x.conn.extension_information(name).ok().flatten().is_some();
        let window_pixmaps = || {
            has(composite::X11_EXTENSION_NAME)
                && has(damage::X11_EXTENSION_NAME)
                && x.conn
                    .composite_query_version(0, 4)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .is_some()
                && x.conn
                    .damage_query_version(1, 1)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .is_some()
        };
        if target.is_some() && !window_pixmaps() {
            return Err("Private mode needs the X Composite and Damage extensions, which this X server lacks".into());
        }
        Ok(X11Capture {
            x,
            probe: ProcProbe,
            target,
            redirected: RefCell::new(HashMap::new()),
            paint: RefCell::new(PaintTracker::default()),
        })
    }

    fn owned(&self) -> Vec<Owned> {
        windows::owned(&self.x.list(), &self.probe)
    }

    /// Which of the target's windows hold only what it drew into them itself.
    /// A window that cannot be watched, such as one closed a moment ago, is
    /// not one of them.
    fn watch(&self, owned: &[Owned], target: TargetBinding) -> Result<(), String> {
        for window in windows::shown(owned, target) {
            let [x, y] = window.offset;
            let client = [x, y, window.rect[2], window.rect[3]];
            if self.paint.borrow().tracked(window.frame) {
                self.paint.borrow_mut().update_client(window.frame, client);
            } else {
                let _ = self.redirect(window, client);
            }
        }
        self.pump()
    }

    /// Redirect a frame, watch it for drawing (Damage) and for map and size
    /// changes (StructureNotify), and let the app repaint it all.
    fn redirect(&self, window: &X11Window, client: [i32; 4]) -> Result<(), String> {
        let c = &self.x.conn;
        // Read before the redirect: a resize in between leaves a stale
        // size, so the next ConfigureNotify resets (never the reverse).
        let geo = c.get_geometry(window.frame).map_err(e)?.reply().map_err(e)?;
        c.composite_redirect_window(window.frame, composite::Redirect::AUTOMATIC)
            .map_err(e)?
            .check()
            .map_err(e)?;
        c.change_window_attributes(
            window.frame,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
        )
        .map_err(e)?;
        let damage = c.generate_id().map_err(e)?;
        c.damage_create(damage, window.frame, damage::ReportLevel::BOUNDING_BOX)
            .map_err(e)?;
        self.redirected.borrow_mut().insert(window.frame, damage);
        // The server reports the whole window at once, its seed copy
        // included. That is heard before the window is tracked: only what is
        // drawn from now on counts.
        self.pump()?;
        let size = [geo.width.into(), geo.height.into()];
        self.paint.borrow_mut().track(window.frame, client, size);
        if self.is_composited() {
            self.paint.borrow_mut().on_damage(window.frame, client);
            return Ok(());
        }
        // A window in the window is cleared by itself.
        let inside = c.query_tree(window.id).map_err(e)?.reply().map_err(e)?.children;
        for part in iter::once(window.id).chain(inside) {
            c.clear_area(true, part, 0, 0, 0, 0).map_err(e)?;
        }
        let until = Instant::now() + DRAWS_IN;
        while !self.paint.borrow().painted(window.frame) && Instant::now() < until {
            sleep(Duration::from_millis(10));
            self.pump()?;
        }
        Ok(())
    }

    /// With a compositor every window has a pixmap of its own from the start,
    /// and no other window was ever copied into it.
    fn is_composited(&self) -> bool {
        let owner = self.x.conn.get_selection_owner(self.x.atoms.compositor).ok();
        let owner = owner.and_then(|owner| owner.reply().ok());
        owner.is_some_and(|reply| reply.owner != x11rb::NONE)
    }

    /// Apply every pending Damage, map and configure event.
    fn pump(&self) -> Result<(), String> {
        self.x.conn.sync().map_err(e)?;
        while let Some(event) = self.x.conn.poll_for_event().map_err(e)? {
            let mut paint = self.paint.borrow_mut();
            match event {
                Event::DamageNotify(d) => {
                    paint.on_damage(
                        d.drawable,
                        [
                            d.area.x as i32,
                            d.area.y as i32,
                            d.area.width as i32,
                            d.area.height as i32,
                        ],
                    );
                    // Re-arm: with a bounding-box level the next report comes only after a subtract.
                    let _ = self.x.conn.damage_subtract(d.damage, x11rb::NONE, x11rb::NONE);
                }
                Event::MapNotify(m) => paint.on_map_change(m.window),
                Event::UnmapNotify(u) => paint.on_map_change(u.window),
                Event::ConfigureNotify(c) => paint.on_configure(c.window, c.width as i32, c.height as i32),
                Event::DestroyNotify(d) => {
                    paint.forget(d.window);
                    self.redirected.borrow_mut().remove(&d.window);
                }
                _ => {}
            }
        }
        self.x.conn.flush().map_err(e)
    }

    /// The whole of an area, whatever is on it.
    fn area(&self, area: [f64; 4]) -> Result<Picture, String> {
        let [x, y, w, h] = area.map(|side| side.round() as i64);
        let visual = self.x.conn.setup().roots[self.x.screen].root_visual;
        self.x
            .image(self.x.root, visual, x as i16, y as i16, w as u16, h as u16)
    }

    /// The pixmap of a window, whatever lies on top of it.
    fn window(&self, window: &X11Window) -> Result<Picture, String> {
        let c = &self.x.conn;
        let attributes = c.get_window_attributes(window.frame).map_err(e)?.reply().map_err(e)?;
        let pixmap = c.generate_id().map_err(e)?;
        c.composite_name_window_pixmap(window.frame, pixmap)
            .map_err(e)?
            .check()
            .map_err(e)?;
        let [x, y] = window.offset.map(|side| side as i16);
        let side = |length: i32| length.clamp(1, i32::from(u16::MAX)) as u16;
        let (w, h) = (side(window.rect[2]), side(window.rect[3]));
        let picture = self.x.image(pixmap, attributes.visual, x, y, w, h);
        let _ = c.free_pixmap(pixmap);
        picture
    }

    /// Only the windows of the target, and never a fallback to the screen.
    fn private(&self, target: TargetBinding, plan: &CapturePlan) -> Result<Option<Frame>, String> {
        let owned = self.owned();
        self.watch(&owned, target)?;
        // Not yet repainted since its pixmap was made: its pixels may be
        // another window's, so it stays black.
        let painted = |window: &X11Window| self.paint.borrow().painted(window.frame);
        let seen: Vec<_> = windows::shown(&owned, target)
            .filter(|window| plan.shows(window.rect.map(f64::from)) && painted(window))
            .filter_map(|window| Some((window, self.window(window).ok()?)))
            .collect();
        // A resize or remap while it was read makes that a seed copy: hear of
        // it now, and leave the window out.
        self.pump()?;
        // A point is a pixel here.
        let mut canvas = Canvas::new(plan, [1.0; 2]);
        for (window, picture) in seen.iter().filter(|(window, _)| painted(window)) {
            canvas.show(picture, window.rect.map(f64::from));
        }
        Ok(canvas.frame(Some(target)))
    }
}

impl Drop for X11Capture {
    fn drop(&mut self) {
        for (w, damage) in self.redirected.borrow_mut().drain() {
            let _ = self.x.conn.damage_destroy(damage);
            let _ = self
                .x
                .conn
                .composite_unredirect_window(w, composite::Redirect::AUTOMATIC);
        }
        let _ = self.x.conn.flush();
    }
}

impl Capture for X11Capture {
    fn displays(&self) -> Vec<[f64; 4]> {
        self.x.monitors()
    }

    fn windows(&self) -> Vec<WindowInfo> {
        let owned = self.owned();
        // Any X error: no window of the target counts as on the screen.
        let watched = self.target.is_some_and(|target| self.watch(&owned, target).is_ok());
        let paint = self.paint.borrow();
        windows::infos(&owned, self.target, |frame| watched && paint.painted(frame))
    }

    fn grab(&mut self, _display: u32, plan: &CapturePlan) -> Result<Option<Frame>, String> {
        match (plan.keep.is_some(), self.target) {
            (false, _) => Ok(Some(Frame {
                picture: self.area(plan.region)?,
                owner: None,
            })),
            (true, Some(target)) => self.private(target, plan),
            (true, None) => Err("Private mode without a bound target".into()),
        }
    }
}
