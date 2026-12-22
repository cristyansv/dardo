//! The model's side of the conversation. It is told what was said and shown
//! the screen, and what it asks for is done while it is still writing.

use std::cell::RefCell;
use std::convert::Infallible;
use std::future::pending;
use std::rc::Rc;

use freefall_kernel::{Conversation, Frame, ModelError, SessionClock, StreamTiming};
use freefall_lines::commands::quote;
use freefall_lines::draw::MAX_ANSWER;
use freefall_pycompat::text::{is_printable_char, prefix};
use futures_util::StreamExt;
use futures_util::future::try_join;
use futures_util::stream::{LocalBoxStream, iter};
use serde_json::{Value, json};
use tokio::sync::SetOnce;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::eyes::Eyes;
use crate::history::History;
use crate::reply::{Line, Lines};
use crate::tools::{AFTER_A_FAILURE, Call, Tools};

/// Replies to one request.
const MAX_STEPS: usize = 8;
/// Calls of one reply.
const MAX_CALLS: usize = 4;
/// Of a result, in characters.
const MAX_RESULT: usize = 1200;
const MAX_PROBLEM: usize = 240;
/// A longer answer, or one of several lines, goes on a card. The bubble shows
/// four short lines for a few seconds.
const LONG: usize = 90;

pub struct Mind {
    pub model: Box<dyn Conversation>,
    pub history: History,
    tools: Tools,
    eyes: Eyes,
    clock: SessionClock,
    /// The reply under way.
    reply: RefCell<Reply>,
}

#[derive(Debug, Default)]
struct Reply {
    written: String,
    /// The tool of each call, and what came of it, if anything did yet.
    calls: Vec<(String, Option<Value>)>,
    /// For the user.
    words: Vec<String>,
    /// Nothing is for the user: what was said was not for the model.
    silent: bool,
    /// The calls finish the request, and then it says this.
    done: Option<String>,
}

/// Why a reply was not read to its end.
enum Halt {
    /// It needs the screen as it is now. Its calls did not run, because of
    /// this.
    Look(&'static str),
    Failed(ModelError),
}

/// What one reply may do.
struct Limits<'a> {
    /// The screenshot it was sent.
    shown: Option<&'a Rc<Frame>>,
    /// It was sent none, and may ask for one.
    may_look: bool,
    /// What it points at may have changed since the screenshot.
    recheck: bool,
    /// Set once the user has finished talking. Nothing runs or shows before.
    sure: &'a SetOnce<()>,
}

impl Mind {
    pub fn new(model: Box<dyn Conversation>, tools: Tools, eyes: Eyes, clock: SessionClock) -> Mind {
        Mind {
            model,
            history: History::default(),
            tools,
            eyes,
            clock,
            reply: RefCell::default(),
        }
    }

    /// Have the model ready for the next words, for as long as there are none.
    pub async fn rest(&mut self) -> Infallible {
        // Whoever asks it next gets the problem.
        let _ = self.model.ready().await;
        pending().await
    }

    /// Answer what the history has for the model, until there is nothing left
    /// to do. `look`: with the screen from the start.
    pub async fn answer(&mut self, look: bool, sure: &SetOnce<()>) {
        if let Err(problem) = self.steps(look, sure).await {
            sure.wait().await;
            let problem = problem.to_string();
            let problem = problem.split_whitespace().collect::<Vec<_>>().join(" ");
            self.tools.say(prefix(&problem, MAX_PROBLEM));
        }
    }

    async fn steps(&mut self, mut look: bool, sure: &SetOnce<()>) -> Result<(), ModelError> {
        let (mut acted, mut recheck) = (None, true);
        for _ in 0..MAX_STEPS {
            let frame = match acted.take() {
                Some(t) => self.eyes.look_after(t).await,
                None if look => self.eyes.look(),
                None => None,
            };
            let limits = Limits {
                shown: frame.as_ref(),
                may_look: !look,
                recheck,
                sure,
            };
            match self.step(limits).await {
                Ok(last_act) => acted = last_act,
                Err(Halt::Look(why)) => {
                    self.close(why);
                    (look, recheck) = (true, false);
                    continue;
                }
                Err(Halt::Failed(problem)) => {
                    self.close("not run: the reply broke off");
                    return Err(problem);
                }
            }
            sure.wait().await;
            let mut reply = self.close("");
            if reply.finishes() {
                reply.words.extend(reply.done.filter(|words| !words.is_empty()));
                if !reply.silent {
                    self.show(&reply.words.join("\n")).await;
                }
                return Ok(());
            }
            if !reply.words.is_empty() {
                self.tools.say(&reply.words.join("\n"));
            }
            (look, recheck) = (true, true);
        }
        self.tools.say(&format!("Stopped after {MAX_STEPS} steps."));
        Ok(())
    }

