//! Top-level windows as X11 lists them, and which of them a Private-mode
//! frame may be built from. Pure: the X11 backend fills `X11Window` from
//! `_NET_CLIENT_LIST_STACKING` (or the root's children without a window
//! manager), `_NET_WM_PID`, the geometry and the map state.

use std::collections::HashMap;

use freefall_console::privacy::{ProcessProbe, TargetBinding, WindowInfo};

#[derive(Debug, Clone, PartialEq)]
pub struct X11Window {
    /// The client window (holds `_NET_WM_PID`).
    pub id: u32,
    /// Its top-level ancestor (the window manager's frame, or the window
    /// itself without one). Composite names a pixmap for this one.
    pub frame: u32,
    pub pid: Option<u32>,
    /// Client area in root coordinates (no decorations: the WM draws those).
    pub rect: [i32; 4],
    /// Client origin inside the frame.
    pub offset: [i32; 2],
    pub viewable: bool,
    /// `_NET_WM_STATE_HIDDEN` (minimized).
    pub hidden: bool,
}

/// A window with its owning app instance (pid plus /proc start time).
#[derive(Debug, Clone, PartialEq)]
pub struct Owned {
    pub win: X11Window,
    pub owner: TargetBinding,
}

/// Windows with a pid whose process still exists; bottom to top.
pub fn owned(windows: &[X11Window], probe: &dyn ProcessProbe) -> Vec<Owned> {
    windows
        .iter()
        .filter_map(|w| {
            let pid = w.pid?;
            let start_time = probe.start_time(pid)?;
            Some(Owned {
                win: w.clone(),
                owner: TargetBinding { pid, start_time },
            })
        })
        .collect()
}

/// The windows of an app instance that are on the screen; bottom to top.
pub fn shown(owned: &[Owned], target: TargetBinding) -> impl Iterator<Item = &X11Window> {
    owned
        .iter()
        .filter(move |o| o.owner == target)
        .map(|o| &o.win)
        .filter(|w| w.viewable && !w.hidden)
}

/// As the core wants them, the topmost first. A window of the `target` of
/// Private mode counts as on the screen only when `painted(frame)` says the
/// app drew all of it since its pixmap was made (see [`PaintTracker`]).
pub fn infos(owned: &[Owned], target: Option<TargetBinding>, painted: impl Fn(u32) -> bool) -> Vec<WindowInfo> {
    let info = |o: &Owned| WindowInfo {
        owner: o.owner,
        rect: o.win.rect.map(f64::from),
        on_screen: o.win.viewable && !o.win.hidden && (Some(o.owner) != target || painted(o.win.frame)),
    };
    owned.iter().rev().map(info).collect()
}

/// Whether each redirected top-level frame holds only its app's own pixels.
///
/// When Composite first redirects a window, or reallocates its pixmap (map
/// after a minimize, resize), the server seeds the pixmap from the screen,
/// other windows stacked on top included. A frame may use the window only
/// after the Damage extension has reported drawing, made after that moment,
/// that covers the whole client area. Until then the window counts as not
/// on screen, so Private mode sends no frame of it.
#[derive(Debug, Default)]
pub struct PaintTracker {
    frames: HashMap<u32, Paint>,
}

#[derive(Debug, Clone, PartialEq)]
struct Paint {
    /// Client area inside the frame, `[x, y, w, h]`.
    client: [i32; 4],
    /// Frame size when tracking started, then from the last ConfigureNotify.
    size: [i32; 2],
    /// Bounding box of the damage reported since the last reset.
    covered: Option<[i32; 4]>,
    painted: bool,
}

fn union(a: [i32; 4], b: [i32; 4]) -> [i32; 4] {
    let x1 = a[0].min(b[0]);
    let y1 = a[1].min(b[1]);
    let x2 = (a[0] + a[2]).max(b[0] + b[2]);
    let y2 = (a[1] + a[3]).max(b[1] + b[3]);
    [x1, y1, x2 - x1, y2 - y1]
}

fn contains(outer: [i32; 4], inner: [i32; 4]) -> bool {
    outer[0] <= inner[0]
        && outer[1] <= inner[1]
        && outer[0] + outer[2] >= inner[0] + inner[2]
        && outer[1] + outer[3] >= inner[1] + inner[3]
}

impl PaintTracker {
    pub fn tracked(&self, frame: u32) -> bool {
        self.frames.contains_key(&frame)
    }

    /// Start tracking a redirected frame, once the report that comes with its
    /// Damage object was heard. Its client area is `client`, relative to the
    /// frame; `size` is the frame's geometry, so the first resize already
    /// counts.
    pub fn track(&mut self, frame: u32, client: [i32; 4], size: [i32; 2]) {
        self.frames.insert(
            frame,
            Paint {
                client,
                size,
                covered: None,
                painted: false,
            },
        );
    }

    pub fn forget(&mut self, frame: u32) {
        self.frames.remove(&frame);
    }

    fn reset(p: &mut Paint) {
        p.covered = None;
        p.painted = false;
    }

    /// The listing saw the client area at `client`: a move or resize inside
    /// the frame means a new pixmap and a fresh wait.
    pub fn update_client(&mut self, frame: u32, client: [i32; 4]) {
        if let Some(p) = self.frames.get_mut(&frame)
            && p.client != client
        {
            p.client = client;
            Self::reset(p);
        }
    }

    /// DamageNotify with `area` relative to the frame.
    pub fn on_damage(&mut self, frame: u32, area: [i32; 4]) {
        if let Some(p) = self.frames.get_mut(&frame) {
            let covered = p.covered.map_or(area, |c| union(c, area));
            p.covered = Some(covered);
            if contains(covered, p.client) {
                p.painted = true;
            }
        }
    }

