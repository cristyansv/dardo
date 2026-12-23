//! Background mode for raw lines (click X Y, type, press): window messages
//! posted to the bound target only, pure. The user's pointer never moves and
//! nothing goes to the foreground app: each message is posted to a window
//! the real backend has checked belongs to the target instance (the window
//! under the point for mouse messages, the target's focused window for keys).
//!
//! Element lines (press #N, type #N, focus #N) do not come here: they go
//! through UI Automation patterns ([`crate::uia`]), which is the preferred
//! path. Posted messages do not change the keyboard state, so shortcuts with
//! modifiers (ctrl+s) are refused here. So are the keys for sound and music,
//! which are for Windows and not for a window.

use freefall_console::plan::{Button, PlannedEvent};

use crate::hooks::WM_MOUSEMOVE;
use crate::keys::{self, Vk};

pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_RBUTTONDOWN: u32 = 0x0204;
pub const WM_RBUTTONUP: u32 = 0x0205;
pub const WM_MBUTTONDOWN: u32 = 0x0207;
pub const WM_MBUTTONUP: u32 = 0x0208;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_MOUSEHWHEEL: u32 = 0x020E;
pub const MK_LBUTTON: usize = 0x0001;
pub const MK_RBUTTON: usize = 0x0002;
pub const MK_MBUTTON: usize = 0x0010;
/// From the message of a press to that of the second one of a double click.
const TWICE: u32 = 2;

/// One message to post. Mouse messages carry the global point; the backend
/// finds the window under it, checks its owner and converts to client
/// coordinates (wheel messages keep screen coordinates, as Windows does).
#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    Mouse { msg: u32, x: f64, y: f64, wparam: usize },
    Wheel { msg: u32, x: f64, y: f64, delta: i16 },
    Key { msg: u32, vk: u16 },
    Char { unit: u16 },
    Sleep { ms: u64 },
}

fn button_msgs(b: Button) -> (u32, u32, usize) {
    match b {
        Button::Left => (WM_LBUTTONDOWN, WM_LBUTTONUP, MK_LBUTTON),
        Button::Right => (WM_RBUTTONDOWN, WM_RBUTTONUP, MK_RBUTTON),
        Button::Middle => (WM_MBUTTONDOWN, WM_MBUTTONUP, MK_MBUTTON),
    }
}

/// What a window gets for a press, whose class may not ask for double clicks.
/// Windows sees to that for the real mouse, and not for a message.
pub fn for_class(msg: u32, takes_double_clicks: bool) -> u32 {
    let twice = [WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_MBUTTONDOWN].map(|down| down + TWICE);
    match twice.contains(&msg) && !takes_double_clicks {
        true => msg - TWICE,
        false => msg,
    }
}

/// The messages for planned events. Mouse events need a point first (every
/// planned click starts with a move); modifier keys are refused.
pub fn messages(events: &[PlannedEvent]) -> Result<Vec<Msg>, String> {
    let mut out = Vec::new();
    let mut at: Option<(f64, f64)> = None;
    let mut buttons = 0usize;
    // The press that another one here makes a double click.
    let mut once: Option<Button> = None;
    for e in events {
        match e {
            PlannedEvent::MouseMove { x, y } => {
                at = Some((*x, *y));
                once = None;
                // The pointer stays where it is. Only of a drag the window has to know.
                if buttons != 0 {
                    out.push(Msg::Mouse {
                        msg: WM_MOUSEMOVE,
                        x: *x,
                        y: *y,
                        wparam: buttons,
                    });
                }
            }
            PlannedEvent::MouseDown { button } | PlannedEvent::MouseUp { button } => {
                let (x, y) = at.ok_or("not_in_background: no button is held there")?;
                let (down, up, mk) = button_msgs(*button);
                let msg = if matches!(e, PlannedEvent::MouseDown { .. }) {
                    buttons |= mk;
                    let is_second = once.take() == Some(*button);
                    once = (!is_second).then_some(*button);
                    if is_second { down + TWICE } else { down }
                } else {
                    buttons &= !mk;
                    up
                };
                out.push(Msg::Mouse {
                    msg,
                    x,
                    y,
                    wparam: buttons,
                });
            }
            PlannedEvent::Scroll { dx, dy } => {
                let (x, y) = at.ok_or("bad_command: no point for the scroll")?;
                // Same units and signs as drive mode's SendInput records (keys::records).
                let (Some(up), Some(left)) = (keys::wheel_units(*dy), keys::wheel_units(*dx)) else {
                    return Err("scroll distance exceeds the Windows wheel range".into());
                };
                // i16::MIN has no positive twin: refused like any distance out of range.
                let right = left
                    .checked_neg()
                    .ok_or("scroll distance exceeds the Windows wheel range")?;
                for (msg, delta) in [(WM_MOUSEWHEEL, up), (WM_MOUSEHWHEEL, right)] {
                    if delta != 0 {
                        out.push(Msg::Wheel { msg, x, y, delta });
                    }
                }
            }
            PlannedEvent::KeyDown { key } | PlannedEvent::KeyUp { key } => {
                let vk = match keys::virtual_key(key)? {
                    Vk::Code(vk) if keys::MODIFIER_VKS.contains(&vk) => {
                        return Err("not_in_background: no shortcut with a modifier arrives there".into());
                    }
                    Vk::Code(vk) if keys::is_media(vk) => {
                        return Err("not_in_background: no key for sound or music arrives there".into());
                    }
                    Vk::Code(vk) => vk,
                    Vk::NeedsLayout(c) => {
                        // A punctuation key in background: its character, typed.
                        if matches!(e, PlannedEvent::KeyDown { .. }) {
                            out.extend(
                                keys::utf16_units(&c.to_string())
                                    .into_iter()
                                    .map(|unit| Msg::Char { unit }),
                            );
                        }
                        continue;
                    }
                };
                let msg = if matches!(e, PlannedEvent::KeyDown { .. }) {
                    WM_KEYDOWN
                } else {
                    WM_KEYUP
                };
                out.push(Msg::Key { msg, vk });
            }
            PlannedEvent::Unicode { text } => {
                for piece in keys::typed(text) {
                    match piece {
                        keys::Typed::Key(vk) => {
                            out.push(Msg::Key { msg: WM_KEYDOWN, vk });
                            out.push(Msg::Key { msg: WM_KEYUP, vk });
                        }
                        keys::Typed::Unit(unit) => out.push(Msg::Char { unit }),
                    }
                }
            }
            PlannedEvent::Sleep { ms } => out.push(Msg::Sleep { ms: *ms }),
        }
    }
    Ok(out)
}

