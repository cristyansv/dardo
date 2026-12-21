//! A model that plays a script: the first-run demo, and canned replies for
//! offline tests and benchmarks.

use std::cell::Cell;
use std::time::Duration;

use async_stream::stream;
use freefall_kernel::config::{ConfigError, Env};
use freefall_kernel::{Delta, Model, ModelError, Turn};
use freefall_pycompat::text::prefix;
use futures_util::stream::LocalBoxStream;

const DEFAULT_REPLY: &str = "open \"Safari\"\nwait 500\ndone \"opened Safari (scripted)\"\n";
/// Characters in one piece, so a line arrives in several like a real one.
const PIECE: usize = 7;
/// Where the demo clicks when the screenshot reaches that far.
const DEMO_TARGET: (u32, u32) = (640, 360);

const SCRIPT_FILE: &str = "FREEFALL_FAKE_SCRIPT_FILE";
const FIRST_TOKEN_MS: &str = "FREEFALL_FAKE_TTFT_MS";
const PIECE_MS: &str = "FREEFALL_FAKE_CHUNK_MS";

enum Script {
    Demo,
    /// One reply per call; the last one repeats.
    Replies(Vec<String>),
}

pub struct Fake {
    name: String,
    script: Script,
    calls: Cell<usize>,
    before_first: Duration,
    between: Duration,
}

impl Fake {
    /// `fake:demo` plays the first-run dry run. Any other name plays the file
    /// that `FREEFALL_FAKE_SCRIPT_FILE` names (replies are separated by a line
    /// `---`), or one short reply. `FREEFALL_FAKE_TTFT_MS` and
    /// `FREEFALL_FAKE_CHUNK_MS` are the waits before the first piece of a
    /// reply and before each one.
    pub fn new(model: &str, env: &Env) -> Result<Fake, ConfigError> {
        let script = match (model, env.get(SCRIPT_FILE)) {
            ("demo", _) => Script::Demo,
            (_, Some(path)) => Script::Replies(read_replies(path)?),
            _ => Script::Replies(vec![DEFAULT_REPLY.into()]),
        };
        Ok(Fake {
            name: format!("fake:{}", if model.is_empty() { "scripted" } else { model }),
            script,
            calls: Cell::new(0),
            before_first: wait(env, FIRST_TOKEN_MS)?,
            between: wait(env, PIECE_MS)?,
        })
    }

    fn next_reply(&self, turn: &Turn<'_>) -> String {
        let call = self.calls.replace(self.calls.get() + 1);
        match &self.script {
            Script::Demo => demo(turn.images.last().map(|f| (f.width, f.height))),
            Script::Replies(replies) => replies[call.min(replies.len() - 1)].clone(),
        }
    }
}

/// The original target when it is on the screenshot, else the middle of it.
fn demo(screenshot: Option<(u32, u32)>) -> String {
    let (x, y) = match screenshot {
        Some((w, h)) if DEMO_TARGET.0 >= w || DEMO_TARGET.1 >= h => (w / 2, h / 2),
        _ => DEMO_TARGET,
    };
    format!(
        "say \"This is a dry run. I plan every click and key, and post nothing.\"\n\
         move {x} {y}\n\
         click {x} {y}\n\
         type \"hello from Freefall\"\n\
         done \"dry run finished, nothing was sent to your apps\"\n"
    )
}

fn read_replies(path: &str) -> Result<Vec<String>, ConfigError> {
    let bytes =
        std::fs::read(path).map_err(|e| ConfigError::new(format!("{SCRIPT_FILE}: cannot read {path} ({e})")))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| ConfigError::new(format!("{SCRIPT_FILE}: {path} is not UTF-8 text")))?
        .replace("\r\n", "\n");
    if text.trim().is_empty() {
        return Ok(vec![DEFAULT_REPLY.into()]);
    }
    Ok(text
        .split("\n---\n")
        .map(|reply| format!("{}\n", reply.trim_matches('\n')))
        .collect())
}

fn wait(env: &Env, variable: &str) -> Result<Duration, ConfigError> {
    let Some(raw) = env.get(variable) else {
        return Ok(Duration::ZERO);
    };
    let ms = raw.trim().parse::<f64>().ok();
    ms.and_then(|ms| Duration::try_from_secs_f64(ms / 1000.0).ok())
        .ok_or_else(|| ConfigError::new(format!("{variable} must be a number of milliseconds, got {raw:?}")))
}

async fn pause(time: Duration) {
    if !time.is_zero() {
        tokio::time::sleep(time).await;
    }
}

impl Model for Fake {
    fn name(&self) -> &str {
        &self.name
    }

