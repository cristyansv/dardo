//! Scripted stand-ins for the ports, for the tests of the crates above.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use freefall_protocol::brain::Tokens;
use futures_util::future::LocalBoxFuture;
use futures_util::stream::{self, LocalBoxStream, StreamExt};
use tokio::time::Instant;

use crate::decider::{Answer, DecideError, Decider, Judgment, Kind, Observation, Question};
use crate::frame::Frame;
use crate::model::{Conversation, Message, Model, ModelError, Role, Space, StreamTiming, Turn};
use crate::speech::{Recognizer, Samples, SpeechError};

/// One scripted reply: pieces of text, then maybe an error.
#[derive(Debug, Clone, Default)]
pub struct Reply {
    pub deltas: Vec<String>,
    pub error: Option<ModelError>,
    pub before_first: Duration,
    pub between: Duration,
    /// Told with the first piece.
    pub tokens: Tokens,
}

impl From<&str> for Reply {
    fn from(text: &str) -> Reply {
        Reply {
            deltas: vec![text.into()],
            ..Reply::default()
        }
    }
}

impl From<ModelError> for Reply {
    fn from(error: ModelError) -> Reply {
        Reply {
            error: Some(error),
            ..Reply::default()
        }
    }
}

/// What one call sent.
#[derive(Debug, Clone)]
pub struct Sent {
    pub messages: Vec<Message>,
    pub images: usize,
}

/// A model that plays its replies in order, then says nothing. Behind an `Rc`
/// it is a conversation too.
#[derive(Default)]
pub struct ScriptedModel {
    replies: RefCell<VecDeque<Reply>>,
    pub sent: RefCell<Vec<Sent>>,
    pub space: Space,
    /// The conversation remembers nothing at its next turn.
    pub forgot: Cell<bool>,
    /// How often it was made ready.
    pub readied: Cell<usize>,
    /// It still starts, and is not ready before.
    pub starts: Cell<Option<Instant>>,
}

impl ScriptedModel {
    pub fn new<R: Into<Reply>>(replies: impl IntoIterator<Item = R>) -> Rc<ScriptedModel> {
        Rc::new(ScriptedModel {
            replies: RefCell::new(replies.into_iter().map(Into::into).collect()),
            ..ScriptedModel::default()
        })
    }

    pub fn turns(&self) -> usize {
        self.sent.borrow().len()
    }

    /// The text of the last message of call `i`.
    pub fn prompt(&self, i: usize) -> String {
        self.sent.borrow()[i]
            .messages
            .last()
            .map(|m| m.content.clone())
            .unwrap_or_default()
    }

    fn play<'a>(
        &self,
        messages: Vec<Message>,
        images: usize,
        timing: &'a StreamTiming,
    ) -> LocalBoxStream<'a, Result<String, ModelError>> {
        self.sent.borrow_mut().push(Sent { messages, images });
        let reply = self.replies.borrow_mut().pop_front().unwrap_or_default();
        let (first, between, tokens) = (reply.before_first, reply.between, reply.tokens);
        let items = reply.deltas.into_iter().map(Ok).chain(reply.error.map(Err)).enumerate();
        stream::iter(items)
            .then(move |(i, item)| async move {
                let wait = if i == 0 { first } else { between };
                if !wait.is_zero() {
                    tokio::time::sleep(wait).await;
                }
                if i == 0 {
                    timing.mark_headers();
                    timing.input_tokens.set(Some(tokens.input));
                    timing.cached_tokens.set(Some(tokens.cached));
                    timing.output_tokens.set(Some(tokens.output));
                }
                timing.mark_token();
                item
            })
            .boxed_local()
    }
}

impl Model for ScriptedModel {
    fn name(&self) -> &str {
        "fake:scripted"
    }

    fn space(&self) -> Space {
        self.space
    }

    fn stream<'a>(&'a self, turn: Turn<'a>) -> LocalBoxStream<'a, Result<String, ModelError>> {
        self.play(turn.messages.to_vec(), turn.images.len(), turn.timing)
    }
}

impl Conversation for Rc<ScriptedModel> {
    fn name(&self) -> &str {
        "fake:scripted"
    }