/// lParam of a WM_KEYDOWN or WM_KEYUP: repeat count 1, the scan code, and
/// for key up the previous-state and transition bits.
pub fn key_lparam(msg: u32, scan: u32, extended: bool) -> isize {
    let mut l = 1u32 | ((scan & 0xFF) << 16);
    if extended {
        l |= 1 << 24;
    }
    if msg == WM_KEYUP {
        l |= (1 << 30) | (1 << 31);
    }
    l as i32 as isize
}

/// lParam with a point: x in the low word, y in the high word, both signed.
pub fn point_lparam(x: i32, y: i32) -> isize {
    (((y as u16 as u32) << 16) | (x as u16 as u32)) as i32 as isize
}

#[cfg(test)]
mod tests {
    use freefall_protocol::NotDone;

    use super::*;

    #[test]
    fn a_click_is_down_and_up_at_the_planned_point() {
        let ev = [
            PlannedEvent::MouseMove { x: 120.5, y: 40.5 },
            PlannedEvent::MouseDown { button: Button::Left },
            PlannedEvent::MouseUp { button: Button::Left },
        ];
        assert_eq!(
            messages(&ev).unwrap(),
            vec![
                Msg::Mouse {
                    msg: WM_LBUTTONDOWN,
                    x: 120.5,
                    y: 40.5,
                    wparam: MK_LBUTTON
                },
                Msg::Mouse {
                    msg: WM_LBUTTONUP,
                    x: 120.5,
                    y: 40.5,
                    wparam: 0
                },
            ]
        );
        assert!(
            messages(&[PlannedEvent::MouseDown { button: Button::Left }]).is_err(),
            "no point"
        );
    }

    fn mouse(events: &[PlannedEvent]) -> Vec<(u32, f64, usize)> {
        let messages = messages(events).unwrap().into_iter();
        let of = |message| match message {
            Msg::Mouse { msg, x, wparam, .. } => (msg, x, wparam),
            other => panic!("{other:?}"),
        };
        messages.map(of).collect()
    }

    #[test]
    fn the_second_press_of_a_double_click_says_so() {
        let there = [PlannedEvent::MouseMove { x: 5.0, y: 5.0 }];
        for (button, down, twice, held) in [
            (Button::Left, WM_LBUTTONDOWN, 0x0203, MK_LBUTTON),
            (Button::Right, WM_RBUTTONDOWN, 0x0206, MK_RBUTTON),
            (Button::Middle, WM_MBUTTONDOWN, 0x0209, MK_MBUTTON),
        ] {
            let click = [PlannedEvent::MouseDown { button }, PlannedEvent::MouseUp { button }];
            let up = (down + 1, 5.0, 0);
            let [once, again] = [(down, 5.0, held), (twice, 5.0, held)];
            let thrice = [&there[..], &click, &click, &click].concat();
            assert_eq!(mouse(&thrice), [once, up, again, up, once, up]);
            let apart = [&there[..], &click, &there, &click].concat();
            assert_eq!(mouse(&apart), [once, up, once, up]);
            // Not every window wants to know.
            assert_eq!([down, twice].map(|msg| for_class(msg, true)), [down, twice]);
            assert_eq!([down, twice].map(|msg| for_class(msg, false)), [down, down]);
        }
    }