    /// One reply, and its calls. The answer is when the last action ended.
    async fn step(&mut self, limits: Limits<'_>) -> Result<Option<f64>, Halt> {
        let remembers_nothing = self.model.ready().await.map_err(Halt::Failed)?;
        let news = self.history.next_message(remembers_nothing);
        let message = format!("{news}\n\n{}", self.about_the_screen(&limits));
        let timing = StreamTiming::start();
        let stream = self.model.ask(
            message.trim_start(),
            limits.shown.map(std::slice::from_ref).unwrap_or(&[]),
            &timing,
        );
        let (calls, queue) = unbounded_channel();
        let reading = read(stream, &limits, &self.reply, calls);
        let running = run(queue, &limits, &self.reply, &self.tools, &self.eyes, &self.clock);
        try_join(reading, running).await.map(|((), acted)| acted)
    }

    fn about_the_screen(&self, limits: &Limits<'_>) -> String {
        match limits.shown {
            Some(frame) => format!(
                "[A screenshot of the screen as it is now is attached; it is {}x{} pixels.]",
                frame.width, frame.height
            ),
            None if limits.may_look => "[No screenshot is attached. Reply LOOK if you need to see the screen.]".into(),
            None => format!("[The screen cannot be shown now: {}.]", self.eyes.why_not()),
        }
    }

    /// The work was dropped where it was. `why`: for the model.
    pub fn break_off(&mut self, why: &str) {
        self.close(why);
    }

    /// The reply is over: it and what came of it are history. `why`: what to
    /// say of the calls that did not run to their end.
    fn close(&mut self, why: &str) -> Reply {
        let mut reply = self.reply.take();
        if reply.written.is_empty() {
            return reply;
        }
        self.history.wrote(&reply.written);
        for (tool, result) in &mut reply.calls {
            let result = result.get_or_insert_with(|| refused(why));
            self.history.tell(format!(
                "[result of {tool}] {}",
                prefix(&result.to_string(), MAX_RESULT)
            ));
        }
        reply
    }

    /// The last words of an answer.
    async fn show(&self, words: &str) {
        if words.chars().count() > LONG || words.contains('\n') {
            let text: String = prefix(words, MAX_ANSWER)
                .chars()
                .filter(|&c| is_printable_char(c) || c == '\n' || c == '\t')
                .collect();
            let lines = vec![format!("answer {}", quote(&text))];
            // A client that does not draw shows what fits in the bubble.
            if went_well(&self.tools.run(&Call::Draw { lines }).await) {
                return;
            }
        }
        if !words.is_empty() {
            self.tools.say(words);
        }
    }
}

impl Reply {
    /// Nothing is left to do for the request.
    fn finishes(&self) -> bool {
        let all_went_well = self
            .calls
            .iter()
            .all(|(_, result)| result.as_ref().is_some_and(went_well));
        self.calls.is_empty() || self.done.is_some() && all_went_well
    }
}

/// Read a reply to its end. Its calls go out as soon as each is written.
async fn read(
    pieces: LocalBoxStream<'_, Result<String, ModelError>>,
    limits: &Limits<'_>,
    reply: &RefCell<Reply>,
    calls: UnboundedSender<Result<Call, String>>,
) -> Result<(), Halt> {
    let mut lines = Lines::default();
    // The last line may have no end.
    let mut pieces = pieces.chain(iter([Ok("\n".to_owned())]));
    while let Some(piece) = pieces.next().await {
        let piece = piece.map_err(Halt::Failed)?;
        let mut reply = reply.borrow_mut();
        reply.written.push_str(&piece);
        for line in lines.feed(&piece) {
            match line {
                Line::Tool(tool, call) => {
                    reply.calls.push((tool, None));
                    let blind = limits.shown.is_none() && call.as_ref().is_ok_and(|call| !call.points().is_empty());
                    let call = match call {
                        _ if blind && limits.may_look && reply.calls.len() == 1 => {
                            return Err(Halt::Look("not run: you had no screenshot to point in. Here it is."));
                        }
                        _ if blind => Err("not run: you have no screenshot to point in".into()),
                        _ if reply.calls.len() > MAX_CALLS => {
                            Err(format!("not run: at most {MAX_CALLS} calls in one reply"))
                        }
                        call => call,
                    };
                    // Nobody takes it when the running of calls was halted.
                    let _ = calls.send(call);
                }
                Line::Look if limits.may_look && reply.calls.is_empty() => return Err(Halt::Look("")),
                Line::Look => {}
                Line::Silent => reply.silent = true,
                Line::Done(words) => reply.done = Some(words),
                Line::Said(words) => reply.words.push(words),
            }
        }
    }
    Ok(())
}

