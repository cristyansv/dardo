//! A line as the events an input backend posts, and what they leave held.

use freefall_lines::Command;
use serde_json::Value;

/// Where the pixels of one picture are on the screens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mapping {
    /// The area it shows, `[x, y, w, h]` in global points.
    pub region: [f64; 4],
    /// Its width and height in pixels.
    pub frame: [u32; 2],
}

impl Mapping {
    /// The middle of a pixel.
    pub fn to_global(&self, (px, py): (i64, i64)) -> (f64, f64) {
        let [x, y, w, h] = self.region;
        let [across, down] = self.frame.map(f64::from);
        (x + (px as f64 + 0.5) * w / across, y + (py as f64 + 0.5) * h / down)
    }

    /// `[x, y, w, h]` in global points as pixels of the picture.
    pub fn to_picture(&self, rect: [f64; 4]) -> [i64; 4] {
        let [left, top, w, h] = self.region;
        let (across, down) = (f64::from(self.frame[0]) / w, f64::from(self.frame[1]) / h);
        let [x, y, w, h] = rect;
        [(x - left) * across, (y - top) * down, w * across, h * down].map(|side| side.round() as i64)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

impl Button {
    fn of(line: &Command) -> Button {
        match line.args.get("button").and_then(Value::as_str) {
            Some("right") => Button::Right,
            Some("middle") => Button::Middle,
            _ => Button::Left,
        }
    }

    /// As the brain is told of it when it is held or let go of.
    fn name(self) -> &'static str {
        match self {
            Button::Left => "mouse_left",
            Button::Right => "mouse_right",
            Button::Middle => "mouse_middle",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PlannedEvent {
    MouseMove {
        x: f64,
        y: f64,
    },
    MouseDown {
        button: Button,
    },
    MouseUp {
        button: Button,
    },
    /// In lines of a wheel, positive up and left.
    Scroll {
        dx: i64,
        dy: i64,
    },
    /// By the names of [`freefall_lines::keys`].
    KeyDown {
        key: String,
    },
    KeyUp {
        key: String,
    },
    /// Characters, whatever the keys that type them.
    Unicode {
        text: String,
    },
    /// Nothing, for that long.
    Sleep {
        ms: u64,
    },
}

/// Pixels of a picture to a line of a wheel.
const LINE_PX: f64 = 40.0;
/// Lines to a notch of a wheel: the brain counts 120 pixels to one, and
/// Windows and the toolkits of X11 scroll three lines.
pub const LINES_PER_NOTCH: i64 = 3;

/// At least one line for any distance. A positive distance goes down or
/// right, positive lines go up or left.
fn wheel(pixels: i64) -> i64 {
    match (pixels as f64 / LINE_PX).round_ties_even() as i64 {
        0 => -pixels.signum(),
        lines => -lines,
    }
}

/// The events of a line that uses the mouse or the keyboard. `picture`: the
/// one its places are of. Nothing for any other line.
pub fn plan(line: &Command, picture: Option<&Mapping>) -> Result<Vec<PlannedEvent>, &'static str> {
    use PlannedEvent::*;
    let go = |place: Option<(i64, i64)>| {
        let (Some(place), Some(picture)) = (place, picture) else {
            return Err("no_frame_mapping");
        };
        let (x, y) = picture.to_global(place);
        Ok(MouseMove { x, y })
    };
    let click = |button, times| -> Result<Vec<PlannedEvent>, &'static str> {
        let presses = (0..times).flat_map(|_| [MouseDown { button }, MouseUp { button }]);
        Ok(std::iter::once(go(line.point())?).chain(presses).collect())
    };
    Ok(match line.verb.as_str() {
        "move" => vec![go(line.point())?],
        "click" => click(Button::of(line), line.int("count"))?,
        "double" => click(Button::Left, 2)?,
        "drag" => vec![
            go(line.point())?,
            MouseDown { button: Button::Left },
            go(line.end_point())?,
            MouseUp { button: Button::Left },
        ],
        "scroll" => vec![
            go(line.point())?,
            Scroll {
                dx: wheel(line.int("dx")),
                dy: wheel(line.int("dy")),
            },
        ],
        "type" => vec![Unicode {
            text: line.text().into(),
        }],
        "press" => {
            let keys: Vec<String> = line.keys().map(String::from).collect();
            let up: Vec<_> = keys.iter().rev().map(|key| KeyUp { key: key.clone() }).collect();
            keys.into_iter().map(|key| KeyDown { key }).chain(up).collect()
        }
        "hold" if line.holds_mouse() => vec![MouseDown {
            button: Button::of(line),
        }],
        "hold" => vec![KeyDown { key: line.key().into() }],
        "release" if line.key() == "mouse" => vec![MouseUp {
            button: Button::of(line),
        }],
        "release" => vec![KeyUp { key: line.key().into() }],
        _ => vec![],
    })
}

/// What is down after the events that went out: keys pressed and not let go
/// of, and buttons of the mouse. A backend keeps one, leaves these out when
/// it asks whether the user holds a key, and lets go of them all when the
/// session says so.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Held {
    /// In the order they went down.
    keys: Vec<String>,
    buttons: Vec<Button>,
    /// Where the last event left the pointer.
    pointer: Option<(f64, f64)>,
    /// Where the first of the buttons went down.
    pressed_at: Option<(f64, f64)>,
}

impl Held {
    /// One event went out whole.
    pub fn apply(&mut self, event: &PlannedEvent) {
        match event {
            PlannedEvent::KeyDown { key } if !self.keys.contains(key) => self.keys.push(key.clone()),
            PlannedEvent::KeyUp { key } => self.keys.retain(|held| held != key),
            PlannedEvent::MouseMove { x, y } => self.pointer = Some((*x, *y)),
            PlannedEvent::MouseDown { button } if !self.buttons.contains(button) => {
                if self.buttons.is_empty() {
                    self.pressed_at = self.pointer;
                }
                self.buttons.push(*button);
            }
            PlannedEvent::MouseUp { button } => {
                self.buttons.retain(|held| held != button);
                if self.buttons.is_empty() {
                    self.pressed_at = None;
                }
            }
            _ => {}
        }
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.buttons.is_empty()
    }