    #[test]
    fn a_drag_tells_the_window_where_it_goes() {
        let button = Button::Left;
        let drag = [
            PlannedEvent::MouseMove { x: 5.0, y: 5.0 },
            PlannedEvent::MouseDown { button },
            PlannedEvent::MouseMove { x: 90.0, y: 5.0 },
            PlannedEvent::MouseUp { button },
        ];
        let moved = (WM_MOUSEMOVE, 90.0, MK_LBUTTON);
        assert_eq!(
            mouse(&drag),
            [(WM_LBUTTONDOWN, 5.0, MK_LBUTTON), moved, (WM_LBUTTONUP, 90.0, 0)]
        );
    }

    #[test]
    fn text_is_chars_and_named_keys_are_key_messages() {
        let ev = [
            PlannedEvent::Unicode { text: "é😀".into() },
            PlannedEvent::KeyDown { key: "return" },
            PlannedEvent::KeyUp { key: "return" },
            PlannedEvent::KeyDown { key: ";" },
            PlannedEvent::KeyUp { key: ";" },
        ];
        let m = messages(&ev).unwrap();
        assert_eq!(m.len(), 3 + 2 + 1);
        assert_eq!(
            m[3],
            Msg::Key {
                msg: WM_KEYDOWN,
                vk: 0x0D
            }
        );
        assert_eq!(m[5], Msg::Char { unit: ';' as u16 });
    }

    #[test]
    fn what_a_message_to_a_window_cannot_do_is_refused_in_background() {
        for key in ["control", "volumeup", "nexttrack"] {
            let refused = messages(&[PlannedEvent::KeyDown { key }]).unwrap_err();
            assert_eq!(
                NotDone::of(&refused),
                Some(NotDone::NotInBackground),
                "{key}: {refused}"
            );
        }
    }

    #[test]
    fn wheel_deltas_match_drive_mode() {
        let ev = [
            PlannedEvent::MouseMove { x: 1.0, y: 2.0 },
            PlannedEvent::Scroll { dx: -1, dy: -2 },
        ];
        // Lines, positive up and left: 2 lines down, 1 line right.
        assert_eq!(
            messages(&ev).unwrap(),
            vec![
                Msg::Wheel {
                    msg: WM_MOUSEWHEEL,
                    x: 1.0,
                    y: 2.0,
                    delta: -80
                },
                Msg::Wheel {
                    msg: WM_MOUSEHWHEEL,
                    x: 1.0,
                    y: 2.0,
                    delta: 40
                },
            ]
        );
        // The same numbers drive mode sends through SendInput.
        let drive = keys::records(&ev, [0, 0, 100, 100]).unwrap();
        assert_eq!(
            drive[1],
            keys::Record::Mouse {
                dx: 0,
                dy: 0,
                data: -80,
                flags: keys::MOUSEEVENTF_WHEEL
            }
        );
        assert_eq!(
            drive[2],
            keys::Record::Mouse {
                dx: 0,
                dy: 0,
                data: 40,
                flags: keys::MOUSEEVENTF_HWHEEL
            }
        );
    }

    #[test]
    fn lparams_pack_like_win32() {
        assert_eq!(point_lparam(10, 20), 0x0014_000A);
        assert_eq!(point_lparam(-1, 0), 0x0000_FFFF);
        assert_eq!(key_lparam(WM_KEYDOWN, 0x1C, false), 0x001C_0001);
        assert_eq!(key_lparam(WM_KEYUP, 0x1C, false) as u32, 0xC01C_0001);
    }

    #[test]
    fn unicode_newlines_and_tabs_emit_key_messages() {
        let got = messages(&[PlannedEvent::Unicode {
            text: "a\r\nb\tc".into(),
        }])
        .unwrap();
        let key = |msg, vk| Msg::Key { msg, vk };
        assert_eq!(
            got,
            vec![
                Msg::Char { unit: b'a' as u16 },
                key(WM_KEYDOWN, keys::VK_RETURN),
                key(WM_KEYUP, keys::VK_RETURN),
                Msg::Char { unit: b'b' as u16 },
                key(WM_KEYDOWN, keys::VK_TAB),
                key(WM_KEYUP, keys::VK_TAB),
                Msg::Char { unit: b'c' as u16 },
            ]
        );
    }
}
