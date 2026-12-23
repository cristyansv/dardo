//! What the planner and the safety gate ask of the app during one run.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use freefall_gate::{Action, Ask, AskedFor, Confirm, Reply, Verdict, is_password};
use freefall_instant::Last;
use freefall_kernel::{Frame, SessionClock};
use freefall_lines::{Area, Command, Element, Point, Verb, sent};
use freefall_planner::{Copied, Hands, Line, LineId, Marks, Posted, Ran, Report, moves_focus};
use freefall_protocol::brain::{self, CommandResult, InkDraw, InkShape, SafetyEvent, SafetyOutcome};
use freefall_protocol::{AxPlace, ElementRef, Label, Mode, NotDone, Say, WireCommand, WireImage, ev};
use futures_util::future::{LocalBoxFuture, ready};
use serde_json::Value;

use super::asked::Asked;
use super::client::{Client, TELLS_WITHIN};
use super::reported::name;
use super::terms::{Terms, is_app_name};
use super::trace::Trace;

/// How long an app may take to move the keys after a click, a Tab or a
/// shortcut, in seconds. Until then it says where they were.
const SETTLES: f64 = 0.04;
const INSPECT_SHOWS_MS: u64 = 1200;
const CLIPBOARD_NOTICE: &str = "I copied a picture to your clipboard. It replaced what you had copied before.";

pub struct RunHands {
    client: Rc<Client>,
    terms: Rc<Terms>,
    clock: SessionClock,
    asked: Rc<Asked>,
    trace: Trace,
    mode: Mode,
    /// The line whose turn it is.
    line: Cell<LineId>,
    written: RefCell<String>,
    /// The app showed where that line will act.
    previewed: Cell<bool>,
    /// The user knows that the clipboard is no longer theirs.
    told_clipboard: Cell<bool>,
}

impl RunHands {
    /// For a run in the mode the session is in now, and for what they `asked`.
    pub fn new(client: Rc<Client>, terms: Rc<Terms>, clock: SessionClock, asked: Rc<Asked>, trace: Trace) -> RunHands {
        RunHands {
            mode: terms.mode(),
            client,
            terms,
            clock,
            asked,
            trace,
            line: Cell::default(),
            written: RefCell::default(),
            previewed: Cell::default(),
            told_clipboard: Cell::default(),
        }
    }

    fn command(&self, line: Line) -> WireCommand {
        let Line { id, cmd, frame, .. } = line;
        let (written, reach) = sent(cmd, frame.height);
        WireCommand {
            cmd_id: name(id),
            line: written,
            frame_seq: Some(frame.seq as u32),
            mode: Some(self.mode),
            element: cmd.target().map(|target| ElementRef {
                table: target.list.clone(),
                n: target.number,
            }),
            ax_only: line.ax_only.then_some(true),
            sends: line.sends.then_some(true),
            image: line.picture.map(image),
            reach,
        }
    }

    /// Some lines show the user something, too.
    fn show(&self, cmd: &Command) {
        match &cmd.verb {
            Verb::Say(text) => self.say(text),
            &Verb::Inspect(Area { x, y, w, h }) => {
                let frame = InkDraw {
                    shape: InkShape::Rect,
                    x,
                    y,
                    w,
                    h,
                    ttl_ms: INSPECT_SHOWS_MS,
                };
                self.client.wire.tell(ev::INK_DRAW, &frame);
            }
            _ => {}
        }
    }

    fn say(&self, text: &str) {
        self.client.wire.tell(ev::SAY, &Say { text: text.into() });
        self.client.did(Last::said(self.clock.now()));
    }

    fn note_focus(&self, cmd: &Command, id: LineId) {
        if !moves_focus(cmd, self.terms.platform) {
            return;
        }
        let now = self.clock.now();
        self.client.reported.focus_moved(now, id);
        // Plain text stays in the field that it goes into.
        if cmd.typed().is_none_or(|text| text.contains(char::is_control)) {
            self.client.settles.set(now + SETTLES);
        }
    }
}

impl Hands for RunHands {
    fn report(&self) -> Report {
        self.client.reported.report(self.client.last_line())
    }