/// Run the calls one after another, once the user has finished talking.
async fn run(
    mut calls: UnboundedReceiver<Result<Call, String>>,
    limits: &Limits<'_>,
    reply: &RefCell<Reply>,
    tools: &Tools,
    eyes: &Eyes,
    clock: &SessionClock,
) -> Result<Option<f64>, Halt> {
    let mut to_recheck = limits.shown.filter(|_| limits.recheck);
    let (mut acted, mut stuck) = (None, false);
    let mut n = 0;
    while let Some(call) = calls.recv().await {
        limits.sure.wait().await;
        let points = call.as_ref().map(Call::points).unwrap_or_default();
        if let Some(shown) = to_recheck.filter(|_| !points.is_empty()) {
            if eyes.moved(shown, points).await {
                return Err(Halt::Look(
                    "not run: the screen changed after that screenshot. Here it is now.",
                ));
            }
            to_recheck = None;
        }
        let on_screen = matches!(call, Ok(Call::Act { .. } | Call::Draw { .. }));
        let result = match &call {
            Err(why) => refused(why),
            Ok(_) if on_screen && stuck => refused(AFTER_A_FAILURE),
            Ok(call) => tools.run(call).await,
        };
        if matches!(call, Ok(Call::Act { .. })) {
            acted = Some(clock.now());
        }
        stuck |= on_screen && !went_well(&result);
        reply.borrow_mut().calls[n].1 = Some(result);
        n += 1;
    }
    Ok(acted)
}

fn went_well(result: &Value) -> bool {
    result["ok"] == true
}

