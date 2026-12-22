//! Planned events as the records that `SendInput` takes.

use freefall_console::plan::{Button, Held, PlannedEvent};
use freefall_console::safety::EVENT_TAG;

use super::{Typed, Vk, is_extended, layout_vk, typed, virtual_key, wheel_units};

pub const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;

pub const KEYEVENTF_KEYUP: u32 = 0x0002;

pub const KEYEVENTF_UNICODE: u32 = 0x0004;

pub const MOUSEEVENTF_MOVE: u32 = 0x0001;

pub const MOUSEEVENTF_WHEEL: u32 = 0x0800;

pub const MOUSEEVENTF_HWHEEL: u32 = 0x1000;

pub const MOUSEEVENTF_VIRTUALDESK: u32 = 0x4000;

pub const MOUSEEVENTF_ABSOLUTE: u32 = 0x8000;

/// `dwExtraInfo` of every INPUT record the agent sends: the low-level hooks
/// see it and the arbiter ignores the agent's own input.
pub const EXTRA_INFO: usize = EVENT_TAG as usize;

/// One SendInput INPUT record, before it becomes the Win32 struct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Record {
    Mouse { dx: i32, dy: i32, data: i32, flags: u32 },
    Key { vk: u16, scan: u16, flags: u32 },
    Sleep { ms: u64 },
}

/// The virtual desktop: `[x, y, width, height]` in physical pixels.
pub type VirtualScreen = [i32; 4];

/// A global pixel to SendInput's 0..65535 absolute space over the virtual
/// desktop (`origin`, `size` from SM_X/YVIRTUALSCREEN, SM_CX/CYVIRTUALSCREEN),
/// aiming inside the target pixel.
pub fn absolute(point: f64, origin: i32, size: i32) -> Result<i32, String> {
    let pixel = point.floor() as i64 - origin as i64;
    if !(0 < size && size <= 65536 && 0 <= pixel && pixel < size as i64) {
        return Err("pointer outside the addressable Windows desktop".into());
    }
    Ok((((pixel as f64 + 0.5) * 65536.0 / size as f64) - 0.5).ceil() as i32)
}

fn buttons(b: Button) -> (u32, u32) {
    match b {
        Button::Left => (0x0002, 0x0004),
        Button::Right => (0x0008, 0x0010),
        Button::Middle => (0x0020, 0x0040),
    }
}

/// Planned events to SendInput records. Keys that need the target's layout
/// are refused here; the real backend resolves them first.
pub fn records(events: &[PlannedEvent], screen: VirtualScreen) -> Result<Vec<Record>, String> {
    records_with(events, screen, &|_| None)
}

/// [`records`] with a keyboard layout: `layout` answers VkKeyScanExW for a
/// punctuation key on the target's layout (None: no layout, refuse).
pub fn records_with(
    events: &[PlannedEvent],
    screen: VirtualScreen,
    layout: &dyn Fn(char) -> Option<i16>,
) -> Result<Vec<Record>, String> {
    let mut out = Vec::new();
    for e in events {
        match e {
            PlannedEvent::MouseMove { x, y } => out.push(Record::Mouse {
                dx: absolute(*x, screen[0], screen[2])?,
                dy: absolute(*y, screen[1], screen[3])?,
                data: 0,
                flags: MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
            }),
            PlannedEvent::MouseDown { button } => out.push(Record::Mouse {
                dx: 0,
                dy: 0,
                data: 0,
                flags: buttons(*button).0,
            }),
            PlannedEvent::MouseUp { button } => out.push(Record::Mouse {
                dx: 0,
                dy: 0,
                data: 0,
                flags: buttons(*button).1,
            }),
            PlannedEvent::Scroll { dx, dy } => {
                // Lines are positive up or left; positive wheel deltas scroll
                // up or right, so the horizontal sign flips. Checked: a huge
                // or i64::MIN distance is refused, never overflowed.
                let (Some(up), Some(left)) = (wheel_units(*dy), wheel_units(*dx)) else {
                    return Err("scroll distance exceeds the Windows wheel range".into());
                };
                for (flags, data) in [
                    (MOUSEEVENTF_WHEEL, i32::from(up)),
                    (MOUSEEVENTF_HWHEEL, -i32::from(left)),
                ] {
                    if data != 0 {
                        out.push(Record::Mouse {
                            dx: 0,
                            dy: 0,
                            data,
                            flags,
                        });
                    }
                }
            }
            PlannedEvent::KeyDown { key } | PlannedEvent::KeyUp { key } => {
                let vk = match virtual_key(key)? {
                    Vk::Code(vk) => vk,
                    Vk::NeedsLayout(c) => match layout(c) {
                        Some(scan) => layout_vk(c, scan)?,
                        None => return Err(format!("key {c:?} needs the target's keyboard layout")),
                    },
                };
                let mut flags = if is_extended(vk) { KEYEVENTF_EXTENDEDKEY } else { 0 };
                if matches!(e, PlannedEvent::KeyUp { .. }) {
                    flags |= KEYEVENTF_KEYUP;
                }
                out.push(Record::Key { vk, scan: 0, flags });
            }
            PlannedEvent::Unicode { text } => {
                // UTF-16 units straight to the window: the clipboard and the
                // user's layout stay untouched; surrogate pairs included.
                // Line breaks and tabs go as Return and Tab keys (keys::typed).
                for piece in typed(text) {
                    let (vk, scan, flags) = match piece {
                        Typed::Key(vk) => (vk, 0, 0),
                        Typed::Unit(unit) => (0, unit, KEYEVENTF_UNICODE),
                    };
                    out.push(Record::Key { vk, scan, flags });
                    out.push(Record::Key {
                        vk,
                        scan,
                        flags: flags | KEYEVENTF_KEYUP,
                    });
                }
            }
            PlannedEvent::Sleep { ms } => out.push(Record::Sleep { ms: *ms }),
        }
    }
    Ok(out)
}