    fn under(&self, (x, y): Point, frame: &Frame) -> LocalBoxFuture<'static, Option<Arc<Element>>> {
        if !self.terms.can("ax.at") {
            return Box::pin(ready(None));
        }
        let client = self.client.clone();
        let frame_seq = frame.seq as u32;
        Box::pin(async move { client.under(AxPlace { x, y, frame_seq }).await.map(Arc::new) })
    }

    fn keys(&self) -> LocalBoxFuture<'static, Option<Arc<Element>>> {
        if !self.terms.can("ax.focus") {
            return Box::pin(ready(None));
        }
        let (client, clock) = (self.client.clone(), self.clock);
        Box::pin(async move { client.focused(clock, TELLS_WITHIN).await.map(Arc::new) })
    }

    fn knows(&self, reader: &str) -> bool {
        self.asked.knows(reader)
    }

    fn begin(&self, cmd: &Command, frame: &Frame) -> LineId {
        let id = self.client.begin_line();
        let acts = cmd.acts() && !matches!(cmd.verb, Verb::Copy(_)) && self.mode != Mode::Guide;
        let target = acts.then(|| place(cmd)).flatten();
        self.line.set(id);
        self.written.replace(cmd.to_string());
        self.previewed.set(target.is_some());
        let started = SafetyEvent {
            cmd_id: name(id),
            frame_seq: target.map(|_| frame.seq as u32),
            target,
            ..SafetyEvent::default()
        };
        self.client.wire.tell(ev::SAFETY_STARTED, &started);
        id
    }

    fn run<'a>(&'a self, line: Line<'a>) -> LocalBoxFuture<'a, Result<Ran, String>> {
        let (id, cmd) = (line.id, line.cmd);
        self.show(cmd);
        self.client.wire.show(Label::Working);
        let done = self.client.run(self.command(line));
        // From now on, in case nobody waits for the answer, and once more when
        // it is here.
        self.note_focus(cmd, id);
        Box::pin(async move {
            let result = done.await;
            self.note_focus(cmd, id);
            if !matches!(&result, Err(why) if NotDone::of(why) == Some(NotDone::StaleTarget)) {
                self.asked.ran();
            }
            let result = result?;
            if let Some(last) = Last::of(cmd, self.clock.now()) {
                self.client.did(last);
            }
            if matches!(cmd.verb, Verb::Copy(_)) && self.mode != Mode::DryRun && !self.told_clipboard.replace(true) {
                self.say(CLIPBOARD_NOTICE);
            }
            Ok(Ran {
                posted: Posted {
                    at: self.clock.now(),
                    client_at: Some(result.at).filter(|at| at.is_finite()),
                },
                opened: opened(&result)
                    .filter(|_| matches!(cmd.verb, Verb::Open(_) | Verb::Tab(_)) && self.mode == Mode::Drive),
                stepped_aside: observed(&result, "stepped_aside").is_some_and(|it| *it == true),
                stayed_behind: self.mode == Mode::Background
                    && observed(&result, "stayed_behind").is_some_and(|it| *it == true),
            })
        })
    }

    fn withdraw(&self, id: LineId) {
        if self.previewed.get() && self.line.get() == id {
            let withdrawn = SafetyEvent {
                cmd_id: name(id),
                withdrawn: Some(true),
                ..SafetyEvent::default()
            };
            self.client.wire.tell(ev::SAFETY_FINISHED, &withdrawn);
        }
    }

    fn clocks(&self, id: LineId, marks: &Marks) {
        self.client.wire.tell(ev::CLOCK_REPORT, &marks.report(name(id)));
    }
}

impl Confirm for RunHands {
    fn asked_for(&self) -> AskedFor {
        self.asked.cause().asked
    }

    fn reported_held(&self) -> Option<Vec<String>> {
        Some(self.client.reported.held())
    }

    fn decided(&self, cmd: &Command, verdict: &Verdict) {
        let writes = cmd.typed().is_some() || !cmd.keys().is_empty();
        if writes && verdict.target.as_deref().is_some_and(is_password) {
            self.trace.hides_words();
        }
        let finished = SafetyEvent {
            cmd_id: name(self.line.get()),
            risk: verdict.risk,
            outcome: Some(match verdict.action {
                Action::Allow => SafetyOutcome::Allow,
                Action::Confirm => SafetyOutcome::Confirm,
                Action::Deny => SafetyOutcome::Block,
            }),
            reason: Some(verdict.reason.clone()),
            ..SafetyEvent::default()
        };
        self.client.wire.tell(ev::SAFETY_FINISHED, &finished);
    }

    fn ask(&self, ask: Ask) -> LocalBoxFuture<'_, Reply> {
        Box::pin(async move {
            let (line, by_itself) = (format!("{}: {}", self.written.borrow(), ask.summary), ask.by_itself);
            let reply = match self.asked.has_let_go(&line) && by_itself {
                true => Reply::Yes,
                false => {
                    let since = self.clock.now();
                    let reply = self.client.confirm(self.line.get(), ask.summary, by_itself).await;
                    self.trace.waited(self.clock.now() - since);
                    reply
                }
            };
            self.asked.answered(&reply);
            if by_itself && reply == Reply::Yes {
                self.asked.lets_go(line);
            }
            reply
        })
    }

    fn app(&self) -> Option<String> {
        self.terms.app(&self.client.reported)
    }
}

