//! The user's mouse and keyboard, through XTest.

use std::thread;
use std::time::Duration;

use freefall_console::backend::Input;
use freefall_console::plan::PlannedEvent;
use freefall_console::privacy::TargetBinding;
use freefall_protocol::Mode;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::{self, ConnectionExt as _};
use x11rb::protocol::xtest::{self, ConnectionExt as _};
use x11rb::wrapper::ConnectionExt as _;

use super::{X11, e};
use crate::input::{ElementsOnly, Op, ops};
use crate::keysyms;

/// XTest input for drive mode only: it moves the user's pointer and goes to
/// the focused window. Refuses while the user holds a modifier.
pub struct XTestInput {
    x: X11,
}

impl XTestInput {
    pub fn new(x: X11) -> Result<XTestInput, String> {
        x.conn
            .extension_information(xtest::X11_EXTENSION_NAME)
            .map_err(e)?
            .ok_or("the X server lacks XTest")?;
        Ok(XTestInput { x })
    }

    fn user_holds_modifier(&self) -> Result<bool, String> {
        let keys = self.x.conn.query_keymap().map_err(e)?.reply().map_err(e)?.keys;
        for sym in keysyms::MODIFIERS {
            for (code, _) in self.x.keycodes_for(sym)? {
                if keys[(code / 8) as usize] & (1 << (code % 8)) != 0 {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn fake(&self, kind: u8, detail: u8, x: i16, y: i16) -> Result<(), String> {
        self.x
            .conn
            .xtest_fake_input(kind, detail, 0, self.x.root, x, y, 0)
            .map_err(e)?;
        Ok(())
    }

    fn key(&self, keysym: u32, press: bool) -> Result<(), String> {
        let kind = if press {
            xproto::KEY_PRESS_EVENT
        } else {
            xproto::KEY_RELEASE_EVENT
        };
        if let Some((code, shift)) = self.x.keycodes_for(keysym)?.into_iter().min_by_key(|(_, s)| *s) {
            let shift_code = if shift {
                self.x.keycodes_for(0xffe1)?.first().map(|(c, _)| *c)
            } else {
                None
            };
            if let (Some(s), true) = (shift_code, press) {
                self.fake(xproto::KEY_PRESS_EVENT, s, 0, 0)?;
            }
            self.fake(kind, code, 0, 0)?;
            if let (Some(s), false) = (shift_code, press) {
                self.fake(xproto::KEY_RELEASE_EVENT, s, 0, 0)?;
            }
            return Ok(());
        }
        // Not on the keyboard: borrow an unused keycode for this keysym, as
        // xdotool does, and give it back after the release.
        let (min, per, syms) = self.x.keyboard_map()?;
        let per_n = per.max(1) as usize;
        let spare = syms
            .chunks(per_n)
            .enumerate()
            .rev()
            .find(|(_, c)| c.iter().all(|s| *s == 0))
            .map(|(i, _)| min + i as u8)
            .ok_or("bad_command: no free keycode for this character")?;
        let set = |sym: u32| -> Result<(), String> {
            self.x
                .conn
                .change_keyboard_mapping(1, spare, per, &vec![sym; per_n])
                .map_err(e)?
                .check()
                .map_err(e)
        };
        if press {
            set(keysym)?;
            self.x.conn.sync().map_err(e)?;
            self.fake(kind, spare, 0, 0)?;
        } else {
            self.fake(kind, spare, 0, 0)?;
            self.x.conn.sync().map_err(e)?;
            set(0)?;
        }
        Ok(())
    }
}

impl Input for XTestInput {
    fn post(&mut self, events: &[PlannedEvent], mode: Mode, target: Option<TargetBinding>) -> Result<(), String> {
        if mode != Mode::Drive {
            return ElementsOnly.post(events, mode, target);
        }
        if self.user_holds_modifier()? {
            return Err("bad_command: the user holds a modifier key".into());
        }
        for op in ops(events)? {
            match op {
                Op::Motion { x, y } => {
                    self.fake(xproto::MOTION_NOTIFY_EVENT, 0, x.floor() as i16, y.floor() as i16)?;
                }
                Op::Button { button, press } => {
                    let kind = if press {
                        xproto::BUTTON_PRESS_EVENT
                    } else {
                        xproto::BUTTON_RELEASE_EVENT
                    };
                    self.fake(kind, keysyms::x_button(button), 0, 0)?;
                }
                Op::Scroll { x_button, count } => {
                    for _ in 0..count {
                        self.fake(xproto::BUTTON_PRESS_EVENT, x_button, 0, 0)?;
                        self.fake(xproto::BUTTON_RELEASE_EVENT, x_button, 0, 0)?;
                    }
                }
                Op::Key { keysym, press } => self.key(keysym, press)?,
                Op::Sleep { ms } => {
                    self.x.conn.flush().map_err(e)?;
                    thread::sleep(Duration::from_millis(ms));
                }
            }
        }
        self.x.conn.sync().map_err(e)
    }
}