/// Records that let go of everything in `held`.
pub fn release_records(held: &Held, screen: VirtualScreen, layout: &dyn Fn(char) -> Option<i16>) -> Vec<Record> {
    records_each(&held.release_events(), screen, layout)
}

/// Records a stop lets go with: a held button moves back to where it went
/// down first (`Held::let_go_events`).
pub fn let_go_records(held: &Held, screen: VirtualScreen, layout: &dyn Fn(char) -> Option<i16>) -> Vec<Record> {
    records_each(&held.let_go_events(), screen, layout)
}

fn records_each(events: &[PlannedEvent], screen: VirtualScreen, layout: &dyn Fn(char) -> Option<i16>) -> Vec<Record> {
    events
        .iter()
        .filter_map(|e| records_with(std::slice::from_ref(e), screen, layout).ok())
        .flatten()
        .collect()
}

/// Key-up and button-up records for what a cut-short prefix left down.
pub(super) fn ups_for(prefix: &[Record]) -> Vec<Record> {
    let mut down: Vec<Record> = Vec::new();
    for r in prefix {
        match *r {
            Record::Key { vk, scan, flags } if flags & KEYEVENTF_KEYUP == 0 => {
                down.push(Record::Key { vk, scan, flags })
            }
            Record::Key { vk, scan, .. } => {
                down.retain(|d| !matches!(*d, Record::Key { vk: v, scan: s, .. } if v == vk && s == scan))
            }
            Record::Mouse { flags, .. } => {
                for (dn, up) in [(0x0002, 0x0004), (0x0008, 0x0010), (0x0020, 0x0040)] {
                    if flags & dn != 0 {
                        down.push(Record::Mouse {
                            dx: 0,
                            dy: 0,
                            data: 0,
                            flags: up,
                        });
                    }
                    if flags & up != 0 {
                        down.retain(|d| !matches!(*d, Record::Mouse { flags: f, .. } if f == up));
                    }
                }
            }
            Record::Sleep { .. } => {}
        }
    }
    down.into_iter()
        .rev()
        .map(|r| match r {
            Record::Key { vk, scan, flags } => Record::Key {
                vk,
                scan,
                flags: flags | KEYEVENTF_KEYUP,
            },
            other => other,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{VK_RETURN, VK_TAB, WHEEL_DELTA};

    #[test]
    fn absolute_mapping_hits_the_pixel_and_refuses_outside() {
        assert_eq!(absolute(0.0, 0, 1920).unwrap(), 17);
        assert_eq!(absolute(1919.9, 0, 1920).unwrap(), 65519);
        assert_eq!(absolute(-1920.0, -1920, 3840).unwrap(), 9);
        assert!(absolute(1920.0, 0, 1920).is_err());
        assert!(absolute(-1.0, 0, 1920).is_err());
        assert!(absolute(0.0, 0, 70000).is_err());
    }

    #[test]
    fn records_for_a_click_a_combo_text_and_scroll() {
        let screen = [0, 0, 1920, 1080];
        let ev = |e| vec![e];
        let r = records(&ev(PlannedEvent::MouseMove { x: 960.0, y: 540.0 }), screen).unwrap();
        assert_eq!(
            r,
            vec![Record::Mouse {
                dx: 32785,
                dy: 32798,
                data: 0,
                flags: 0xC001
            }]
        );
        let r = records(
            &[
                PlannedEvent::KeyDown { key: "control" },
                PlannedEvent::KeyUp { key: "right" },
            ],
            screen,
        )
        .unwrap();
        assert_eq!(
            r,
            vec![
                Record::Key {
                    vk: 0xA2,
                    scan: 0,
                    flags: 0
                },
                Record::Key {
                    vk: 0x27,
                    scan: 0,
                    flags: 3
                }
            ]
        );
        let r = records(&ev(PlannedEvent::Unicode { text: "é😀".into() }), screen).unwrap();
        assert_eq!(r.len(), 6, "one BMP unit plus a surrogate pair, down and up each");
        // Lines, positive up and left: 2 lines down, 1 line right.
        let r = records(&ev(PlannedEvent::Scroll { dx: -1, dy: -2 }), screen).unwrap();
        assert_eq!(
            r,
            vec![
                Record::Mouse {
                    dx: 0,
                    dy: 0,
                    data: -80,
                    flags: MOUSEEVENTF_WHEEL
                },
                Record::Mouse {
                    dx: 0,
                    dy: 0,
                    data: 40,
                    flags: MOUSEEVENTF_HWHEEL
                },
            ]
        );
        assert!(records(&ev(PlannedEvent::Scroll { dx: 0, dy: 820 }), screen).is_err());
        for (dx, dy) in [(i64::MAX, 0), (0, i64::MIN), (i64::MIN, i64::MIN), (i64::MAX / 100, 1)] {
            assert!(
                records(&ev(PlannedEvent::Scroll { dx, dy }), screen).is_err(),
                "{dx} {dy}"
            );
        }
        assert_eq!(
            records(&ev(PlannedEvent::Scroll { dx: 0, dy: 819 }), screen)
                .unwrap()
                .len(),
            1
        );
        assert!(records(&ev(PlannedEvent::KeyDown { key: ";" }), screen).is_err());
    }

    #[test]
    fn scroll_commands_scroll_the_pixels_asked_the_way_asked() {
        // `scroll X Y DX DY` is in pixels of the picture, DY > 0 down and
        // DX > 0 right. 40 px are a line and 120 px (the
        // brain's NOTCH_PX) one notch of WHEEL_DELTA; the wheel's positive
        // deltas scroll up and right.
        use crate::background::{Msg, WM_MOUSEHWHEEL, WM_MOUSEWHEEL, messages};
        use freefall_console::plan::{Mapping, plan};
        use freefall_lines::testing::line;

        let map = Mapping {
            region: [0.0, 0.0, 1920.0, 1080.0],
            frame: [1920, 1080],
        };
        let screen = [0, 0, 1920, 1080];
        let planned = |text: &str| plan(&line(text), Some(&map)).unwrap();
        let wheel = |line: &str| -> Vec<(u32, i32)> {
            records(&planned(line), screen)
                .unwrap()
                .into_iter()
                .filter_map(|r| match r {
                    Record::Mouse { data, flags, .. } if flags & (MOUSEEVENTF_WHEEL | MOUSEEVENTF_HWHEEL) != 0 => {
                        Some((flags, data))
                    }
                    _ => None,
                })
                .collect()
        };
        // "scroll down" (360 px, three notches) scrolls down three notches.
        assert_eq!(wheel("scroll 10 10 0 360"), [(MOUSEEVENTF_WHEEL, -360)]);
        assert_eq!(wheel("scroll 10 10 0 -360"), [(MOUSEEVENTF_WHEEL, 360)]);
        assert_eq!(
            wheel("scroll 10 10 0 120"),
            [(MOUSEEVENTF_WHEEL, -(WHEEL_DELTA as i32))]
        );
        // Most of a 1080-line frame is no longer out of range.
        assert_eq!(wheel("scroll 10 10 0 918"), [(MOUSEEVENTF_WHEEL, -920)]);
        // Small distances still move one line, the right way.
        assert_eq!(wheel("scroll 10 10 0 3"), [(MOUSEEVENTF_WHEEL, -40)]);
        assert_eq!(wheel("scroll 10 10 0 -59"), [(MOUSEEVENTF_WHEEL, 40)]);
        // DX > 0 scrolls right: positive horizontal wheel data.
        assert_eq!(wheel("scroll 10 10 120 0"), [(MOUSEEVENTF_HWHEEL, 120)]);
        assert_eq!(wheel("scroll 10 10 -120 0"), [(MOUSEEVENTF_HWHEEL, -120)]);
        assert_eq!(
            wheel("scroll 10 10 80 -120"),
            [(MOUSEEVENTF_WHEEL, 120), (MOUSEEVENTF_HWHEEL, 80)]
        );
        // The largest distance a 16-bit wheel delta carries (819 lines), and past it.
        assert_eq!(wheel("scroll 10 10 0 32760"), [(MOUSEEVENTF_WHEEL, -32_760)]);
        assert!(records(&planned("scroll 10 10 0 32800"), screen).is_err());
        // Background mode posts the same deltas.
        assert_eq!(
            messages(&planned("scroll 10 10 0 360")).unwrap(),
            [Msg::Wheel {
                msg: WM_MOUSEWHEEL,
                x: 10.5,
                y: 10.5,
                delta: -360
            }]
        );
        assert_eq!(
            messages(&planned("scroll 10 10 80 -120")).unwrap(),
            [
                Msg::Wheel {
                    msg: WM_MOUSEWHEEL,
                    x: 10.5,
                    y: 10.5,
                    delta: 120
                },
                Msg::Wheel {
                    msg: WM_MOUSEHWHEEL,
                    x: 10.5,
                    y: 10.5,
                    delta: 80
                },
            ]
        );
        assert!(
            messages(&planned("scroll 10 10 0 32800"))
                .unwrap_err()
                .contains("wheel range")
        );
    }

    #[test]
    fn layout_keys_resolve_without_extra_modifiers() {
        // US layout: ';' is VK_OEM_1 (0xBA) unshifted; ':' needs Shift (0x01BA).
        assert_eq!(layout_vk(';', 0x00BA).unwrap(), 0xBA);
        assert!(layout_vk(':', 0x01BA).is_err());
        assert!(layout_vk('@', 0x0632).is_err(), "AltGr (ctrl+alt) refused");
        assert!(layout_vk('§', -1).is_err());
        let screen = [0, 0, 1920, 1080];
        let us = |c: char| Some(if c == ';' { 0x00BA } else { 0x01BA });
        let r = records_with(&[PlannedEvent::KeyDown { key: ";" }], screen, &us).unwrap();
        assert_eq!(
            r,
            vec![Record::Key {
                vk: 0xBA,
                scan: 0,
                flags: 0
            }]
        );
        assert!(records_with(&[PlannedEvent::KeyDown { key: ":" }], screen, &us).is_err());
    }

    #[test]
    fn unicode_newlines_and_tabs_emit_virtual_keys() {
        let got = records(
            &[PlannedEvent::Unicode {
                text: "a\r\nb\tc".into(),
            }],
            [0, 0, 1920, 1080],
        )
        .unwrap();
        let key = |vk, flags| Record::Key { vk, scan: 0, flags };
        let unit = |c: u8, flags| Record::Key {
            vk: 0,
            scan: c as u16,
            flags: KEYEVENTF_UNICODE | flags,
        };
        assert_eq!(
            got,
            vec![
                unit(b'a', 0),
                unit(b'a', KEYEVENTF_KEYUP),
                key(VK_RETURN, 0),
                key(VK_RETURN, KEYEVENTF_KEYUP),
                unit(b'b', 0),
                unit(b'b', KEYEVENTF_KEYUP),
                key(VK_TAB, 0),
                key(VK_TAB, KEYEVENTF_KEYUP),
                unit(b'c', 0),
                unit(b'c', KEYEVENTF_KEYUP),
            ]
        );
    }
}