fn refused(why: &str) -> Value {
    json!({"ok": false, "error": why})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desk::News;
    use crate::testing::{World, button};
    use freefall_kernel::testing::{Reply as Script, ScriptedModel};
    use freefall_planner::How;
    use std::time::Duration;
    use tokio::time::{Instant, sleep, timeout};

    const LOOK: &str = "[A screenshot of the screen as it is now is attached; it is 320x240 pixels.]";
    const NO_LOOK: &str = "[No screenshot is attached. Reply LOOK if you need to see the screen.]";

    fn mind(world: &World, model: &Rc<ScriptedModel>) -> Mind {
        let tools = world.tools(unbounded_channel().0);
        Mind::new(Box::new(model.clone()), tools, world.eyes(), SessionClock::start())
    }

    /// The user said `words`, and has finished.
    async fn answer(world: &World, model: &Rc<ScriptedModel>, words: &str, look: bool) {
        let mut mind = mind(world, model);
        mind.history.tell(words);
        mind.answer(look, &SetOnce::new_with(Some(()))).await;
    }

    fn says(words: &str) -> News {
        News::Says(words.into())
    }

    #[tokio::test(start_paused = true)]
    async fn acts_and_closes_without_a_second_reply() {
        let world = World::new();
        let model = ScriptedModel::new(["TOOL act {\"lines\": [\"click 100 50\", \"press enter\"]}\nDONE Done."]);
        answer(&world, &model, "press accept", true).await;
        assert_eq!(*world.desk.lines.borrow(), ["click 100 50", "press enter"]);
        assert_eq!(*world.desk.news.borrow(), [says("Done.")]);
        assert_eq!((model.turns(), model.sent.borrow()[0].images), (1, 1));
        assert_eq!(model.prompt(0), format!("press accept\n\n{LOOK}"));
    }

    #[tokio::test(start_paused = true)]
    async fn looks_at_the_result_when_more_depends_on_it() {
        let world = World::new();
        let model = ScriptedModel::new(["TOOL act {\"lines\": \"click 100 50\"}", "It is open now."]);
        let start = Instant::now();
        answer(&world, &model, "open the mail", true).await;
        assert_eq!(*world.desk.news.borrow(), [says("It is open now.")]);
        assert_eq!(
            model.prompt(1),
            format!("[result of act] {{\"done\":[\"click 100 50 (ok)\"],\"ok\":true}}\n\n{LOOK}")
        );
        assert_eq!(start.elapsed().as_millis(), 450, "the screen had its time to react");
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_call_gets_another_reply_even_after_done() {
        let world = World::new();
        world.desk.ends.borrow_mut().push_back(Ok(How::Denied("no".into())));
        let model = ScriptedModel::new([
            "TOOL act {\"lines\": [\"click 1 1\"]}\nTOOL act {\"lines\": [\"click 2 2\"]}\nTOOL say {\"text\": \"mm\"}\nDONE \
             Hecho.",
            "I could not.",
        ]);
        answer(&world, &model, "delete everything", true).await;
        assert_eq!(
            *world.desk.lines.borrow(),
            ["click 1 1"],
            "what was to follow does not run"
        );
        assert_eq!(*world.desk.news.borrow(), [says("mm"), says("I could not.")]);
        let told = model.prompt(1);
        assert!(told.contains("click 1 1 (denied: no)"), "{told}");
        assert!(told.contains("not run: the one before it did not finish"), "{told}");
    }

    #[tokio::test(start_paused = true)]
    async fn gets_the_screen_when_it_asks_or_points_without_one() {
        for first in ["LOOK", "TOOL act {\"lines\": [\"click 5 5\"]}\nDONE"] {
            let world = World::new();
            let model = ScriptedModel::new([first, "TOOL act {\"lines\": [\"click 100 50\"]}\nDONE"]);
            answer(&world, &model, "go ahead", false).await;
            assert_eq!(model.prompt(0), format!("go ahead\n\n{NO_LOOK}"));
            assert!(model.prompt(1).ends_with(LOOK));
            assert_eq!(*world.desk.lines.borrow(), ["click 100 50"], "{first}");
        }
        // It may name what it wants without having seen it.
        let world = World::new();
        world.desk.shows([button("Send", 100, 40)]);
        let model = ScriptedModel::new(["TOOL act {\"lines\": [\"click @'Send'\"]}\nDONE"]);
        answer(&world, &model, "press send", false).await;
        assert_eq!(
            (&*world.desk.lines.borrow(), model.turns()),
            (&vec!["click 120 50".into()], 1)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn says_so_when_there_is_nothing_to_see() {
        let world = World::new();
        world.hold.report(Some("a password field".into()));
        let model = ScriptedModel::new([
            "LOOK",
            "TOOL act {\"lines\": [\"click 5 5\"]}\nDONE",
            "I cannot see the screen.",
        ]);
        answer(&world, &model, "go ahead", false).await;
        assert_eq!(model.prompt(1), "[The screen cannot be shown now: a password field.]");
        assert!(model.prompt(2).contains("you have no screenshot to point in"));
        assert!(model.sent.borrow().iter().all(|sent| sent.images == 0));
        assert!(world.desk.lines.borrow().is_empty());
        assert_eq!(*world.desk.news.borrow(), [says("I cannot see the screen.")]);
    }

    #[tokio::test]
    async fn points_again_when_the_screen_changed_there() {
        let world = World::new();
        let slow = Script {
            before_first: Duration::from_millis(30),
            ..Script::from("TOOL act {\"lines\": [\"click 100 100\"]}\nDONE")
        };
        let model = ScriptedModel::new([slow.clone(), "TOOL act {\"lines\": [\"click 9 9\"]}\nDONE".into()]);
        let changes = async {
            sleep(Duration::from_millis(10)).await;
            world.push_screen(1.0, Some((90, 90)));
        };
        futures_util::future::join(answer(&world, &model, "press accept", true), changes).await;
        assert_eq!(*world.desk.lines.borrow(), ["click 9 9"]);
        assert!(model.prompt(1).contains("the screen changed after that screenshot"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_call_runs_while_the_rest_is_still_written() {
        let world = World::new();
        let model = ScriptedModel::new([Script {
            deltas: vec!["TOOL act {\"lines\": [\"press tab\"]}\n".into(), "DONE Done.".into()],
            between: Duration::from_secs(5),
            ..Script::default()
        }]);
        let early = timeout(
            Duration::from_secs(1),
            answer(&world, &model, "go to the next one", false),
        )
        .await;
        assert!(early.is_err());
        assert_eq!(*world.desk.lines.borrow(), ["press tab"]);
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_runs_or_shows_until_the_user_has_finished() {
        let world = World::new();
        for reply in ["TOOL act {\"lines\": [\"press tab\"]}\nDONE", "It is three.", ""] {
            let model = match reply {
                "" => ScriptedModel::new([Script::from(ModelError::other("no network"))]),
                reply => ScriptedModel::new([Script::from(reply)]),
            };
            let mut mind = mind(&world, &model);
            mind.history.tell("hello");
            let sure = SetOnce::new();
            {
                let mut work = std::pin::pin!(mind.answer(false, &sure));
                assert!(timeout(Duration::from_secs(9), work.as_mut()).await.is_err());
                assert!(world.desk.lines.borrow().is_empty() && world.desk.news.borrow().is_empty());
                sure.set(()).unwrap();
                work.await;
            }
            let (lines, news) = (world.desk.lines.take(), world.desk.news.take());
            assert_eq!(lines.len() + news.len(), 1, "{lines:?} {news:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn silence_is_not_shown_and_a_problem_is() {
        let world = World::new();
        let model = ScriptedModel::new(["SILENT\n(They talk to somebody else.)"]);
        answer(&world, &model, "and then I told her", false).await;
        assert!(world.desk.news.borrow().is_empty());
        let model = ScriptedModel::new([ModelError::other(format!("no\n  credit{}", ".".repeat(300)))]);
        answer(&world, &model, "hello", false).await;
        let news = world.desk.news.take();
        let [News::Says(problem)] = &news[..] else {
            panic!("{news:?}")
        };
        assert!(problem.starts_with("no credit..") && problem.len() == MAX_PROBLEM);
    }

    #[tokio::test(start_paused = true)]
    async fn a_long_answer_goes_on_a_card() {
        let world = World::new();
        let long = "A sentence with \"quotes\" that the bubble has no room for. ".repeat(4);
        for reply in [long.as_str(), "One.\nTwo."] {
            let model = ScriptedModel::new([reply]);
            answer(&world, &model, "tell me", false).await;
            let lines = world.desk.lines.take();
            assert_eq!(lines, [format!("answer {}", quote(reply.trim()))]);
        }
        assert!(world.desk.news.borrow().is_empty());
        // A client that cannot draw it shows the start.
        world
            .desk
            .ends
            .borrow_mut()
            .push_back(Ok(How::Skipped("not drawn".into())));
        answer(&world, &ScriptedModel::new([long.as_str()]), "tell me", false).await;
        assert_eq!(*world.desk.news.borrow(), [says(long.trim())]);
    }

    #[tokio::test(start_paused = true)]
    async fn stops_after_many_replies_and_many_calls() {
        let world = World::new();
        let again = "TOOL say {\"text\": \"a\"}\n".repeat(MAX_CALLS + 1);
        let model = ScriptedModel::new([again.as_str(); 20]);
        answer(&world, &model, "go on", false).await;
        assert_eq!(model.turns(), MAX_STEPS);
        assert!(model.prompt(1).contains("at most 4 calls in one reply"));
        let news = world.desk.news.take();
        assert_eq!(news.len(), MAX_STEPS * MAX_CALLS + 1);
        assert_eq!(news.last(), Some(&says("Stopped after 8 steps.")));
    }

    #[tokio::test(start_paused = true)]
    async fn remembers_what_was_broken_off() {
        let world = World::new();
        world.desk.takes.set(Duration::from_secs(5));
        let model = ScriptedModel::new([
            "TOOL say {\"text\": \"on it\"}\nTOOL act {\"lines\": [\"press tab\"]}\nTOOL act {\"lines\": [\"press enter\"]}\nDONE",
            "SILENT",
        ]);
        let mut mind = mind(&world, &model);
        mind.history.tell("fill in the form");
        let sure = SetOnce::new_with(Some(()));
        assert!(
            timeout(Duration::from_secs(1), mind.answer(false, &sure))
                .await
                .is_err()
        );
        assert!(!world.desk.is_acting(), "the turn was given back");
        mind.break_off("stopped by the user");
        mind.answer(false, &sure).await;
        assert_eq!(
            model.prompt(1),
            format!(
                "[result of say] {{\"ok\":true}}\n\n[result of act] {{\"error\":\"stopped by the \
                 user\",\"ok\":false}}\n\n[result of act] {{\"error\":\"stopped by the user\",\"ok\":false}}\n\n{NO_LOOK}"
            )
        );
        assert_eq!(*world.desk.lines.borrow(), ["press tab"]);
    }
}
