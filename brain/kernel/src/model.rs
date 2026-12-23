//! The port for a model that writes command lines.
//!
//! A model streams plain text. The planner reads whole command lines out of
//! it while the model is still writing, so an adapter hands on every piece
//! of text as it arrives and never waits for the end of the reply.

use std::cell::Cell;
use std::fmt;
use std::rc::Rc;

use freefall_protocol::brain::Tokens;
use futures_util::future::{LocalBoxFuture, ready};
use futures_util::stream::LocalBoxStream;
use tokio::time::Instant;

use crate::frame::Frame;
use crate::price::Price;
use crate::redact::redact;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    System,
    User,
    Assistant,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
        }
    }
}

/// One chat message. Images travel separately ([`Turn::images`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

impl Message {
    pub fn new(role: Role, content: impl Into<String>) -> Message {
        Message {
            role,
            content: content.into(),
        }
    }
}

/// The space a model writes X Y in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Space {
    #[default]
    Pixels,
    /// A 0 to 1000 grid over the screenshot.
    Norm1000,
}

/// What one call sends to the model.
#[derive(Clone, Copy)]
pub struct Turn<'a> {
    pub messages: &'a [Message],
    pub images: &'a [Rc<Frame>],
    pub max_tokens: u32,
    /// Filled in by the adapter while the reply streams.
    pub timing: &'a StreamTiming,
}

/// When the parts of one streamed reply happened, so the time on the wire can
/// be told apart from the time the model took.
#[derive(Debug)]
pub struct StreamTiming {
    pub started: Instant,
    headers: Cell<Option<Instant>>,
    first_token: Cell<Option<Instant>>,
    done: Cell<Option<Instant>>,
    /// All that the model read: what is new, and what it kept of earlier
    /// requests.
    pub input_tokens: Cell<Option<u64>>,
    /// The part of `input_tokens` that it had kept, when it tells them apart.
    pub cached_tokens: Cell<Option<u64>>,
    pub output_tokens: Cell<Option<u64>>,
    /// `None`: nobody here knows it.
    pub price: Cell<Option<Price>>,
    /// The reply stopped at the token limit: its last line may be cut in the
    /// middle, so it is not run.
    pub truncated: Cell<bool>,
}

impl StreamTiming {
    pub fn start() -> StreamTiming {
        StreamTiming {
            started: Instant::now(),
            headers: Cell::new(None),
            first_token: Cell::new(None),
            done: Cell::new(None),
            input_tokens: Cell::new(None),
            cached_tokens: Cell::new(None),
            output_tokens: Cell::new(None),
            price: Cell::new(None),
            truncated: Cell::new(false),
        }
    }

    /// The server answered. Only the first call counts.
    pub fn mark_headers(&self) {
        mark_once(&self.headers);
    }

    /// The first piece of text arrived. Only the first call counts.
    pub fn mark_token(&self) {
        mark_once(&self.first_token);
    }

    pub fn mark_done(&self) {
        self.done.set(Some(Instant::now()));
    }

    pub fn headers(&self) -> Option<Instant> {
        self.headers.get()
    }

    pub fn first_token(&self) -> Option<Instant> {
        self.first_token.get()
    }

    pub fn done(&self) -> Option<Instant> {
        self.done.get()
    }

    /// What is known by now of what it used.
    pub fn tokens(&self) -> Tokens {
        let known = |tokens: &Cell<Option<u64>>| tokens.get().unwrap_or_default();
        let (input, output) = (known(&self.input_tokens), known(&self.output_tokens));
        let (microdollars, unpriced) = match self.price.get() {
            Some(price) => (price.microdollars(output), 0),
            None => (0, input.saturating_add(output)),
        };
        Tokens {
            input,
            cached: known(&self.cached_tokens),
            output,
            microdollars,
            unpriced,
        }
    }
}

fn mark_once(mark: &Cell<Option<Instant>>) {
    if mark.get().is_none() {
        mark.set(Some(Instant::now()));
    }
}

pub trait Model {
    /// `vendor:model`, as the settings name it.
    fn name(&self) -> &str;

    fn takes_images(&self) -> bool {
        true
    }

    fn space(&self) -> Space {
        Space::Pixels
    }

    /// Get ready before the first request, such as starting a local process.
    /// It sends nothing about the screen or the user.
    fn warm(&self) -> LocalBoxFuture<'_, Result<(), ModelError>> {
        Box::pin(ready(Ok(())))
    }

    /// The text of the reply as it arrives. Dropping the stream cancels the
    /// request.
    fn stream<'a>(&'a self, turn: Turn<'a>) -> LocalBoxStream<'a, Result<String, ModelError>>;
}

/// A model that remembers the conversation, so that a turn says only what is
/// new.
pub trait Conversation {
    /// `vendor:model`.
    fn name(&self) -> &str;

    /// Get ready for the next turn, so that it does not wait: a reply that was
    /// dropped ends here, and what has to start starts. True when the model
    /// remembers nothing, so the next turn has to say what happened before.
    fn ready(&mut self) -> LocalBoxFuture<'_, Result<bool, ModelError>>;

    /// One turn: the text of the reply as it arrives. Dropping the stream
    /// stops the reply; what was asked stays remembered. Call `ready` first.
    fn ask<'a>(
        &'a mut self,
        text: &'a str,
        images: &'a [Rc<Frame>],
        timing: &'a StreamTiming,
    ) -> LocalBoxStream<'a, Result<String, ModelError>>;
}