    fn ready(&mut self) -> LocalBoxFuture<'_, Result<bool, ModelError>> {
        self.readied.set(self.readied.get() + 1);
        Box::pin(async {
            if let Some(until) = self.starts.get() {
                tokio::time::sleep_until(until).await;
            }
            Ok(self.turns() == 0 || self.forgot.get())
        })
    }

    fn ask<'a>(
        &'a mut self,
        text: &'a str,
        images: &'a [Rc<Frame>],
        timing: &'a StreamTiming,
    ) -> LocalBoxStream<'a, Result<String, ModelError>> {
        self.forgot.set(false);
        let messages = vec![Message::new(Role::User, text)];
        self.play(messages, images.len(), timing)
    }
}

/// A decider that answers every question of a kind with the same value.
pub struct ScriptedDecider {
    pub probability: Cell<f64>,
    pub score: Cell<f64>,
    pub choice: RefCell<Option<String>>,
    pub error: RefCell<Option<DecideError>>,
    pub delay: Cell<Duration>,
    /// The names of the questions of each call.
    pub asked: RefCell<Vec<Vec<String>>>,
}

impl Default for ScriptedDecider {
    fn default() -> ScriptedDecider {
        ScriptedDecider {
            probability: Cell::new(1.0),
            score: Cell::new(0.0),
            choice: RefCell::new(None),
            error: RefCell::new(None),
            delay: Cell::new(Duration::ZERO),
            asked: RefCell::new(vec![]),
        }
    }
}

impl Decider for ScriptedDecider {
    fn name(&self) -> &str {
        "fake"
    }

    fn decide<'a>(
        &'a self,
        questions: &'a [Question],
        _about: Observation<'a>,
    ) -> LocalBoxFuture<'a, Result<Vec<Answer>, DecideError>> {
        Box::pin(async move {
            self.asked
                .borrow_mut()
                .push(questions.iter().map(|q| q.name.to_string()).collect());
            if !self.delay.get().is_zero() {
                tokio::time::sleep(self.delay.get()).await;
            }
            if let Some(error) = self.error.borrow().clone() {
                return Err(error);
            }
            let judgment = |kind: &Kind| match kind {
                Kind::Predicate => Judgment::Probability(self.probability.get()),
                Kind::Score { .. } => Judgment::Score(self.score.get()),
                Kind::Choice(options) => Judgment::Choice {
                    choice: self
                        .choice
                        .borrow()
                        .clone()
                        .or_else(|| options.first().cloned())
                        .unwrap_or_default(),
                    probabilities: Default::default(),
                    confidence: None,
                },
            };
            Ok(questions
                .iter()
                .map(|q| Answer {
                    name: q.name.to_string(),
                    judgment: judgment(&q.kind),
                    latency_ms: 0.0,
                    backend: "fake".into(),
                })
                .collect())
        })
    }
}

/// A recognizer that hears its texts in order, then nothing.
#[derive(Default)]
pub struct ScriptedRecognizer {
    /// What the next recordings say. The ones after them say nothing.
    pub texts: RefCell<VecDeque<Result<String, SpeechError>>>,
    pub delay: Cell<Duration>,
    /// How often it was made ready. That takes `delay` too.
    pub warmed: Cell<usize>,
    /// Samples in each recording it was given.
    pub heard: RefCell<Vec<usize>>,
}

impl ScriptedRecognizer {
    pub fn new(texts: impl IntoIterator<Item = Result<String, SpeechError>>) -> Rc<ScriptedRecognizer> {
        Rc::new(ScriptedRecognizer {
            texts: RefCell::new(texts.into_iter().collect()),
            ..Default::default()
        })
    }

    pub fn saying<'a>(texts: impl IntoIterator<Item = &'a str>) -> Rc<ScriptedRecognizer> {
        ScriptedRecognizer::new(texts.into_iter().map(|t| Ok(t.to_owned())))
    }
}

impl Recognizer for ScriptedRecognizer {
    fn name(&self) -> &str {
        "fake"
    }

    fn warm(&self) -> LocalBoxFuture<'_, Result<(), SpeechError>> {
        Box::pin(async {
            tokio::time::sleep(self.delay.get()).await;
            self.warmed.set(self.warmed.get() + 1);
            Ok(())
        })
    }

    fn transcribe(&self, samples: Samples, _rate: u32) -> LocalBoxFuture<'_, Result<String, SpeechError>> {
        Box::pin(async move {
            self.heard.borrow_mut().push(samples.len());
            if !self.delay.get().is_zero() {
                tokio::time::sleep(self.delay.get()).await;
            }
            self.texts.borrow_mut().pop_front().unwrap_or_else(|| Ok(String::new()))
        })
    }
}