    pub fn keys(&self) -> &[String] {
        &self.keys
    }

    /// As the brain is told of it.
    pub fn names(&self) -> Vec<String> {
        let buttons = self.buttons.iter().map(|button| button.name().into());
        self.keys.iter().cloned().chain(buttons).collect()
    }

    /// Let go of everything where the pointer is: the end of a drag.
    pub fn release_events(&self) -> Vec<PlannedEvent> {
        let buttons = self
            .buttons
            .iter()
            .map(|button| PlannedEvent::MouseUp { button: *button });
        let keys = self
            .keys
            .iter()
            .rev()
            .map(|key| PlannedEvent::KeyUp { key: key.clone() });
        buttons.chain(keys).collect()
    }

    /// Let go of everything because of a stop: a button first goes back to
    /// where it went down, since what is under it when it goes up takes it
    /// for a click or a drop.
    pub fn let_go_events(&self) -> Vec<PlannedEvent> {
        let back = self.pressed_at.map(|(x, y)| PlannedEvent::MouseMove { x, y });
        back.into_iter().chain(self.release_events()).collect()
    }

    pub fn clear(&mut self) {
        self.keys.clear();
        self.buttons.clear();
        self.pressed_at = None;
    }
}

#[cfg(test)]
mod tests {
    use std::slice;

    use PlannedEvent::*;

    #[test]
    fn an_area_of_the_screen_is_found_in_a_smaller_picture() {
        let picture = Mapping {
            region: [100.0, 100.0, 2560.0, 1600.0],
            frame: [1280, 800],
        };
        assert_eq!(picture.to_picture([300.0, 200.0, 100.0, 40.0]), [100, 50, 50, 20]);
        assert_eq!(picture.to_picture([90.0, 100.0, 10.0, 3.0]), [-5, 0, 5, 2]);
        // Its middle is where a click on it goes.
        assert_eq!(picture.to_global((125, 60)), (351.0, 221.0));
    }

    use super::*;
    use crate::testing::command;

    /// A display at two pixels to a point, to the right of another.
    const PICTURE: Mapping = Mapping {
        region: [100.0, 50.0, 640.0, 400.0],
        frame: [1280, 800],
    };

