//! What the user does with their own mouse and keyboard, through XInput 2.

use std::sync::mpsc::Sender;
use std::thread;
use std::time::Instant;

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{self, ConnectionExt as _};

use super::{X11, e};
use crate::keysyms;
use crate::monitor::{Signal, from_raw, is_xtest_device};

/// Start the XInput2 raw-event monitor on its own connection and thread.
pub fn start_monitor(tx: Sender<Signal>) -> Result<(), String> {
    let x = X11::connect()?;
    let v = x.conn.xinput_xi_query_version(2, 2).map_err(e)?.reply().map_err(e)?;
    if (v.major_version, v.minor_version) < (2, 0) {
        return Err("the X server lacks XInput 2".into());
    }
    let escape: Vec<u32> = x
        .keycodes_for(keysyms::ESCAPE)?
        .into_iter()
        .map(|(c, _)| c as u32)
        .collect();
    let devices = x
        .conn
        .xinput_xi_query_device(0u16)
        .map_err(e)?
        .reply()
        .map_err(e)?
        .infos;
    let xtest: Vec<u16> = devices
        .iter()
        .filter(|d| is_xtest_device(&String::from_utf8_lossy(&d.name)))
        .map(|d| d.deviceid)
        .collect();
    let mask = xinput::XIEventMask::RAW_KEY_PRESS
        | xinput::XIEventMask::RAW_KEY_RELEASE
        | xinput::XIEventMask::RAW_BUTTON_PRESS
        | xinput::XIEventMask::RAW_BUTTON_RELEASE
        | xinput::XIEventMask::RAW_MOTION;
    // Raw events are selected on the root for all master devices (id 1).
    x.conn
        .xinput_xi_select_events(
            x.root,
            &[xinput::EventMask {
                deviceid: 1,
                mask: vec![mask],
            }],
        )
        .map_err(e)?
        .check()
        .map_err(e)?;
    thread::Builder::new()
        .name("freefall-xi2-monitor".into())
        .spawn(move || {
            let start = Instant::now();
            loop {
                let Ok(event) = x.conn.wait_for_event() else { return };
                let t = start.elapsed().as_secs_f64();
                let raw = match event {
                    Event::XinputRawKeyPress(r) | Event::XinputRawKeyRelease(r) => {
                        Some((r.event_type, r.detail, r.sourceid))
                    }
                    Event::XinputRawButtonPress(r) | Event::XinputRawButtonRelease(r) | Event::XinputRawMotion(r) => {
                        Some((r.event_type, r.detail, r.sourceid))
                    }
                    _ => None,
                };
                if let Some((kind, detail, source)) = raw
                    && let Some(u) = from_raw(kind, detail, source, &escape, &xtest, t)
                    && tx.send(Signal::User(u)).is_err()
                {
                    return; // the session ended
                }
            }
        })
        .map_err(|err| format!("monitor thread: {err}"))?;
    Ok(())
}
