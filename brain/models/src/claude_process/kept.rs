//! Claude Code as a conversation: one process that takes several turns.

use std::rc::Rc;

use freefall_kernel::{Conversation, Frame, ModelError, StreamTiming};
use futures_util::future::LocalBoxFuture;
use futures_util::stream::{LocalBoxStream, iter};

use super::{ClaudeCode, ClaudeProcess, not_available, or_default};

/// The process is kept while it works, until it has taken its share of turns or
/// its instructions are not the ones it has. Then a new one takes its place.
pub struct KeptClaude {
    claude: ClaudeCode,
    name: String,
    model: String,
    effort: Option<String>,
    system: Box<dyn Fn() -> String>,
    share: u32,
    process: Option<ClaudeProcess>,
    /// The one that takes its place. It starts in time, so that nobody waits for
    /// that.
    next: Option<ClaudeProcess>,
    /// The instructions that both have: they get them when they start.
    told: String,
}

impl KeptClaude {
    /// `system` says what its instructions are now. `share` is how many turns a
    /// process takes: each screenshot stays in its conversation.
    pub fn new(
        claude: ClaudeCode,
        model: &str,
        effort: Option<&str>,
        system: impl Fn() -> String + 'static,
        share: u32,
    ) -> KeptClaude {
        let model = or_default(model);
        KeptClaude {
            claude,
            name: format!("claude-code:{model}"),
            model: model.into(),
            effort: effort.map(str::to_owned),
            system: Box::new(system),
            share,
            process: None,
            next: None,
            told: String::new(),
        }
    }

    fn start(&self) -> Result<ClaudeProcess, ModelError> {
        self.claude.start(&self.model, self.effort.as_deref(), &self.told)
    }
}

impl Conversation for KeptClaude {
    fn name(&self) -> &str {
        &self.name
    }

