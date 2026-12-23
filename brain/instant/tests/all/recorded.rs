//! Every recorded phrase still becomes the same line, and every line is one
//! the app can read.

use freefall_instant::{Last, Situation, recognize};
use freefall_kernel::{Frame, Platform};
use freefall_lines::{Command, Grammar, Reach, Scale, Verb};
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
            last: last.and_then(|(at, dx, dy)| {
                let by = Reach::Pixels(dx, dy);
                Last::of(&Command::new(Verb::Scroll { at: (0, 0), by }), at)
            }),
            overheard: false,
            open: &[],
            apps: &[],
        };
        let frame = Frame::new([], *width, *height, self.now);
        let line = match recognize(text, &situation)?.lines(&frame, *pointer) {
            Ok(lines) => lines.concat(),
            Err(error) => {
                let error = error.to_string();
                return Some(Answer::Refused { error });
            }
        };
        let grammar = Grammar {
            scale: Scale::Pixels((*width).into(), (*height).into()),
            windows: platform == Platform::Windows,
            ..Grammar::default()
        };
        let read = grammar.read(&line);
        assert!(matches!(read, Some(Ok(_))), "{text:?}: {line} {read:?}");
        Some(Answer::Line(line))
    }
}

#[test]
fn every_phrase_means_what_it_meant() {
    let fixture: Fixture = serde_json::from_str(include_str!("../fixtures/phrases.json")).unwrap();
    let wrong: Vec<_> = fixture
        .phrases
        .iter()
        .filter_map(|(text, at, recorded)| {
            let at = &fixture.situations[*at];
            let now = fixture.answer(text, at);
            (now != *recorded).then(|| format!("{text:?} in {:?}: {now:?}, not {recorded:?}", at.1))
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