fn image(copied: Copied) -> WireImage {
    WireImage {
        png: BASE64_STANDARD.encode(copied.png),
        width: Some(copied.width),
        height: Some(copied.height),
    }
}

/// Where a line acts.
fn place(cmd: &Command) -> Option<brain::Point> {
    let element = cmd.element().map(|element| element.area.center());
    let (x, y) = element.or(cmd.point())?;
    Some(brain::Point {
        x: x as f64,
        y: y as f64,
    })
}

/// The app that came to the front, by the name it shows.
fn opened(result: &CommandResult) -> Option<String> {
    let name = observed(result, "opened_app")?.as_str()?;
    is_app_name(name).then(|| name.to_owned())
}

fn observed<'a>(result: &'a CommandResult, what: &str) -> Option<&'a Value> {
    result.observed.as_ref()?.get(what)
}

#[cfg(test)]
mod tests {
    use std::iter;
    use std::time::Duration;

    use freefall_kernel::Config;
    use freefall_lines::Elements;
    use freefall_lines::testing::{element, line_in};
    use futures_util::FutureExt;
    use futures_util::future::join;
    use serde_json::{Value, json};
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
    use tokio::time::{Instant, sleep};

    use super::*;
    use crate::session::testing::event;
    use crate::session::wire::Wire;
    use freefall_kernel::connection::Message;

    struct World {
        hands: RunHands,
        client: Rc<Client>,
        app: UnboundedReceiver<Message>,
        frame: Rc<Frame>,
    }

    impl World {
        fn new(mode: &str) -> World {
            World::that_can(&[], mode)
        }

        fn that_can(capabilities: &[&str], mode: &str) -> World {
            let (out, app) = unbounded_channel();
            let clock = SessionClock::start();
            let client = Rc::new(Client::new(Rc::new(Wire::new("s".into(), clock, out))));
            let asked = json!({
                "mode": mode, "modes": ["dry-run", "background", "drive", "guide"], "drive_consent": true,
                "capabilities": capabilities,
            });
            let asked = serde_json::from_value(asked).unwrap();
            let terms = Terms::agree(asked, true, &Config::default()).unwrap();
            let mut frame = Frame::new(*b"a frame", 100, 80, 0.0);
            frame.seq = 5;
            World {
                hands: RunHands::new(client.clone(), Rc::new(terms), clock, Rc::default(), Trace::default()),
                client,
                app,
                frame: Rc::new(frame),
            }
        }

        /// Run a line that the app says it ran, and what it says it saw.
        fn run(&mut self, cmd: &Command, observed: Value) -> Result<Ran, String> {
            let id = self.hands.begin(cmd, &self.frame);
            let line = Line {
                id,
                cmd,
                frame: &self.frame,
                picture: None,
                ax_only: false,
                sends: false,
            };
            let done = self.hands.run(line);
            let result = json!({"cmd_id": name(id), "ok": true, "at": 4.0, "observed": observed});
            self.client
                .ran(serde_json::from_value(json!({"results": [result]})).unwrap());
            done.now_or_never().expect("the app has answered")
        }

        fn heard(&mut self) -> Vec<(String, Value)> {
            iter::from_fn(|| self.app.try_recv().ok()).map(event).collect()
        }

        fn heard_of(&mut self, event: &str) -> Vec<Value> {
            let events = self.heard();
            events
                .into_iter()
                .filter(|(kind, _)| kind == event)
                .map(|(_, data)| data)
                .collect()
        }
    }

    fn line(text: &str) -> Command {
        let (x, y, w, h) = (10, 20, 30, 11);
        let button = Element {
            area: Area { x, y, w, h },
            ..element("AXButton", "OK")
        };
        let elements = Elements {
            list: "t9".into(),
            rows: vec![(3, button.into())],
        };
        line_in(text, &elements)
    }