    fn stream<'a>(&'a self, turn: Turn<'a>) -> LocalBoxStream<'a, Result<Delta, ModelError>> {
        let reply = self.next_reply(&turn);
        Box::pin(stream! {
            pause(self.before_first).await;
            turn.timing.mark_headers();
            let mut rest = reply.as_str();
            while !rest.is_empty() {
                let piece = prefix(rest, PIECE);
                rest = &rest[piece.len()..];
                pause(self.between).await;
                turn.timing.mark_token();
                yield Ok(piece.into());
            }
            turn.timing.mark_done();
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{env, frame, reply_to, text_of};
    use freefall_kernel::StreamTiming;
    use tokio::time::Instant;

    fn fake(model: &str, vars: &[(&str, &str)]) -> Fake {
        Fake::new(model, &env(vars)).unwrap()
    }

    fn with_file(bytes: &[u8]) -> (tempfile::NamedTempFile, String) {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), bytes).unwrap();
        let path = file.path().to_str().unwrap().to_owned();
        (file, path)
    }

    #[tokio::test]
    async fn the_demo_clicks_where_the_screenshot_reaches() {
        let cases = [
            ((1280, 720), (640, 360)),
            ((641, 361), (640, 360)),
            ((1280, 360), (640, 180)),
            ((576, 1280), (288, 640)),
            ((640, 481), (320, 240)),
            ((1, 1), (0, 0)),
        ];
        let demo = fake("demo", &[]);
        for ((w, h), (x, y)) in cases {
            // The last image is the screenshot the model looks at.
            let text = text_of(&demo, &[frame(1280, 720), frame(w, h)]).await;
            assert_eq!(text.lines().nth(1), Some(format!("move {x} {y}").as_str()), "{w}x{h}");
            assert_eq!(text.lines().nth(2), Some(format!("click {x} {y}").as_str()), "{w}x{h}");
        }
        assert_eq!(text_of(&demo, &[]).await, super::demo(None));
    }

    #[tokio::test]
    async fn a_script_file_plays_one_reply_per_call_and_repeats_the_last() {
        let (_file, path) = with_file(b"say \"one\"\r\n---\r\nclick 640 360\n\n");
        let model = fake("bench", &[(SCRIPT_FILE, &path)]);
        let small = [frame(100, 100)];
        for expected in ["say \"one\"\n", "click 640 360\n", "click 640 360\n"] {
            assert_eq!(text_of(&model, &small).await, expected);
        }
        assert_eq!(
            text_of(&fake("demo", &[(SCRIPT_FILE, &path)]), &[]).await,
            super::demo(None)
        );
    }

    #[tokio::test]
    async fn without_a_script_it_has_one_short_reply() {
        let (_file, blank) = with_file(b" \n");
        for model in [fake("", &[]), fake("", &[(SCRIPT_FILE, &blank)])] {
            assert_eq!(model.name(), "fake:scripted");
            assert_eq!(text_of(&model, &[]).await, DEFAULT_REPLY);
        }
    }

    #[test]
    fn a_wrong_setting_is_named() {
        let error = |name: &str, value: &str| Fake::new("x", &env(&[(name, value)])).err().unwrap().to_string();
        let missing = error(SCRIPT_FILE, "/nonexistent/script.txt");
        assert!(
            missing.starts_with("FREEFALL_FAKE_SCRIPT_FILE: cannot read /nonexistent/script.txt ("),
            "{missing}"
        );
        let (_file, path) = with_file(b"\xff\xfe not utf-8 \x80");
        assert_eq!(
            error(SCRIPT_FILE, &path),
            format!("FREEFALL_FAKE_SCRIPT_FILE: {path} is not UTF-8 text")
        );
        for bad in ["soon", "-1", "inf"] {
            assert!(
                error(PIECE_MS, bad).starts_with("FREEFALL_FAKE_CHUNK_MS must be a number"),
                "{bad}"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn waits_like_a_model_that_thinks_and_then_writes() {
        let model = fake("", &[(FIRST_TOKEN_MS, "300"), (PIECE_MS, "10")]);
        let (timing, start) = (StreamTiming::start(), Instant::now());
        let pieces = reply_to(&model, "go", &[], &timing).await.unwrap();
        let ms = |at: Option<Instant>| at.unwrap().duration_since(start).as_millis();
        assert_eq!((ms(timing.headers()), ms(timing.first_token())), (300, 310));
        assert_eq!(ms(timing.done()), 300 + 10 * pieces.len() as u128);
        assert!(pieces.iter().all(|p| p.text.chars().count() <= PIECE));
    }
}