    fn planned(line: &str) -> Vec<PlannedEvent> {
        plan(&command(line), Some(&PICTURE)).unwrap()
    }

    fn after(lines: &[&str]) -> Held {
        let mut held = Held::default();
        lines
            .iter()
            .flat_map(|line| planned(line))
            .for_each(|event| held.apply(&event));
        held
    }

    fn at((x, y): (f64, f64)) -> PlannedEvent {
        MouseMove { x, y }
    }

    fn down(key: &str) -> PlannedEvent {
        KeyDown { key: key.into() }
    }

    fn up(key: &str) -> PlannedEvent {
        KeyUp { key: key.into() }
    }

    #[test]
    fn a_pixel_is_its_middle_on_the_screen() {
        assert_eq!(PICTURE.to_global((0, 0)), (100.25, 50.25));
        assert_eq!(PICTURE.to_global((1279, 799)), (739.75, 449.75));
    }

    #[test]
    fn a_line_becomes_what_a_hand_does() {
        let left = || [MouseDown { button: Button::Left }, MouseUp { button: Button::Left }];
        let place = || at((420.25, 230.25));
        assert_eq!(planned("click 640 360"), [vec![place()], left().into()].concat());
        for twice in ["double 640 360", "click 640 360 left x2"] {
            assert_eq!(planned(twice), [vec![place()], left().into(), left().into()].concat());
        }
        let right = |down| match down {
            true => MouseDown { button: Button::Right },
            false => MouseUp { button: Button::Right },
        };
        assert_eq!(planned("click 640 360 right"), [place(), right(true), right(false)]);
        assert_eq!(planned("hold mouse right"), [right(true)]);
        assert_eq!(planned("release mouse right"), [right(false)]);
        let [press, release] = left();
        assert_eq!(
            planned("drag 0 0 640 360"),
            [at((100.25, 50.25)), press, place(), release]
        );
        assert_eq!(
            planned("press cmd+shift+t"),
            [down("cmd"), down("shift"), down("t"), up("t"), up("shift"), up("cmd")]
        );
        assert_eq!(planned(r#"type "a b""#), [Unicode { text: "a b".into() }]);
        assert!(planned("wait 10").is_empty());
    }

    #[test]
    fn only_a_place_needs_its_picture() {
        assert_eq!(plan(&command("click 1 1"), None), Err("no_frame_mapping"));
        assert_eq!(plan(&command("press a"), None), Ok(vec![down("a"), up("a")]));
    }

    #[test]
    fn pixels_become_lines_of_a_wheel() {
        for (dx, dy, across, along) in [
            (0, 360, 0, -9),
            // Any distance is a line, and half a line goes to the even one.
            (120, -5, -3, 1),
            (-1, 0, 1, 0),
            (59, -60, -1, 2),
            (100, -100, -2, 2),
        ] {
            let scroll = Scroll { dx: across, dy: along };
            assert_eq!(planned(&format!("scroll 0 0 {dx} {dy}")), [at((100.25, 50.25)), scroll]);
        }
        assert!(wheel(i64::MIN) > 0 && wheel(i64::MAX) < 0);
    }

    #[test]
    fn a_stop_lets_go_where_the_button_went_down() {
        let mut held = after(&["move 10 72", "hold mouse", "move 70 74"]);
        let release = MouseUp { button: Button::Left };
        assert_eq!(held.let_go_events(), [at(PICTURE.to_global((10, 72))), release.clone()]);
        assert_eq!(held.release_events(), slice::from_ref(&release));
        held.apply(&release);
        assert!(held.is_empty() && held.let_go_events().is_empty());
    }

    #[test]
    fn what_is_held_goes_up_in_the_reverse_order() {
        let mut held = after(&[
            "hold control",
            "hold shift",
            "press a",
            "hold mouse",
            "hold mouse right",
            "release mouse right",
        ]);
        assert_eq!(held.names(), ["control", "shift", "mouse_left"]);
        let release = MouseUp { button: Button::Left };
        assert_eq!(held.release_events(), [release, up("shift"), up("control")]);
        held.apply(&up("control"));
        assert_eq!(held.keys(), ["shift"]);
        held.clear();
        assert!(held.is_empty() && held.release_events().is_empty());
    }
}