    fn ready(&mut self) -> LocalBoxFuture<'_, Result<bool, ModelError>> {
        Box::pin(async move {
            let system = (self.system)();
            if system != self.told {
                (self.process, self.next, self.told) = (None, None, system);
            }
            // An interrupted turn counts too.
            if let Some(process) = &mut self.process
                && !(process.ready().await && process.turns < self.share)
            {
                self.process = self.next.take();
                self.process.take_if(|next| !next.usable());
            }
            let turns = match &self.process {
                Some(process) => process.turns,
                None => self.process.insert(self.start()?).turns,
            };
            if turns >= self.share - self.share / 4 && self.next.is_none() {
                // Whoever needs it learns why there is none.
                self.next = self.start().ok();
            }
            Ok(turns == 0)
        })
    }

    fn ask<'a>(
        &'a mut self,
        text: &'a str,
        images: &'a [Rc<Frame>],
        timing: &'a StreamTiming,
    ) -> LocalBoxStream<'a, Result<String, ModelError>> {
        match &mut self.process {
            Some(process) => Box::pin(process.ask(text, images, timing)),
            None => Box::pin(iter([Err(not_available())])),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::cell::RefCell;
    use std::time::Duration;

    use super::*;
    use crate::claude_process::State;
    use crate::testing::{Stub, stand_still};
    use futures_util::{FutureExt, StreamExt, TryStreamExt};
    use serde_json::{Value, json};
    use tokio::time::{Instant, timeout};

    const ANSWER: &str = "start; say \"$n\"; stop; result";
    /// Its first reply goes on until it is interrupted.
    const LONG: &str = "start; say \"$n\"; if [ \"$n\" = 1 ]; then interrupted; else stop; result; fi";

    fn kept(stub: &Stub, share: u32) -> KeptClaude {
        KeptClaude::new(ClaudeCode::new(&stub.env()), "m", None, || "SYS".into(), share)
    }

    async fn ask(kept: &mut KeptClaude) -> Result<String, ModelError> {
        kept.ask("go on", &[], &StreamTiming::start()).try_collect().await
    }

    /// Drops the reply after its first piece.
    async fn ask_and_drop(kept: &mut KeptClaude) {
        let first = kept.ask("go", &[], &StreamTiming::start()).next().await;
        assert_eq!(first, Some(Ok("1".into())));
    }

    /// Turns, until the one is there that comes after it.
    async fn go_on_until_the_next(kept: &mut KeptClaude) {
        while kept.ready().await.is_ok() && kept.next.is_none() {
            ask(kept).await.unwrap();
        }
    }

    /// What was sent, by its type.
    fn sent(stub: &Stub) -> Vec<Value> {
        stub.messages().iter().map(|m| m["type"].clone()).collect()
    }

    #[tokio::test]
    async fn starts_with_what_it_was_given() {
        let stub = Stub::claude("");
        let mut kept = KeptClaude::new(ClaudeCode::new(&stub.env()), "", Some("low"), || "SYS".into(), 9);
        assert_eq!(kept.name(), "claude-code:claude-sonnet-5-6");
        assert_eq!(kept.ready().await, Ok(true));
        let args = stub.wait_seen("args", 20).await.join(" ");
        let given = "--model claude-sonnet-5-6 --effort low --system-prompt SYS";
        assert!(args.ends_with(given), "{args}");
    }

    #[tokio::test]
    async fn one_process_takes_its_share_of_turns() {
        let stub = Stub::claude(ANSWER);
        let mut kept = kept(&stub, 2);
        for (remembers_nothing, expected) in [(true, "1"), (false, "2"), (true, "1")] {
            assert_eq!(kept.ready().await, Ok(remembers_nothing));
            assert_eq!(ask(&mut kept).await.unwrap(), expected);
        }
        stub.wait_gone(0).await;
        // One that is gone between two turns is replaced too.
        kept.process.as_mut().unwrap().child.kill().await.unwrap();
        assert_eq!(kept.ready().await, Ok(true));
        assert_eq!(ask(&mut kept).await.unwrap(), "1");
        assert_eq!(stub.seen("pids").len(), 3);
    }

    #[tokio::test]
    async fn new_instructions_reach_it_before_the_next_turn() {
        let stub = Stub::claude(ANSWER);
        let words = Rc::new(RefCell::new("SYS"));
        let now = words.clone();
        let mut kept = KeptClaude::new(
            ClaudeCode::new(&stub.env()),
            "m",
            None,
            move || now.borrow().to_string(),
            9,
        );
        for (instructions, remembers_nothing, expected) in [("SYS", true, "1"), ("SYS", false, "2"), ("NEW", true, "1")]
        {
            words.replace(instructions);
            assert_eq!(kept.ready().await, Ok(remembers_nothing));
            assert_eq!(ask(&mut kept).await.unwrap(), expected, "{instructions}");
            assert_eq!(stub.seen("args").last().map(String::as_str), Some(instructions));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_dropped_reply_is_interrupted_and_remembered() {
        let _clock = stand_still();
        let stub = Stub::claude(LONG);
        let mut kept = kept(&stub, 2);
        kept.ready().await.unwrap();
        ask_and_drop(&mut kept).await;
        // Whoever gets it ready may be cancelled too.
        let _ = kept.ready().now_or_never();
        assert_eq!(kept.ready().await, Ok(false));
        assert_eq!(ask(&mut kept).await.unwrap(), "2");
        assert_eq!(sent(&stub), ["user", "control_request", "user"]);
        assert_eq!(stub.messages()[1]["request"], json!({"subtype": "interrupt"}));
        assert_eq!(stub.seen("pids").len(), 1);
        // The dropped turn is one of its share.
        assert_eq!(kept.ready().await, Ok(true));
    }

    #[tokio::test(start_paused = true)]
    async fn a_turn_that_ended_before_the_interrupt_is_over() {
        let _clock = stand_still();
        // The worst case: the interrupt gets a result of its own, which must
        // not end the next turn.
        let heard = "heard() { event '{\"type\":\"control_response\"}'; fail '\"result\":\"nothing to interrupt\"'; }";
        let stub = Stub::claude(&format!("{heard}; {ANSWER}"));
        let mut kept = kept(&stub, 9);
        kept.ready().await.unwrap();
        ask_and_drop(&mut kept).await;
        assert_eq!(kept.ready().await, Ok(false));
        for expected in ["2", "3"] {
            assert_eq!(ask(&mut kept).await.unwrap(), expected);
        }
        assert_eq!(sent(&stub), ["user", "control_request", "user", "user"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_dropped_message_goes_out_whole_and_its_turn_begins_before_the_interrupt() {
        let _clock = stand_still();
        let stub = Stub::claude(&format!("wait_for go; {LONG}"));
        let mut kept = kept(&stub, 9);
        kept.ready().await.unwrap();
        // Longer than what a pipe holds.
        let text = "x".repeat(100_000);
        let timing = StreamTiming::start();
        assert!(kept.ask(&text, &[], &timing).next().now_or_never().is_none());
        assert!(kept.ready().now_or_never().is_none());
        assert_eq!(kept.process.as_ref().unwrap().state, State::Asked);
        stub.tell("go");
        assert_eq!(kept.ready().await, Ok(false));
        assert_eq!(sent(&stub), ["user", "control_request"]);
        assert_eq!(stub.messages()[0]["message"]["content"][0]["text"], *text);
    }

    #[tokio::test(start_paused = true)]
    async fn one_that_still_starts_is_waited_for() {
        let stub = Stub::claude(&format!("wait_for go; {LONG}"));
        let mut kept = kept(&stub, 9);
        kept.ready().await.unwrap();
        let timing = StreamTiming::start();
        assert!(kept.ask("go", &[], &timing).next().now_or_never().is_none());
        let is_late = timeout(Duration::from_secs(50), kept.ready()).await.is_err();
        assert!(is_late, "a new one would have to start, too");
        let _clock = stand_still();
        stub.tell("go");
        assert_eq!(kept.ready().await, Ok(false));
        assert_eq!(ask(&mut kept).await.unwrap(), "2");
        assert_eq!(stub.seen("pids").len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn one_that_does_not_begin_its_turn_is_given_up() {
        // One that has answered before takes no time to begin.
        for (turns, limit) in [(0, 60), (1, 2)] {
            let stub = Stub::claude(&format!("[ \"$n\" -gt {turns} ] && exec cat > /dev/null; {ANSWER}"));
            let mut kept = kept(&stub, 9);
            let clock = stand_still();
            kept.ready().await.unwrap();
            for _ in 0..turns {
                ask(&mut kept).await.unwrap();
            }
            let timing = StreamTiming::start();
            assert!(kept.ask("go", &[], &timing).next().now_or_never().is_none());
            drop(clock);
            let asked = Instant::now();
            assert_eq!(kept.ready().await, Ok(true));
            assert_eq!(asked.elapsed().as_secs(), limit, "after {turns} turns");
        }
    }

    #[tokio::test]
    async fn the_next_one_is_there_before_it_is_needed() {
        let stub = Stub::claude(ANSWER);
        let mut kept = kept(&stub, 8);
        for turn in 1..=8 {
            assert_eq!(kept.ready().await, Ok(turn == 1));
            assert_eq!(ask(&mut kept).await.unwrap(), turn.to_string());
            let started = 1 + usize::from(turn > 6);
            assert_eq!(stub.wait_seen("pids", started).await.len(), started, "at turn {turn}");
        }
        assert_eq!(kept.ready().await, Ok(true));
        stub.wait_gone(0).await;
        assert_eq!(ask(&mut kept).await.unwrap(), "1");
        assert_eq!(stub.seen("pids").len(), 2, "it is that one");
    }

    #[tokio::test]
    async fn the_next_one_is_for_one_that_fails_too() {
        let stub = Stub::claude(ANSWER);
        let words = Rc::new(RefCell::new("SYS"));
        let now = words.clone();
        let system = move || now.borrow().to_string();
        let mut kept = KeptClaude::new(ClaudeCode::new(&stub.env()), "m", None, system, 4);
        go_on_until_the_next(&mut kept).await;
        kept.process.as_mut().unwrap().child.kill().await.unwrap();
        assert_eq!(kept.ready().await, Ok(true));
        assert_eq!(ask(&mut kept).await.unwrap(), "1");
        assert_eq!(stub.seen("pids").len(), 2);
        // Not when it is gone too, and not with what it was told before.
        for (new_words, started) in [("SYS", 4), ("NEW", 6)] {
            go_on_until_the_next(&mut kept).await;
            stub.wait_seen("pids", started - 1).await;
            match new_words {
                "NEW" => drop(words.replace(new_words)),
                _ => {
                    kept.process.as_mut().unwrap().child.kill().await.unwrap();
                    kept.next.as_mut().unwrap().child.kill().await.unwrap();
                }
            }
            assert_eq!(kept.ready().await, Ok(true));
            assert_eq!(ask(&mut kept).await.unwrap(), "1");
            assert_eq!(stub.seen("pids").len(), started, "{new_words}");
            assert_eq!(stub.seen("args").last().map(String::as_str), Some(new_words));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_turn_that_does_not_end_costs_the_process() {
        for turn in ["start; say 1; exec cat > /dev/null", "start; say 1; hear; exit 1"] {
            let stub = Stub::claude(turn);
            let mut kept = kept(&stub, 9);
            kept.ready().await.unwrap();
            let clock = stand_still();
            ask_and_drop(&mut kept).await;
            drop(clock);
            let interrupted = Instant::now();
            assert_eq!(kept.ready().await, Ok(true), "{turn}");
            assert!(interrupted.elapsed().as_secs() <= 2, "{turn}");
            stub.wait_gone(0).await;
            let _clock = stand_still();
            ask_and_drop(&mut kept).await;
            assert_eq!(stub.seen("pids").len(), 2);
        }
    }

    #[tokio::test]
    async fn a_process_that_failed_is_replaced() {
        let stub = Stub::claude("start; say \"$n\"; fail '\"result\":\"You have hit your limit\"'");
        let mut kept = kept(&stub, 9);
        for _ in 0..2 {
            assert_eq!(kept.ready().await, Ok(true));
            let error = ask(&mut kept).await.unwrap_err();
            assert_eq!(error.to_string(), "Claude Code error: You have hit your limit");
        }
        assert_eq!(stub.seen("pids").len(), 2);
        let unavailable = "Claude Code session is not available";
        assert_eq!(ask(&mut kept).await.unwrap_err().to_string(), unavailable);
    }
}