    /// MapNotify or UnmapNotify: the pixmap is new or gone.
    pub fn on_map_change(&mut self, frame: u32) {
        if let Some(p) = self.frames.get_mut(&frame) {
            Self::reset(p);
        }
    }

    /// ConfigureNotify: a new size means a new pixmap; a move does not.
    pub fn on_configure(&mut self, frame: u32, width: i32, height: i32) {
        if let Some(p) = self.frames.get_mut(&frame) {
            if p.size != [width, height] {
                Self::reset(p);
            }
            p.size = [width, height];
        }
    }

    pub fn painted(&self, frame: u32) -> bool {
        self.frames.get(&frame).is_some_and(|p| p.painted)
    }
}

#[cfg(test)]
mod tests {
    use freefall_console::privacy::{CaptureScope, plan_capture};

    use super::*;

    const DISPLAY: [f64; 4] = [0.0, 0.0, 1920.0, 1080.0];
    const APP: TargetBinding = TargetBinding {
        pid: 10,
        start_time: 100,
    };

    #[test]
    fn a_window_counts_only_after_damage_covers_it_and_again_after_map_or_resize() {
        let mut t = PaintTracker::default();
        assert!(!t.painted(7), "untracked is never painted");
        t.on_damage(7, [0, 0, 100, 100]);
        assert!(!t.painted(7), "damage before tracking does not count");
        t.track(7, [0, 20, 400, 300], [400, 320]);
        assert!(!t.painted(7), "freshly redirected: seeded from the screen");
        t.on_damage(7, [0, 20, 400, 150]);
        assert!(!t.painted(7), "half the client area drawn");
        t.on_damage(7, [0, 170, 400, 150]);
        assert!(t.painted(7), "the whole client area drawn");
        t.on_configure(7, 400, 320);
        t.on_configure(7, 400, 320);
        assert!(t.painted(7), "a move or a repeated size keeps it");
        t.on_configure(7, 500, 320);
        assert!(!t.painted(7), "resized: new pixmap");
        t.on_damage(7, [0, 0, 500, 320]);
        assert!(t.painted(7));
        t.on_map_change(7);
        assert!(!t.painted(7), "remapped after a minimize");
        t.on_damage(7, [0, 0, 500, 320]);
        t.update_client(7, [0, 20, 400, 300]);
        assert!(t.painted(7), "same client area");
        t.update_client(7, [0, 20, 410, 300]);
        assert!(!t.painted(7), "client area changed");
        t.forget(7);
        assert!(!t.tracked(7));
    }

    #[test]
    fn there_is_no_picture_of_a_window_until_its_app_has_drawn_all_of_it() {
        let list = owned(
            &[win(1, Some(10), [100, 100, 400, 300])],
            &Probe(HashMap::from([(10, 100)])),
        );
        let frame = list[0].win.frame;
        let scope = CaptureScope::Private {
            display: 1,
            binding: APP,
            name: "app".into(),
        };
        let windows = |paint: &PaintTracker| {
            let plan = plan_capture(&scope, DISPLAY, &infos(&list, Some(APP), |frame| paint.painted(frame)));
            plan.map(|plan| plan.windows)
        };
        let mut paint = PaintTracker::default();
        assert_eq!(windows(&paint), None);
        paint.track(frame, [0, 0, 400, 300], [400, 300]);
        paint.on_damage(frame, [0, 0, 400, 300]);
        assert_eq!(windows(&paint), Some(Some(1)));
        // The first event about it already has another size.
        paint.on_configure(frame, 500, 300);
        assert_eq!(windows(&paint), None);
        paint.on_damage(frame, [0, 0, 500, 300]);
        assert_eq!(windows(&paint), Some(Some(1)));
    }

    struct Probe(HashMap<u32, u64>);
    impl ProcessProbe for Probe {
        fn start_time(&self, pid: u32) -> Option<u64> {
            self.0.get(&pid).copied()
        }
    }

    fn win(id: u32, pid: Option<u32>, rect: [i32; 4]) -> X11Window {
        X11Window {
            id,
            frame: id + 1000,
            pid,
            rect,
            offset: [0, 0],
            viewable: true,
            hidden: false,
        }
    }

    #[test]
    fn a_window_belongs_to_a_process_that_still_runs() {
        let mut minimized = win(4, Some(10), [0, 0, 50, 50]);
        minimized.hidden = true;
        let list = [
            win(1, Some(10), [100, 100, 400, 300]),
            win(2, Some(20), [100, 100, 400, 300]), // another app, above it
            win(3, None, [0, 0, 1920, 1080]),       // nobody says whose it is
            win(5, Some(30), [0, 0, 10, 10]),       // its process is gone
            minimized,
            win(6, Some(10), [1800, 0, 400, 300]),
        ];
        let list = owned(&list, &Probe(HashMap::from([(10, 100), (20, 200)])));
        let numbers = |windows: Vec<&X11Window>| windows.iter().map(|w| w.id).collect::<Vec<_>>();
        assert_eq!(numbers(list.iter().map(|o| &o.win).collect()), [1, 2, 4, 6]);
        assert_eq!(numbers(shown(&list, APP).collect()), [1, 6]);
        // Another process has its number by now.
        let reused = TargetBinding { start_time: 999, ..APP };
        assert_eq!(shown(&list, reused).count(), 0);

        let infos = infos(&list, None, |_| false);
        assert_eq!(
            infos.iter().map(|w| w.on_screen).collect::<Vec<_>>(),
            [true, false, true, true]
        );
        assert_eq!(infos[0].rect, [1800.0, 0.0, 400.0, 300.0], "the topmost first");
    }
}
