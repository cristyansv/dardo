//! Drive mode: sends the events of a line and knows what they leave down.

use freefall_console::plan::{Held, PlannedEvent};

use super::records::{Record, VirtualScreen, records_with, release_records, ups_for};
use super::typing::pace_typing;

/// Drive mode, pure. Plans every event's records first (an unknown key
/// refuses the whole batch before anything is sent), then sends them in
/// SendInput batches split at sleeps. `send` returns how many records
/// Windows accepted. `held` follows each event whose records all went out.
/// When Windows cuts a batch short (UIPI, a secure desktop), it lets go of
/// everything the agent holds, including a key left down in the middle of
/// an event (a Unicode character), and returns an error. Typed text goes one
/// character per call (`pace_typing`). Each pause between typed
/// characters goes through `pause`, which sleeps and then checks that typing
/// may go on (`TypingWatch`); when it says no, everything held is let go and
/// the error is returned, so a stop lands within one pause.
pub fn drive(
    events: &[PlannedEvent],
    screen: VirtualScreen,
    layout: &dyn Fn(char) -> Option<i16>,
    held: &mut Held,
    send: &mut dyn FnMut(&[Record]) -> usize,
    sleep: &mut dyn FnMut(u64),
    pause: &mut dyn FnMut(u64, &Held) -> Result<(), String>,
) -> Result<(), String> {
    let (paced, gaps) = pace_typing(events);
    let events = &paced[..];
    let per_event: Vec<Vec<Record>> = events
        .iter()
        .map(|e| records_with(std::slice::from_ref(e), screen, layout))
        .collect::<Result<_, _>>()?;
    let mut i = 0;
    while i < events.len() {
        if let PlannedEvent::Sleep { ms } = events[i] {
            if !gaps[i] {
                sleep(ms);
            } else if let Err(e) = pause(ms, held) {
                let release = release_records(held, screen, layout);
                held.clear();
                if !release.is_empty() {
                    send(&release);
                }
                return Err(e);
            }
            i += 1;
            continue;
        }
        let end = (i..events.len())
            .find(|&k| matches!(events[k], PlannedEvent::Sleep { .. }))
            .unwrap_or(events.len());
        let batch: Vec<Record> = per_event[i..end].iter().flatten().cloned().collect();
        let sent = if batch.is_empty() {
            0
        } else {
            send(&batch).min(batch.len())
        };
        let mut left = sent;
        let mut dangling = Vec::new();
        for k in i..end {
            let n = per_event[k].len();
            if left >= n {
                held.apply(&events[k]);
                left -= n;
            } else {
                dangling = ups_for(&per_event[k][..left]);
                break;
            }
        }
        if sent < batch.len() {
            let mut release = dangling;
            release.extend(release_records(held, screen, layout));
            held.clear();
            if !release.is_empty() {
                send(&release);
            }
            return Err("input: SendInput was blocked part way (UIPI or a secure desktop); held keys released".into());
        }
        i = end;
    }
    Ok(())
}

/// The keyboard layout the keys still held went down with. They go up with
/// it too: by then another window, with another layout, may be in front,
/// where a punctuation key (`hold ;`) maps to another key or to none, so the
/// held key would stay down. `L` is the platform's layout handle.
#[derive(Debug, Default)]
pub struct HeldLayout<L>(Option<L>);

impl<L: Copy> HeldLayout<L> {
    /// The layout for a batch: the held keys' while any are held, else `front`.
    pub fn for_batch(&self, front: L) -> L {
        self.0.unwrap_or(front)
    }

    /// After a batch sent with `used`: kept while keys stay held, forgotten
    /// once none do.
    pub fn after_batch(&mut self, held: &Held, used: L) {
        self.0 = (!held.is_empty()).then_some(used);
    }

    /// The layout to let every held key go with; forgotten afterwards.
    pub fn for_release(&mut self, front: L) -> L {
        self.0.take().unwrap_or(front)
    }
}

#[cfg(test)]
mod tests {
    use freefall_console::plan::Button;
    use freefall_lines::MAX_TYPED;

    use super::*;
    use crate::keys::VK_RETURN;
    use crate::keys::records::{KEYEVENTF_KEYUP, KEYEVENTF_UNICODE};
    use crate::keys::typing::{TYPE_GAP_MS, TypingWatch};

    const SCREEN: VirtualScreen = [0, 0, 1920, 1080];

