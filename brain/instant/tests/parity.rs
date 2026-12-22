//! Every phrase becomes the same line as in the Python brain
//! (`fixtures/phrases.py`), and every line is one the app can read.

use freefall_instant::{Scrolled, Situation, recognize};
use freefall_kernel::{Frame, Platform};
use freefall_lines::{Parsed, parse_line};
use serde::Deserialize;

#[derive(Deserialize)]
struct Fixture {
    now: f64,
    situations: Vec<Where>,
    phrases: Vec<(String, usize, Option<Answer>)>,
}

/// The platform, the app, the last scroll, the size of the frame and the
/// pointer in it.
#[derive(Deserialize)]
struct Where(
    String,
    Option<String>,
    Option<(f64, i64, i64)>,
    (u32, u32),
    Option<(i64, i64)>,
);

#[derive(Deserialize, Debug, PartialEq)]
#[serde(untagged)]
enum Answer {
    Line(String),
    Refused { error: String },
}

impl Fixture {
    fn answer(&self, text: &str, at: &Where) -> Option<Answer> {
        let Where(platform, app, last, (width, height), pointer) = at;
        let platform = Platform::parse(platform).unwrap();
        let situation = Situation {
            platform,
            app: app.as_deref(),
            now: self.now,
            last_scroll: last.map(|(at, dx, dy)| Scrolled { at, dx, dy }),
        };
        let frame = Frame::new([], *width, *height, self.now);
        let line = match recognize(text, &situation)?.line(&frame, *pointer) {
            Ok(line) => line,
            Err(error) => {
                let error = error.to_string();
                return Some(Answer::Refused { error });
            }
        };
        let size = [width, height].map(|side| Some((*side).into()));
        let read = parse_line(&line, size[0], size[1], 0, None, platform == Platform::Windows);
        assert!(matches!(read, Some(Parsed::Command(_))), "{text:?}: {line} {read:?}");
        Some(Answer::Line(line))
    }
}

#[test]
fn every_phrase_reads_as_in_python() {
    let fixture: Fixture = serde_json::from_str(include_str!("fixtures/phrases.json")).unwrap();
    let wrong: Vec<_> = fixture
        .phrases
        .iter()
        .filter_map(|(text, at, python)| {
            let at = &fixture.situations[*at];
            let ours = fixture.answer(text, at);
            (ours != *python).then(|| format!("{text:?} in {:?}: {ours:?}, Python {python:?}", at.1))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of {} differ:\n{}",
        wrong.len(),
        fixture.phrases.len(),
        wrong[..wrong.len().min(40)].join("\n")
    );
}