    #[tokio::test(start_paused = true)]
    async fn asks_what_is_at_a_place_only_an_app_that_can_tell() {
        let mut world = World::that_can(&["ax.at"], "drive");
        let there = world.hands.under((40, 60), &world.frame);
        let answer = async {
            tokio::task::yield_now().await;
            let query = world.heard_of("ax.query").remove(0);
            assert_eq!(query["at"], json!({"x": 40, "y": 60, "frame_seq": 5}));
            let button = json!({"role": "AXButton", "title": "OK\n\u{202e}", "x": 10, "y": 20, "w": 30, "h": 11});
            let result = json!({"query_id": query["query_id"], "elements": [button]});
            world.client.listed(serde_json::from_value(result).unwrap());
        };
        let (found, ()) = join(there, answer).await;
        assert_eq!(found.unwrap().title, "OK", "only its words");
        let there = world.hands.under((40, 60), &world.frame);
        assert_eq!(there.await, None, "it does not answer");
        world.heard();
        let mut silent = World::new("drive");
        assert_eq!(silent.hands.under((40, 60), &silent.frame).await, None);
        assert!(silent.heard().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn asks_what_has_the_keys_once_a_line_has_moved_them() {
        for (text, waits_ms) in [
            ("press cmd+n", 40),
            ("click 40 60", 40),
            ("type \"a\\tb\"", 40),
            ("type \"ab\"", 0),
            ("scroll 40 60 0 5", 0),
        ] {
            let mut world = World::that_can(&["ax.focus"], "drive");
            world.run(&line(text), json!(null)).unwrap();
            world.heard();
            let (keys, start) = (world.hands.keys(), Instant::now());
            let answer = async {
                let query = loop {
                    match world.heard_of("ax.query").pop() {
                        Some(query) => break query,
                        None => sleep(Duration::from_millis(1)).await,
                    }
                };
                assert_eq!(query["focus"], json!(true));
                let field = json!({
                    "role": "AXTextArea", "title": "Note", "app": "com.apple.Notes", "x": 0, "y": 0, "w": 0, "h": 0,
                });
                let result = json!({"query_id": query["query_id"], "elements": [field]});
                world.client.listed(serde_json::from_value(result).unwrap());
                start.elapsed().as_millis()
            };
            let (found, waited) = join(keys, answer).await;
            assert_eq!(found.unwrap().app(), Some("com.apple.Notes"));
            assert!((waits_ms..waits_ms + 5).contains(&waited), "{text}: {waited}");
        }
    }

    #[tokio::test]
    async fn asks_nothing_that_nobody_can_tell() {
        let mut silent = World::new("drive");
        assert_eq!(silent.hands.keys().await, None);
        assert!(silent.heard().is_empty());
    }

    #[tokio::test]
    async fn the_app_hears_where_a_line_acts_and_then_the_line() {
        let mut world = World::new("drive");
        let ran = world.run(&line("click 40 60"), json!(null)).unwrap();
        assert_eq!((ran.posted.client_at, ran.opened), (Some(4.0), None));
        let events = world.heard();
        let started = json!({"cmd_id": "c_000000000001", "frame_seq": 5, "target": {"x": 40.0, "y": 60.0}});
        assert_eq!(events[0], ("computer.safety.started".into(), started));
        assert_eq!(events[1].1["label"], "Working");
        assert_eq!(
            events[2].1["cmds"][0],
            json!({"cmd_id": "c_000000000001", "line": "click 40 60", "frame_seq": 5, "mode": "drive"})
        );
    }

    #[tokio::test]
    async fn a_scroll_says_how_far_in_pixels_and_in_pages() {
        let mut world = World::new("drive");
        world.run(&line("scroll 40 60 down 3"), json!(null)).unwrap();
        world.run(&line("scroll 40 60 0 300"), json!(null)).unwrap();
        let sent = world.heard_of("computer.commands");
        let told = |i: usize| (sent[i]["cmds"][0]["line"].clone(), sent[i]["cmds"][0]["reach"].clone());
        assert_eq!(told(0), (json!("scroll 40 60 0 168"), json!("down 3")));
        assert_eq!(told(1), (json!("scroll 40 60 0 300"), json!(null)));
    }

    #[tokio::test]
    async fn an_element_goes_with_the_table_it_is_from() {
        let mut world = World::new("drive");
        world.run(&line("press #3"), json!(null)).unwrap();
        let heard = world.heard();
        assert_eq!(heard[0].1["target"], json!({"x": 25.0, "y": 25.0}));
        assert_eq!(heard[2].1["cmds"][0]["element"], json!({"table": "t9", "n": 3}));
    }

    #[tokio::test]
    async fn only_a_line_that_acts_shows_where() {
        for (mode, text, shown) in [
            ("drive", "click 40 60", true),
            ("guide", "click 40 60", false),
            ("drive", "press tab", false),
            ("drive", "copy 1 2 30 40", false),
        ] {
            let mut world = World::new(mode);
            let id = world.hands.begin(&line(text), &world.frame);
            assert_eq!(
                world.heard_of("computer.safety.started")[0].get("target").is_some(),
                shown,
                "{mode} {text}"
            );
            world.hands.withdraw(id);
            assert_eq!(
                world.heard_of("computer.safety.finished").len(),
                usize::from(shown),
                "{mode} {text}"
            );
        }
    }

    #[tokio::test]
    async fn the_app_hears_what_the_gate_decided() {
        let mut world = World::new("drive");
        let cmd = line("press cmd+q");
        world.hands.begin(&cmd, &world.frame);
        world.hands.decided(&cmd, &Verdict::deny("not that"));
        world.hands.decided(&cmd, &Verdict::allow(""));
        let finished = world.heard_of("computer.safety.finished");
        assert_eq!(
            finished[0],
            json!({"cmd_id": "c_000000000001", "outcome": "block", "reason": "not that"})
        );
        assert_eq!(finished[1]["outcome"], "allow");
    }

    #[tokio::test]
    async fn the_user_hears_and_sees_what_is_for_them() {
        let mut world = World::new("drive");
        world.run(&line("say \"here it is\""), json!(null)).unwrap();
        world.run(&line("inspect 1 2 30 40"), json!(null)).unwrap();
        for _ in 0..2 {
            world.run(&line("copy 1 2 30 40"), json!(null)).unwrap();
        }
        let events = world.heard();
        let of = |kind: &str| {
            events
                .iter()
                .filter(|(k, _)| k == kind)
                .map(|(_, data)| data)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            of("say"),
            [&json!({"text": "here it is"}), &json!({"text": CLIPBOARD_NOTICE})]
        );
        let looked = json!({"shape": "rect", "x": 1, "y": 2, "w": 30, "h": 40, "ttl_ms": INSPECT_SHOWS_MS});
        assert_eq!(of("ink.draw"), [&looked]);
    }

    #[tokio::test]
    async fn an_app_that_opened_counts_in_drive_only() {
        for (mode, text, observed, opened) in [
            ("drive", "open Notes", json!({"opened_app": "Notas"}), Some("Notas")),
            ("drive", "tab \"Ana\"", json!({"opened_app": "Notas"}), Some("Notas")),
            ("dry-run", "open Notes", json!({"opened_app": "Notas"}), None),
            ("drive", "press tab", json!({"opened_app": "Notas"}), None),
            ("drive", "open Notes", json!({"opened_app": "a\nb"}), None),
            ("drive", "open Notes", json!(null), None),
        ] {
            let ran = World::new(mode).run(&line(text), observed).unwrap();
            assert_eq!(ran.opened.as_deref(), opened, "{mode} {text}");
        }
    }

    #[tokio::test]
    async fn the_app_says_when_a_window_of_its_own_was_in_the_way() {
        for (observed, stepped_aside) in [
            (json!({"stepped_aside": true}), true),
            (json!({"stepped_aside": "yes"}), false),
            (json!({"unread": true}), false),
            (json!(null), false),
        ] {
            let ran = World::new("drive").run(&line("press return"), observed).unwrap();
            assert_eq!(ran.stepped_aside, stepped_aside);
        }
    }

    #[tokio::test]
    async fn the_app_says_when_what_it_opened_stays_behind() {
        for (mode, observed, stayed_behind) in [
            ("background", json!({"stayed_behind": true}), true),
            ("background", json!(null), false),
            ("drive", json!({"stayed_behind": true}), false),
        ] {
            let ran = World::new(mode).run(&line("open \"Notes\""), observed).unwrap();
            assert_eq!(ran.stayed_behind, stayed_behind, "{mode}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn focus_may_move_from_the_moment_a_line_is_posted() {
        let world = World::new("drive");
        let focused = || {
            let state = json!({"held": [], "pointer": {"x": 0, "y": 0}, "ax_focus": {"role": "AXTextField", "title": "", "after_cmd": name(1)}});
            world
                .client
                .reported
                .update(world.hands.clock.now(), serde_json::from_value(state).unwrap());
            world.hands.report().focus.is_some()
        };
        tokio::time::advance(std::time::Duration::from_secs(5)).await;
        let cmd = line("click 40 60");
        let id = world.hands.begin(&cmd, &world.frame);
        assert!(focused(), "nothing moved it yet");
        let line = Line {
            id,
            cmd: &cmd,
            frame: &world.frame,
            picture: None,
            ax_only: false,
            sends: false,
        };
        drop(world.hands.run(line));
        assert!(!focused());
        tokio::time::advance(std::time::Duration::from_secs(2)).await;
        assert!(focused());
    }
}