    fn no_layout(_: char) -> Option<i16> {
        None
    }

    #[test]
    fn a_held_punctuation_key_goes_up_as_it_went_down_only_with_the_same_layout() {
        // Another window's layout has ';' elsewhere (here on 'Z', as Dvorak
        // does) or behind Shift, where it is dropped, so the layout a key went
        // down with must be kept.
        let us = |c: char| (c == ';').then_some(0x00BA);
        let other = |c: char| (c == ';').then_some(0x005A);
        let shifted = |c: char| (c == ';').then_some(0x01BC);
        let mut held = Held::default();
        let mut down = Vec::new();
        drive(
            &[PlannedEvent::KeyDown { key: ";" }],
            SCREEN,
            &us,
            &mut held,
            &mut |b| {
                down.extend_from_slice(b);
                b.len()
            },
            &mut |_| {},
            &mut |_, _| Ok(()),
        )
        .unwrap();
        let vk = |r: &[Record]| match r {
            [Record::Key { vk, .. }] => Some(*vk),
            _ => None,
        };
        assert_eq!(vk(&down), Some(0xBA));
        assert_eq!(vk(&release_records(&held, SCREEN, &us)), Some(0xBA));
        assert_eq!(
            vk(&release_records(&held, SCREEN, &other)),
            Some(0x5A),
            "another key goes up"
        );
        assert!(release_records(&held, SCREEN, &shifted).is_empty(), "no key goes up");
    }

    /// Layout handles 1 (US: ';' is 0xBA) and 2 (';' is Z's key).
    fn layout_of(id: u8) -> impl Fn(char) -> Option<i16> {
        move |c| (c == ';').then_some(if id == 1 { 0x00BA } else { 0x005A })
    }

    /// One drive batch the way win/input.rs sends it, with `front` in front.
    fn batch(events: &[PlannedEvent], front: u8, held: &mut Held, pin: &mut HeldLayout<u8>) -> Vec<Record> {
        let layout = pin.for_batch(front);
        let mut sent = Vec::new();
        drive(
            events,
            SCREEN,
            &layout_of(layout),
            held,
            &mut |b| {
                sent.extend_from_slice(b);
                b.len()
            },
            &mut |_| {},
            &mut |_, _| Ok(()),
        )
        .unwrap();
        pin.after_batch(held, layout);
        sent
    }

    #[test]
    fn held_keys_go_up_with_the_layout_they_went_down_with() {
        let vk = |r: &[Record]| match r {
            [Record::Key { vk, .. }] => Some(*vk),
            _ => None,
        };
        let (mut held, mut pin) = (Held::default(), HeldLayout::default());
        let down = batch(&[PlannedEvent::KeyDown { key: ";" }], 1, &mut held, &mut pin);
        assert_eq!(vk(&down), Some(0xBA));
        // Another window, with layout 2, is now in front.
        let up = batch(&[PlannedEvent::KeyUp { key: ";" }], 2, &mut held, &mut pin);
        assert_eq!(vk(&up), Some(0xBA), "the key that went down goes up");
        assert!(held.is_empty());
        // Nothing held: the front window's layout again.
        let press = batch(&[PlannedEvent::KeyDown { key: ";" }], 2, &mut held, &mut pin);
        assert_eq!(vk(&press), Some(0x5A));

        // release all / Esc twice / a takeover: the same rule.
        let layout = pin.for_release(1);
        assert_eq!(vk(&release_records(&held, SCREEN, &layout_of(layout))), Some(0x5A));
        held.clear();
        assert_eq!(pin.for_batch(1), 1, "forgotten after the release");
    }

    #[test]
    fn drive_tracks_holds_and_sleeps_between_batches() {
        let mut held = Held::default();
        let mut sent: Vec<Vec<Record>> = Vec::new();
        let mut slept = Vec::new();
        let events = [
            PlannedEvent::KeyDown { key: "control" },
            PlannedEvent::Sleep { ms: 5 },
            PlannedEvent::MouseMove { x: 10.0, y: 10.0 },
            PlannedEvent::MouseDown { button: Button::Left },
        ];
        drive(
            &events,
            SCREEN,
            &no_layout,
            &mut held,
            &mut |b| {
                sent.push(b.to_vec());
                b.len()
            },
            &mut |ms| slept.push(ms),
            &mut |_, _| panic!("no typed text, so no typing pause"),
        )
        .unwrap();
        assert_eq!(sent.len(), 2, "split at the sleep");
        assert_eq!(slept, vec![5]);
        assert_eq!(held.names(), ["control", "mouse_left"]);
        // Release: button up, then ctrl up.
        let release = release_records(&held, SCREEN, &no_layout);
        assert_eq!(
            release,
            vec![
                Record::Mouse {
                    dx: 0,
                    dy: 0,
                    data: 0,
                    flags: 0x0004
                },
                Record::Key {
                    vk: 0xA2,
                    scan: 0,
                    flags: KEYEVENTF_KEYUP
                },
            ]
        );
    }

