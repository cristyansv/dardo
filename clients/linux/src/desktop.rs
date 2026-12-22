//! The desktop a session runs on, X11 or Wayland: what looks at its screen,
//! reads and uses its elements, and hears its user.

use std::env;
use std::rc::Rc;
use std::time::Duration;

use freefall_client_core::args::Args;
use freefall_client_core::backend::{Accessibility, AxAction, Backends, Capture, Input};
use freefall_client_core::plan::Mapping;
use freefall_client_core::privacy::{AxNode, ProcessProbe, TargetBinding};
use freefall_client_core::runner::Opened;
use freefall_protocol::Mode;
use freefall_protocol::brain::AxElement;

use crate::atspi_dbus::DbusSource;
use crate::ax::AtspiAx;
use crate::display::{self, DisplayServer};
use crate::input::ElementsOnly;
use crate::monitor::{self, Monitor};
use crate::portal_dbus::{self, Portal, PortalCapture, RemoteInput};
use crate::proc::{self, ProcProbe};
use crate::target::{self, Candidate};
use crate::x11::{self, X11, X11Capture, XTestInput};

/// How long `--private NAME` waits for the app to register on the AT-SPI bus
/// after `DbusSource::connect` turned accessibility on, and how often it looks
/// (see [`target::resolve_waiting`]).
const REGISTER_WAIT: Duration = Duration::from_secs(5);
const REGISTER_POLL: Duration = Duration::from_millis(250);

pub fn open(args: &Args) -> Result<Opened, String> {
    let server = display::detect(&|name| env::var(name).ok())
        .ok_or("there is no desktop to look at: neither WAYLAND_DISPLAY nor DISPLAY is set")?;
    let x = match server {
        DisplayServer::X11 => Some(X11::connect()?),
        DisplayServer::Wayland => None,
    };
    // Only for an app the user picked: a session of the whole screen reads no
    // elements, and to connect turns accessibility on for every app.
    let mut bus = match args.private {
        Some(_) => Some(
            DbusSource::connect()
                .map_err(|why| format!("--private needs the accessibility bus of the desktop (at-spi2-core): {why}"))?,
        ),
        None => None,
    };
    let target = match (&args.private, &mut bus) {
        (Some(name), Some(bus)) => Some(target::resolve_waiting(name, REGISTER_WAIT, REGISTER_POLL, || {
            let mut candidates = on_the_bus(bus);
            candidates.extend(x.iter().flat_map(|x| x.candidates(&ProcProbe)));
            candidates
        })?),
        _ => None,
    };
    let (capture, input, monitor) = match x {
        Some(x) => with_x11(x, args.mode, target)?,
        None => with_portal(args.mode, target)?,
    };
    let ax: Box<dyn Accessibility> = match bus {
        Some(bus) => Box::new(AtspiAx::new(bus, Box::new(ProcProbe))),
        None => Box::new(NoElements),
    };
    Ok(Opened {
        backends: Backends {
            capture,
            ax,
            input,
            probe: Box::new(ProcProbe),
        },
        target,
        user: monitor::user(args.mode, monitor)?,
    })
}

/// What looks, what acts, and what watches the user, if it can.
type Parts = (Box<dyn Capture>, Box<dyn Input>, Result<Monitor, String>);

fn with_x11(x: X11, mode: Mode, target: Option<TargetBinding>) -> Result<Parts, String> {
    let input: Box<dyn Input> = match mode {
        Mode::Drive => Box::new(XTestInput::new(X11::connect()?)?),
        _ => Box::new(ElementsOnly),
    };
    let capture = X11Capture::new(x, target)?;
    Ok((Box::new(capture), input, Monitor::start(x11::start_monitor)))
}

fn with_portal(mode: Mode, target: Option<TargetBinding>) -> Result<Parts, String> {
    let mut session = Portal::connect()?.start(target.is_some(), mode == Mode::Drive)?;
    let frames = frames(session.fd.take().ok_or("no PipeWire remote")?, &session.stream)?;
    let session = Rc::new(session);
    let input: Box<dyn Input> = match mode {
        Mode::Drive => Box::new(RemoteInput::new(session.clone())),
        _ => Box::new(ElementsOnly),
    };
    let capture = PortalCapture::new(session, frames, target);
    let monitor = Monitor::start(portal_dbus::start_shortcut_monitor);
    Ok((Box::new(capture), input, monitor))
}

#[cfg(feature = "pipewire")]
fn frames(
    remote: zbus::zvariant::OwnedFd,
    stream: &crate::portal::Stream,
) -> Result<Box<dyn portal_dbus::FrameSource>, String> {
    Ok(Box::new(crate::pw::PipeWireFrames::start(remote, stream)?))
}

#[cfg(not(feature = "pipewire"))]
fn frames(_: zbus::zvariant::OwnedFd, _: &crate::portal::Stream) -> Result<Box<dyn portal_dbus::FrameSource>, String> {
    Err("this build cannot look at a Wayland screen: it was made without the feature pipewire".into())
}

fn on_the_bus(bus: &mut DbusSource) -> Vec<Candidate> {
    let candidate = |(pid, name)| {
        let start_time = ProcProbe.start_time(pid)?;
        let mut names = proc::names(pid);
        names.push(name);
        Some(Candidate {
            binding: TargetBinding { pid, start_time },
            names,
        })
    };
    bus.app_names().into_iter().filter_map(candidate).collect()
}

/// Of the whole screen no app's elements are read.
struct NoElements;

impl Accessibility for NoElements {
    fn tree(&mut self, _: TargetBinding, _: &Mapping) -> Result<Vec<AxNode>, String> {
        Ok(vec![])
    }

    fn act(&mut self, _: TargetBinding, _: &AxElement, _: &AxAction) -> Result<(), String> {
        Err("no_target_app".into())
    }
}
