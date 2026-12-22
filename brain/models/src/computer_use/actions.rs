//! What a Gemini computer-use model asks for, as command lines. Its points
//! are on a grid from 0 to 999 over the screenshot; the lines have pixels.

use freefall_lines::{MAX_TYPED, MAX_WAIT_MS, MIN_SCROLLED, keys, quote};
use freefall_text::text::{round, squash};
use serde_json::Value;

const GRID: f64 = 1000.0;
/// Where a scroll without a point goes.
const MIDDLE: f64 = 500.0;
const SCROLL: f64 = 300.0;

/// Names Gemini takes from X11, Playwright and the web, as ours.
const KEYS: [(&str, &str); 33] = [
    // Theirs deletes forward; ours is the Mac's Delete, which is Backspace.
    ("delete", "forwarddelete"),
    ("control_l", "control"),
    ("control_r", "rightcontrol"),
    ("ctrl_l", "control"),
    ("ctrl_r", "rightcontrol"),
    ("shift_l", "shift"),
    ("shift_r", "rightshift"),
    ("alt_l", "option"),
    ("alt_r", "rightoption"),
    ("option_l", "option"),
    ("option_r", "rightoption"),
    ("super_l", "cmd"),
    ("super_r", "rightcmd"),
    ("meta_l", "cmd"),
    ("meta_r", "rightcmd"),
    ("command_l", "cmd"),
    ("command_r", "rightcmd"),
    ("caps_lock", "capslock"),
    ("arrow_left", "left"),
    ("arrow_right", "right"),
    ("arrow_up", "up"),
    ("arrow_down", "down"),
    ("kp_enter", "return"),
    ("linefeed", "return"),
    ("prior", "pageup"),
    ("next", "pagedown"),
    ("bracketleft", "["),
    ("bracketright", "]"),
    ("apostrophe", "'"),
    ("grave", "`"),
    ("audio_raise_volume", "volumeup"),
    ("audio_lower_volume", "volumedown"),
    ("audio_mute", "mute"),
];

/// Never empty: an action that cannot be done is said.
pub fn lines(action: &str, args: &Value, screen: (u32, u32)) -> Vec<String> {
    let action = action.trim().to_lowercase();
    if let Some(line) = held_back(&action, args) {
        return vec![line];
    }
    Action { args, screen }.lines(&action).unwrap_or_else(|why| {
        let intent = args["intent"]
            .as_str()
            .map(str::trim)
            .filter(|i| !i.is_empty())
            .map(|i| format!("intent: {i}"));
        let what = format!(
            "Unsupported Gemini action {}",
            if action.is_empty() { "unknown" } else { &action }
        );
        let said = [Some(what), Some(why).filter(|w| !w.is_empty()), intent];
        vec![say(&said.into_iter().flatten().collect::<Vec<_>>().join("; "))]
    })
}

pub fn say(text: &str) -> String {
    let text = squash(text);
    format!("say {}", quote(if text.is_empty() { "action noted" } else { &text }))
}

/// An action Google's own safety check stopped, or wants a person to confirm.
fn held_back(action: &str, args: &Value) -> Option<String> {
    let decision = &args["safety_decision"];
    let what = match decision["decision"].as_str()?.trim().to_lowercase().as_str() {
        "blocked" => "Blocked action",
        "require_confirmation" => "Confirmation required for",
        _ => return None,
    };
    let why = decision["explanation"]
        .as_str()
        .map(str::trim)
        .filter(|w| !w.is_empty());
    Some(say(&format!(
        "{what} {action}{}",
        why.map(|w| format!(": {w}")).unwrap_or_default()
    )))
}

struct Action<'a> {
    args: &'a Value,
    /// The size of the screenshot.
    screen: (u32, u32),
}