    #[test]
    fn drive_types_one_character_per_sendinput_call() {
        let mut held = Held::default();
        let mut sent: Vec<Vec<Record>> = Vec::new();
        let mut paused = Vec::new();
        drive(
            &[PlannedEvent::Unicode {
                text: "hi😀\r\n".into(),
            }],
            SCREEN,
            &no_layout,
            &mut held,
            &mut |b| {
                sent.push(b.to_vec());
                b.len()
            },
            &mut |_| panic!("typing pauses go through pause"),
            &mut |ms, _| {
                paused.push(ms);
                Ok(())
            },
        )
        .unwrap();
        let sizes: Vec<usize> = sent.iter().map(Vec::len).collect();
        assert_eq!(sizes, vec![2, 2, 4, 2], "h, i, the surrogate pair, one Return");
        assert_eq!(paused, vec![TYPE_GAP_MS; 3]);
        assert_eq!(
            sent[3],
            vec![
                Record::Key {
                    vk: VK_RETURN,
                    scan: 0,
                    flags: 0
                },
                Record::Key {
                    vk: VK_RETURN,
                    scan: 0,
                    flags: KEYEVENTF_KEYUP
                },
            ]
        );
        assert!(held.is_empty());
    }

    #[test]
    fn a_stop_mid_line_ends_typing_within_one_pause_and_releases_held_keys() {
        // Esc twice, a takeover or the brain's stop must not wait for the
        // whole line.
        let mut held = Held::default();
        let mut sent: Vec<Vec<Record>> = Vec::new();
        let stop = std::cell::Cell::new(false);
        let mut pauses = 0;
        let r = drive(
            &[
                PlannedEvent::KeyDown { key: "shift" },
                PlannedEvent::Unicode { text: "abcdef".into() },
            ],
            SCREEN,
            &no_layout,
            &mut held,
            &mut |b| {
                sent.push(b.to_vec());
                if sent.len() == 2 {
                    stop.set(true); // the user presses Esc while 'b' goes out
                }
                b.len()
            },
            &mut |_| {},
            &mut |_, h| {
                pauses += 1;
                assert_eq!(h.names(), ["shift"], "the pause sees what the agent holds");
                if stop.get() {
                    Err("interrupted: user input while typing".into())
                } else {
                    Ok(())
                }
            },
        );
        assert_eq!(r.unwrap_err(), "interrupted: user input while typing");
        assert_eq!(pauses, 2, "stopped at the first pause after the stop");
        assert_eq!(
            sent.len(),
            3,
            "shift + a, then b, then the release; c to f never go out"
        );
        assert_eq!(
            sent[2],
            vec![Record::Key {
                vk: 0xA0,
                scan: 0,
                flags: KEYEVENTF_KEYUP
            }],
            "shift is let go"
        );
        assert!(held.is_empty());
    }

    #[test]
    fn a_target_change_mid_line_stops_typing_in_drive() {
        use std::cell::Cell;
        let front = Cell::new(1isize);
        let (user_input, modifiers) = (|| 0u64, |_: &Held| Ok(()));
        let front_now = || front.get();
        let on_target = |w: isize| w == 1;
        let mut watch = TypingWatch::new(&user_input, &modifiers, &front_now, &on_target);
        let mut held = Held::default();
        let mut typed = 0;
        let r = drive(
            &[PlannedEvent::Unicode { text: "hello".into() }],
            SCREEN,
            &no_layout,
            &mut held,
            &mut |b| {
                typed += 1;
                if typed == 3 {
                    front.set(2); // another app comes to the front after 'l'
                }
                b.len()
            },
            &mut |_| {},
            &mut |_, h| watch.check(h),
        );
        assert!(r.unwrap_err().starts_with("off_target_window"));
        assert_eq!(typed, 3, "h, e, l; the rest never goes to the other app");
    }