/// Why a model call failed.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelError {
    message: String,
    pub cause: Cause,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Cause {
    /// The server answered with an error status, and how long it asks to wait.
    Status { code: u16, retry_after: Option<f64> },
    /// It could not be reached, or the connection broke.
    Network,
    /// It took the request and did not answer in time.
    TimedOut,
    /// Anything else: a reply that makes no sense, a missing program.
    Other,
}

/// Statuses of a busy or failing server: planning the turn once more usually
/// works. A refused key, a bad request or a missing model is not retried.
const BLIPS: [u16; 5] = [429, 500, 502, 503, 504];
const BLIP_WAIT_S: f64 = 1.0;
const BLIP_MAX_WAIT_S: f64 = 5.0;

impl ModelError {
    /// The message is shown to the user: keys and token shapes are scrubbed.
    pub fn new(cause: Cause, message: impl AsRef<str>) -> ModelError {
        ModelError {
            message: redact(message.as_ref()),
            cause,
        }
    }

    pub fn other(message: impl AsRef<str>) -> ModelError {
        ModelError::new(Cause::Other, message)
    }

    pub fn network(message: impl AsRef<str>) -> ModelError {
        ModelError::new(Cause::Network, message)
    }

    pub fn status(code: u16, retry_after: Option<f64>, message: impl AsRef<str>) -> ModelError {
        ModelError::new(Cause::Status { code, retry_after }, message)
    }

    /// Seconds to wait before planning the turn once more, or `None` when the
    /// failure is not a passing one.
    pub fn blip_delay(&self) -> Option<f64> {
        match self.cause {
            Cause::Status { code, retry_after } if BLIPS.contains(&code) => {
                Some(retry_after.map_or(BLIP_WAIT_S, |s| s.min(BLIP_MAX_WAIT_S)))
            }
            Cause::Network | Cause::TimedOut => Some(BLIP_WAIT_S),
            _ => None,
        }
    }

    /// What the user can do about it, in one sentence.
    pub fn next_step(&self) -> Option<&'static str> {
        match self.cause {
            Cause::Status { code: 401 | 403, .. } => Some("Check your key for this service."),
            Cause::Status { code: 429, .. } => Some("Wait a minute, then try again."),
            Cause::Status { code, .. } if BLIPS.contains(&code) => Some("Try again in a minute."),
            Cause::Network | Cause::TimedOut => Some("Check your connection or proxy, then try again."),
            _ => None,
        }
    }

    /// The server gave up on parsing the model's own reply (Ollama runs its
    /// tool-call parser over every reply). The request was fine, so planning
    /// the turn once more can work.
    pub fn unreadable_reply(&self) -> bool {
        let text = self.message.to_lowercase();
        text.contains("xml syntax error") || text.contains("tool call parsing failed")
    }
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ModelError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::price::Read;

    #[test]
    fn a_busy_server_is_worth_one_more_try() {
        assert_eq!(ModelError::status(503, None, "busy").blip_delay(), Some(1.0));
        assert_eq!(ModelError::status(429, Some(3.0), "slow down").blip_delay(), Some(3.0));
        assert_eq!(ModelError::status(429, Some(60.0), "slow down").blip_delay(), Some(5.0));
        assert_eq!(ModelError::network("reset").blip_delay(), Some(1.0));
    }

    #[test]
    fn a_refused_request_is_not() {
        for e in [
            ModelError::status(401, None, "bad key"),
            ModelError::status(404, None, "x"),
            ModelError::other("x"),
        ] {
            assert_eq!(e.blip_delay(), None, "{e}");
        }
    }

    #[test]
    fn says_what_the_user_can_do() {
        assert!(ModelError::status(401, None, "").next_step().unwrap().contains("key"));
        assert!(ModelError::status(429, None, "").next_step().unwrap().contains("Wait"));
        assert!(ModelError::network("").next_step().unwrap().contains("connection"));
        assert_eq!(ModelError::other("").next_step(), None);
    }

    #[test]
    fn knows_a_reply_the_server_could_not_parse() {
        assert!(ModelError::other("XML syntax error on line 3: unexpected EOF").unreadable_reply());
        assert!(!ModelError::other("no such model").unreadable_reply());
    }

    #[test]
    fn never_shows_a_key() {
        let e = ModelError::status(401, None, "refused: Bearer abcdef0123456789");
        assert_eq!(e.to_string(), "refused: Bearer [redacted]");
    }

    #[tokio::test(start_paused = true)]
    async fn timing_keeps_the_first_mark() {
        let timing = StreamTiming::start();
        timing.mark_headers();
        let first = timing.headers();
        tokio::time::advance(std::time::Duration::from_millis(5)).await;
        timing.mark_headers();
        timing.mark_token();
        assert_eq!(timing.headers(), first);
        assert!(timing.first_token() > first);
    }

    #[test]
    fn what_it_used_has_a_price_or_is_counted_as_without() {
        let timing = StreamTiming::start();
        assert_eq!(timing.tokens(), Tokens::default(), "nothing costs nothing");
        timing.input_tokens.set(Some(3000));
        timing.output_tokens.set(Some(1));
        let tokens = timing.tokens();
        assert_eq!((tokens.microdollars, tokens.unpriced), (0, 3001));
        let read = Read {
            new: 3000,
            ..Read::default()
        };
        timing.price.set(Price::of("claude-sonnet-5-6", read));
        // The end of the reply says how much it has become.
        for (output, microdollars) in [(1, 6010), (50, 6500)] {
            timing.output_tokens.set(Some(output));
            let tokens = timing.tokens();
            assert_eq!((tokens.microdollars, tokens.unpriced), (microdollars, 0));
        }
    }
}