impl Action<'_> {
    /// The error says why there is no line for it.
    fn lines(&self, action: &str) -> Result<Vec<String>, String> {
        let line = match action {
            "click" | "click_at" => format!("click {}", self.point()?),
            "double_click" => format!("double {}", self.point()?),
            "triple_click" => format!("click {} left x3", self.point()?),
            "right_click" => format!("click {} right", self.point()?),
            "middle_click" => format!("click {} middle", self.point()?),
            "move" | "hover_at" => format!("move {}", self.point()?),
            "drag_and_drop" => self.drag()?,
            "scroll" | "scroll_at" | "scroll_document" => self.scroll()?,
            "type" | "type_text_at" => return self.typing(),
            "press_key" => format!("press {}", self.key()?),
            "hotkey" | "key_combination" => format!("press {}", self.combination()?),
            "key_down" => format!("hold {}", self.key()?),
            "key_up" => format!("release {}", self.key()?),
            "wait" => self.wait(self.args.get("seconds").unwrap_or(&1.into()))?,
            "wait_5_seconds" => "wait 5000".into(),
            "mouse_down" => return self.mouse(&format!("hold mouse {}", self.button())),
            "mouse_up" => return self.mouse("release mouse"),
            "long_press" => {
                let at = self.point().map(|at| format!("at ({})", at.replace(' ', ", ")));
                return Err(at.unwrap_or_default());
            }
            "navigate" => return Err(self.detail("url")),
            "open_app" => return Err(self.detail("app_name")),
            _ => return Err(String::new()),
        };
        Ok(vec![line])
    }

    fn detail(&self, name: &str) -> String {
        self.args[name]
            .as_str()
            .map(|v| format!("{name}={v}"))
            .unwrap_or_default()
    }

    fn has(&self, name: &str) -> bool {
        self.args.get(name).is_some()
    }

    fn point(&self) -> Result<String, String> {
        self.point_at("x", "y").ok_or_else(|| "missing or invalid x/y".into())
    }

    fn point_at(&self, x: &str, y: &str) -> Option<String> {
        Some(format!(
            "{} {}",
            to_pixel(&self.args[x], self.screen.0)?,
            to_pixel(&self.args[y], self.screen.1)?
        ))
    }

    fn drag(&self) -> Result<String, String> {
        let start = self.point_at("start_x", "start_y").or_else(|| self.point_at("x", "y"));
        let end = self
            .point_at("end_x", "end_y")
            .or_else(|| self.point_at("destination_x", "destination_y"));
        let (start, end) = start.zip(end).ok_or("missing or invalid drag coordinates")?;
        Ok(format!("drag {start} {end}"))
    }

    fn scroll(&self) -> Result<String, String> {
        let middle = || {
            let half = |size| to_pixel(&MIDDLE.into(), size).unwrap_or_default();
            format!("{} {}", half(self.screen.0), half(self.screen.1))
        };
        let at = self.point().unwrap_or_else(|_| middle());
        let far = ["magnitude_in_pixels", "magnitude"]
            .iter()
            .find_map(|k| self.args.get(*k));
        let far = far
            .map_or(Some(SCROLL), number)
            .ok_or("invalid scroll magnitude")?
            .abs()
            .min(GRID)
            / GRID;
        let along = |size: u32| round(far * f64::from(size)).max(MIN_SCROLLED);
        let (width, height) = self.screen;
        let direction = self.args["direction"].as_str().unwrap_or("down").trim().to_lowercase();
        let (dx, dy) = match direction.as_str() {
            "down" => (0, along(height)),
            "up" => (0, -along(height)),
            "right" => (along(width), 0),
            "left" => (-along(width), 0),
            _ => return Err(format!("unknown scroll direction {direction:?}")),
        };
        Ok(format!("scroll {at} {dx} {dy}"))
    }

    fn typing(&self) -> Result<Vec<String>, String> {
        let is_on = |name: &str| self.args[name] == true;
        let mut lines = vec![];
        if self.has("x") && self.has("y") {
            lines.push(format!("click {}", self.point()?));
        }
        if is_on("clear_before_typing") {
            lines.push(if cfg!(windows) { "press ctrl+a" } else { "press cmd+a" }.to_owned());
            lines.push("press delete".into());
        }
        let text: Vec<char> = self.args["text"].as_str().unwrap_or_default().chars().collect();
        let pieces = text.chunks(MAX_TYPED).map(|piece| piece.iter().collect::<String>());
        lines.extend(pieces.map(|piece| format!("type {}", quote(&piece.replace("\r\n", "\n").replace('\r', "\n")))));
        if is_on("press_enter") {
            lines.push("press return".into());
        }
        if lines.is_empty() {
            Err("empty type text".into())
        } else {
            Ok(lines)
        }
    }

    fn key(&self) -> Result<String, String> {
        key(&self.args["key"])
    }

    fn combination(&self) -> Result<String, String> {
        let keys: Vec<Value> = match &self.args["keys"] {
            Value::String(keys) => keys.split('+').filter(|k| !k.is_empty()).map(Value::from).collect(),
            Value::Array(keys) => keys.clone(),
            _ => vec![],
        };
        if keys.is_empty() {
            return Err("missing keys".into());
        }
        Ok(keys.iter().map(key).collect::<Result<Vec<_>, _>>()?.join("+"))
    }

    fn wait(&self, seconds: &Value) -> Result<String, String> {
        let seconds = number(seconds).ok_or("invalid seconds")?;
        Ok(format!("wait {}", round(seconds * 1000.0).clamp(0, MAX_WAIT_MS)))
    }

    /// A move while the button is held becomes a drag.
    fn mouse(&self, button: &str) -> Result<Vec<String>, String> {
        let go = if self.has("x") || self.has("y") {
            Some(format!("move {}", self.point()?))
        } else {
            None
        };
        Ok(go.into_iter().chain([button.to_owned()]).collect())
    }

    fn button(&self) -> String {
        let button = self.args["button"].as_str().unwrap_or_default().trim().to_lowercase();
        if ["right", "middle"].contains(&button.as_str()) {
            button
        } else {
            "left".into()
        }
    }
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().filter(|n| n.is_finite())
}