    #[test]
    fn long_lines_keep_the_measured_typing_pause() {
        let pause_list = |text: String| -> Vec<u64> {
            let (paced, gaps) = pace_typing(&[PlannedEvent::Unicode { text }]);
            paced
                .iter()
                .zip(gaps)
                .filter_map(|(e, g)| match e {
                    PlannedEvent::Sleep { ms } if g => Some(*ms),
                    _ => None,
                })
                .collect()
        };
        assert!(pause_list(String::new()).is_empty());
        assert!(pause_list("a".into()).is_empty());
        for n in [2, 100, 801, 802, 1000, 1500, MAX_TYPED] {
            let pauses = pause_list("a".repeat(n));
            assert_eq!(pauses.len(), n - 1, "{n} characters");
            assert!(
                pauses.iter().all(|&ms| ms == TYPE_GAP_MS),
                "{n} characters must keep TYPE_GAP_MS"
            );
        }
        // CRLF collapses to one Return, so 1,000 CRLF pairs have 999 pauses.
        let crlf_pauses = pause_list("\r\n".repeat(1000));
        assert_eq!(crlf_pauses.len(), 999);
        assert!(crlf_pauses.iter().all(|&ms| ms == TYPE_GAP_MS));
        // The longest line the brain sends Windows Drive (1,000 characters)
        // pauses at most half of the brain's 30 s wait for the command.
        let max_pauses_ms: u64 = pause_list("a".repeat(1_000)).into_iter().sum();
        assert_eq!(max_pauses_ms, 999 * TYPE_GAP_MS);
        assert!(max_pauses_ms <= 15_000);
        // A stop mid-line still cuts a MAX_TYPED line at the next pause.
        let mut held = Held::default();
        let sent = std::cell::Cell::new(0usize);
        let err = drive(
            &[PlannedEvent::Unicode {
                text: "a".repeat(MAX_TYPED),
            }],
            SCREEN,
            &no_layout,
            &mut held,
            &mut |b| {
                sent.set(sent.get() + 1);
                b.len()
            },
            &mut |_| panic!("typing pauses go through pause"),
            &mut |ms, _| {
                assert_eq!(ms, TYPE_GAP_MS);
                if sent.get() == 5 {
                    Err("interrupted: user input while typing".into())
                } else {
                    Ok(())
                }
            },
        )
        .unwrap_err();
        assert_eq!(err, "interrupted: user input while typing");
        assert_eq!(sent.get(), 5);
    }

    #[test]
    fn a_cut_short_batch_releases_everything_held_and_the_half_typed_key() {
        let mut held = Held::default();
        held.apply(&PlannedEvent::KeyDown { key: "shift" }); // from an earlier post
        let events = [
            PlannedEvent::KeyDown { key: "control" },
            PlannedEvent::Unicode { text: "ab".into() },
        ];
        let mut sent: Vec<Vec<Record>> = Vec::new();
        // Windows takes ctrl down and 'a' down, then blocks (3 of 5 records).
        let mut first = true;
        let r = drive(
            &events,
            SCREEN,
            &no_layout,
            &mut held,
            &mut |b| {
                sent.push(b.to_vec());
                if std::mem::take(&mut first) { 2 } else { b.len() }
            },
            &mut |_| {},
            &mut |_, _| Ok(()),
        );
        assert!(r.unwrap_err().contains("released"));
        assert!(held.is_empty());
        let release = &sent[1];
        assert_eq!(
            release,
            &vec![
                Record::Key {
                    vk: 0,
                    scan: 'a' as u16,
                    flags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
                },
                Record::Key {
                    vk: 0xA2,
                    scan: 0,
                    flags: KEYEVENTF_KEYUP
                },
                Record::Key {
                    vk: 0xA0,
                    scan: 0,
                    flags: KEYEVENTF_KEYUP
                },
            ],
            "the half-typed 'a', then ctrl and shift in reverse order"
        );
        // A batch with an unknown key is refused before anything is sent.
        let mut calls = 0;
        assert!(
            drive(
                &[PlannedEvent::KeyDown { key: "hyper" }],
                SCREEN,
                &no_layout,
                &mut held,
                &mut |_| {
                    calls += 1;
                    0
                },
                &mut |_| {},
                &mut |_, _| Ok(())
            )
            .is_err()
        );
        assert_eq!(calls, 0);
    }
}