/// Always inside the screenshot.
fn to_pixel(value: &Value, size: u32) -> Option<u32> {
    let share = number(value)?.clamp(0.0, GRID - 1.0) / GRID;
    Some((share * f64::from(size)) as u32)
}

fn key(name: &Value) -> Result<String, String> {
    let unknown = || format!("unknown key {name}");
    let raw = name.as_str().ok_or_else(unknown)?;
    if raw == " " {
        return Ok("space".into());
    }
    let token = raw.trim().to_lowercase();
    let ours = KEYS
        .iter()
        .find(|(theirs, _)| *theirs == token)
        .map_or(token.as_str(), |(_, ours)| ours);
    keys::key(ours, false)
        .map(|key| keys::joined(&[key]))
        .ok_or_else(unknown)
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_lines::{Grammar, Scale};
    use serde_json::json;

    const SCREEN: (u32, u32) = (1280, 800);

    fn lines(action: &str, args: Value) -> Vec<String> {
        let lines = super::lines(action, &args, SCREEN);
        let grammar = Grammar {
            scale: Scale::Pixels(1280, 800),
            ..Grammar::default()
        };
        for line in &lines {
            let read = grammar.read(line);
            assert!(matches!(read, Some(Ok(_))), "{line}: {read:?}");
        }
        lines
    }

    #[test]
    fn each_action_becomes_lines() {
        let select_all = if cfg!(windows) { "press ctrl+a" } else { "press cmd+a" };
        let scroll = |to: &str| json!({"x": 500, "y": 500, "direction": to, "magnitude_in_pixels": 250});
        let cases = [
            (
                "click",
                json!({"x": 500, "y": 250, "intent": "Click search"}),
                vec!["click 640 200"],
            ),
            (" Click_At ", json!({"x": 0, "y": 999}), vec!["click 0 799"]),
            ("double_click", json!({"x": 100, "y": 200}), vec!["double 128 160"]),
            (
                "triple_click",
                json!({"x": 100, "y": 200}),
                vec!["click 128 160 left x3"],
            ),
            ("right_click", json!({"x": 250, "y": 500}), vec!["click 320 400 right"]),
            (
                "middle_click",
                json!({"x": 250, "y": 500}),
                vec!["click 320 400 middle"],
            ),
            ("move", json!({"x": 750, "y": 125}), vec!["move 960 100"]),
            ("hover_at", json!({"x": 750, "y": 125}), vec!["move 960 100"]),
            (
                "drag_and_drop",
                json!({"start_x": 100, "start_y": 200, "end_x": 500, "end_y": 600}),
                vec!["drag 128 160 640 480"],
            ),
            (
                "drag_and_drop",
                json!({"x": 100, "y": 200, "destination_x": 500, "destination_y": 600}),
                vec!["drag 128 160 640 480"],
            ),
            (
                "scroll",
                json!({"x": 500, "y": 500, "direction": "down"}),
                vec!["scroll 640 400 0 240"],
            ),
            ("scroll", scroll("up"), vec!["scroll 640 400 0 -200"]),
            ("scroll", scroll("right"), vec!["scroll 640 400 320 0"]),
            ("scroll", scroll("left"), vec!["scroll 640 400 -320 0"]),
            (
                "scroll_document",
                json!({"magnitude": 500}),
                vec!["scroll 640 400 0 400"],
            ),
            // Less would be steps of a wheel.
            (
                "scroll_document",
                json!({"magnitude": 0.1}),
                vec!["scroll 640 400 0 31"],
            ),
            (
                "type",
                json!({"text": "a \"b\"\r\nc", "press_enter": true}),
                vec![r#"type "a \"b\"\nc""#, "press return"],
            ),
            (
                "type_text_at",
                json!({"x": 500, "y": 100, "text": "Freefall", "clear_before_typing": true}),
                vec!["click 640 80", select_all, "press delete", r#"type "Freefall""#],
            ),
            ("type", json!({"x": 5, "text": "a"}), vec![r#"type "a""#]),
            ("press_key", json!({"key": "Enter"}), vec!["press return"]),
            ("press_key", json!({"key": "BackSpace"}), vec!["press backspace"]),
            ("press_key", json!({"key": "Delete"}), vec!["press forwarddelete"]),
            ("press_key", json!({"key": "ArrowUp"}), vec!["press up"]),
            ("press_key", json!({"key": " "}), vec!["press space"]),
            ("press_key", json!({"key": "Alt_R"}), vec!["press rightoption"]),
            (
                "hotkey",
                json!({"keys": ["Meta", "Shift", "t"]}),
                vec!["press cmd+shift+t"],
            ),
            (
                "key_combination",
                json!({"keys": "Control_L+c"}),
                vec!["press control+c"],
            ),
            ("key_down", json!({"key": "Shift_L"}), vec!["hold shift"]),
            ("key_up", json!({"key": "Shift_L"}), vec!["release shift"]),
            ("wait", json!({"seconds": 1.5}), vec!["wait 1500"]),
            ("wait", json!({"seconds": 99}), vec!["wait 10000"]),
            ("wait", json!({}), vec!["wait 1000"]),
            ("wait_5_seconds", json!(null), vec!["wait 5000"]),
            (
                "mouse_down",
                json!({"x": 500, "y": 500, "button": "Right"}),
                vec!["move 640 400", "hold mouse right"],
            ),
            ("mouse_up", json!({}), vec!["release mouse"]),
        ];
        for (action, args, expected) in cases {
            assert_eq!(lines(action, args.clone()), expected, "{action} {args}");
        }
    }

    #[test]
    fn long_text_is_typed_in_pieces() {
        let lines = lines("type", json!({"text": "é".repeat(MAX_TYPED + 1)}));
        assert_eq!(
            lines,
            [format!("type \"{}\"", "é".repeat(MAX_TYPED)), "type \"é\"".into()]
        );
    }

    #[test]
    fn what_cannot_be_done_is_said() {
        for (action, args, why) in [
            (
                "take_screenshot",
                json!({"intent": "Refresh view"}),
                "; intent: Refresh view",
            ),
            (
                "navigate",
                json!({"url": "https://example.com"}),
                "; url=https://example.com",
            ),
            ("open_app", json!({"app_name": "Safari"}), "; app_name=Safari"),
            (
                "long_press",
                json!({"x": 200, "y": 300, "seconds": 2}),
                "; at (256, 240)",
            ),
            ("go_back", json!({}), ""),
            (
                "click",
                json!({"intent": "Missing"}),
                "; missing or invalid x/y; intent: Missing",
            ),
            ("click", json!({"x": true, "y": "500"}), "; missing or invalid x/y"),
            (
                "press_key",
                json!({"key": "HyperKey999"}),
                r#"; unknown key \"HyperKey999\""#,
            ),
            ("press_key", json!({}), "; unknown key null"),
            (
                "hotkey",
                json!({"keys": ["cmd", "NotARealKey"]}),
                r#"; unknown key \"NotARealKey\""#,
            ),
            ("hotkey", json!({"keys": 3}), "; missing keys"),
            (
                "scroll",
                json!({"direction": "diagonal"}),
                r#"; unknown scroll direction \"diagonal\""#,
            ),
            ("scroll", json!({"magnitude": "far"}), "; invalid scroll magnitude"),
            ("type", json!({"text": ""}), "; empty type text"),
            ("wait", json!({"seconds": true}), "; invalid seconds"),
            ("mouse_up", json!({"x": 5}), "; missing or invalid x/y"),
        ] {
            assert_eq!(
                lines(action, args),
                [format!("say \"Unsupported Gemini action {action}{why}\"")]
            );
        }
        assert_eq!(lines("", json!({})), [r#"say "Unsupported Gemini action unknown""#]);
    }

    #[test]
    fn an_action_that_was_held_back_is_said() {
        let click = |decision: &str, why: &str| json!({"x": 500, "y": 500, "safety_decision": {"decision": decision, "explanation": why}});
        for (args, expected) in [
            (
                click("blocked", "Disallowed site"),
                r#"say "Blocked action click: Disallowed site""#,
            ),
            (
                click("require_confirmation", ""),
                r#"say "Confirmation required for click""#,
            ),
            (click("allowed", "fine"), "click 640 400"),
        ] {
            assert_eq!(lines("click", args), [expected]);
        }
    }

    #[test]
    fn a_point_is_always_inside_the_screenshot() {
        for (value, size, pixel) in [
            (0.0, 1280, 0),
            (999.0, 1280, 1278),
            (-25.0, 1280, 0),
            (1500.0, 800, 799),
            (250.0, 1440, 360),
            (999.0, 1, 0),
        ] {
            assert_eq!(to_pixel(&value.into(), size), Some(pixel), "{value} of {size}");
        }
    }
}
