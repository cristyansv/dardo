//! What the planner and the safety gate ask of the app during one run.

use std::cell::Cell;
use std::rc::Rc;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use freefall_gate::{Action, Ask, Confirm, Verdict};
use freefall_instant::Scrolled;
use freefall_kernel::{Frame, SessionClock};
use freefall_lines::Command;
use freefall_lines::commands::is_coord_verb;
use freefall_lines::elements::clean_element;
use freefall_picture::Picture;
use freefall_planner::{Hands, Line, LineId, Marks, Point, Posted, Ran, Report, moves_focus};
use freefall_protocol::brain::{CommandResult, InkDraw, InkShape, SafetyEvent, SafetyOutcome};
use freefall_protocol::{AxPlace, ElementRef, Label, Mode, Say, Target, WireCommand, WireImage, ev};
use freefall_pycompat::text::is_printable;
use futures_util::future::{LocalBoxFuture, ready};
use serde_json::Value;

use super::client::Client;
use super::reported::name;
use super::terms::Terms;

pub const INK: &str = "#4285ff";
const INSPECT_SHOWS_MS: u64 = 1200;
const MAX_APP_NAME: usize = 256;
const CLIPBOARD_NOTICE: &str = "I copied a picture to your clipboard. It replaced what you had copied before.";

pub struct RunHands {
    client: Rc<Client>,
    terms: Rc<Terms>,
    clock: SessionClock,
    mode: Mode,
    /// The line whose turn it is.
    line: Cell<LineId>,
    /// The app showed where that line will act.
    previewed: Cell<bool>,
    /// The user knows that the clipboard is no longer theirs.
    told_clipboard: Cell<bool>,
}

impl RunHands {
    /// For a run in the mode the session is in now.
    pub fn new(client: Rc<Client>, terms: Rc<Terms>, clock: SessionClock) -> RunHands {
        RunHands {
            mode: terms.mode(),
            client,
            terms,
            clock,
            line: Cell::default(),
            previewed: Cell::default(),
            told_clipboard: Cell::default(),
        }
    }

    fn command(&self, line: Line) -> WireCommand {
        let Line { id, cmd, frame, .. } = line;
        let seq = Some(frame.seq as u32);
        WireCommand {
            cmd_id: name(id),
            line: cmd.raw.clone(),
            seq,
            frame_seq: seq,
            mode: Some(self.mode),
            target: self.target(cmd, frame),
            element: element(cmd),
            ax_only: line.ax_only.then_some(true),
            image: line.picture.map(|picture| image(&picture)),
        }
    }

    /// Where a line acts.
    fn target(&self, cmd: &Command, frame: &Frame) -> Option<Target> {
        let (x, y) = if cmd.refers_to_element() {
            centre(cmd.element()?)?
        } else if is_coord_verb(&cmd.verb) {
            cmd.point()?
        } else {
            return None;
        };
        let display = frame.details().as_ref().and_then(|details| details.display);
        Some(Target {
            x: x as f64,
            y: y as f64,
            display: Some(display.unwrap_or(self.terms.first_display())),
        })
    }

    /// Some lines show the user something, too.
    fn show(&self, cmd: &Command) {
        match cmd.verb.as_str() {
            "say" => self.say(cmd.text()),
            "inspect" => {
                let frame = InkDraw {
                    shape: InkShape::Rect,
                    params: cmd.args.clone(),
                    color: Some(INK.into()),
                    ttl_ms: Some(INSPECT_SHOWS_MS),
                };
                self.client.wire.tell(ev::INK_DRAW, &frame);
            }
            _ => {}
        }
    }

    fn say(&self, text: &str) {
        self.client.wire.tell(ev::SAY, &Say { text: text.into() });
    }

    fn note_focus(&self, cmd: &Command, id: LineId) {
        if moves_focus(cmd, self.terms.platform) {
            self.client.reported.focus_moved(self.clock.now(), id);
        }
    }
}

impl Hands for RunHands {
    fn report(&self) -> Report {
        self.client
            .reported
            .report(self.client.last_line(), self.terms.clicks_keep_app())
    }

    fn under(&self, (x, y): Point, frame: &Frame) -> LocalBoxFuture<'static, Option<Value>> {
        if !self.terms.can("ax.at") {
            return Box::pin(ready(None));
        }
        let client = self.client.clone();
        let frame_seq = frame.seq as u32;
        Box::pin(async move {
            let found = client.under(AxPlace { x, y, frame_seq }).await?;
            let found = serde_json::to_value(found).ok()?;
            clean_element(found.as_object()?).map(Value::Object)
        })
    }

    fn begin(&self, cmd: &Command, frame: &Frame) -> LineId {
        let id = self.client.begin_line();
        let acts = cmd.is_mutating() && cmd.verb != "copy" && self.mode != Mode::Guide;
        let target = acts.then(|| self.target(cmd, frame)).flatten();
        self.line.set(id);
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
            let result = result?;
            if cmd.verb == "scroll" {
                let (at, dx, dy) = (self.clock.now(), cmd.int("dx"), cmd.int("dy"));
                self.client.last_scroll.set(Some(Scrolled { at, dx, dy }));
            }
            if cmd.verb == "copy" && self.mode != Mode::DryRun && !self.told_clipboard.replace(true) {
                self.say(CLIPBOARD_NOTICE);
            }
            Ok(Ran {
                posted: Posted {
                    at: self.clock.now(),
                    client_at: Some(result.at).filter(|at| at.is_finite()),
                },
                opened: opened(&result).filter(|_| cmd.verb == "open" && self.mode == Mode::Drive),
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
    fn reported_held(&self) -> Option<Vec<String>> {
        Some(self.client.reported.held())
    }

    fn decided(&self, _: &Command, verdict: &Verdict) {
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

    fn ask(&self, ask: Ask) -> LocalBoxFuture<'_, bool> {
        Box::pin(self.client.confirm(self.line.get(), ask.summary))
    }
}

/// The app looks the element up in its own table and reads it again.
fn element(cmd: &Command) -> Option<ElementRef> {
    let table = cmd.args.get("table")?.as_str()?.to_owned();
    let n = u32::try_from(cmd.int("el")).ok()?;
    cmd.refers_to_element().then_some(ElementRef { table, n })
}

fn centre(element: &Value) -> Option<(i64, i64)> {
    let at = |key: &str| element.get(key).and_then(Value::as_i64);
    Some((at("x")? + at("w")? / 2, at("y")? + at("h")? / 2))
}

fn image(picture: &Picture) -> WireImage {
    WireImage {
        png: BASE64_STANDARD.encode(picture.to_png()),
        width: Some(picture.width as u32),
        height: Some(picture.height as u32),
    }
}

/// The app that came to the front, by the name it shows.
fn opened(result: &CommandResult) -> Option<String> {
    let name = result.observed.as_ref()?.get("opened_app")?.as_str()?;
    (is_printable(name) && name.chars().count() <= MAX_APP_NAME).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use freefall_kernel::Config;
    use std::iter;

    use freefall_lines::elements::parse_table;
    use freefall_lines::{Elements, Parsed, parse_line};
    use futures_util::FutureExt;
    use futures_util::future::join;
    use serde_json::json;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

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
                "displays": [{"id": 7, "width_pt": 100, "height_pt": 80, "scale": 1, "origin": [0, 0]}],
            });
            let asked = serde_json::from_value(asked).unwrap();
            let terms = Terms::agree(asked, true, &Config::default()).unwrap();
            let mut frame = Frame::new(*b"a frame", 100, 80, 0.0);
            frame.seq = 5;
            World {
                hands: RunHands::new(client.clone(), Rc::new(terms), clock),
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
        let table = json!({
            "table": "t9", "frame_seq": 5, "frame": [100, 80],
            "elements": [{"n": 3, "role": "AXButton", "title": "OK", "x": 10, "y": 20, "w": 30, "h": 11}],
        });
        let table = parse_table(table.as_object().unwrap()).unwrap();
        match parse_line(text, Some(100), Some(80), 0, Some(&Elements::from(&table)), false) {
            Some(Parsed::Command(cmd)) => cmd,
            other => panic!("{text:?} is not a line: {other:?}"),
        }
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
        assert_eq!(found.unwrap()["title"], "OK", "only its words");
        let there = world.hands.under((40, 60), &world.frame);
        assert_eq!(there.await, None, "it does not answer");
        world.heard();
        let mut silent = World::new("drive");
        assert_eq!(silent.hands.under((40, 60), &silent.frame).await, None);
        assert!(silent.heard().is_empty());
    }

    #[tokio::test]
    async fn a_line_goes_to_the_app_with_its_target() {
        let mut world = World::new("drive");
        let ran = world.run(&line("click 40 60"), json!(null)).unwrap();
        assert_eq!((ran.posted.client_at, ran.opened), (Some(4.0), None));
        let events = world.heard();
        let started =
            json!({"cmd_id": "c_000000000001", "frame_seq": 5, "target": {"x": 40.0, "y": 60.0, "display": 7}});
        assert_eq!(events[0], ("computer.safety.started".into(), started));
        assert_eq!(events[1].1["label"], "Working");
        assert_eq!(
            events[2].1["cmds"][0],
            json!({
                "cmd_id": "c_000000000001", "line": "click 40 60", "seq": 5, "frame_seq": 5, "mode": "drive",
                "target": {"x": 40.0, "y": 60.0, "display": 7},
            })
        );
    }

    #[tokio::test]
    async fn an_element_goes_with_the_table_it_is_from() {
        let mut world = World::new("drive");
        world.run(&line("press #3"), json!(null)).unwrap();
        let sent = &world.heard_of("computer.commands")[0]["cmds"][0];
        assert_eq!(sent["element"], json!({"table": "t9", "n": 3}));
        assert_eq!(sent["target"], json!({"x": 25.0, "y": 25.0, "display": 7}));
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
        assert_eq!(of("ink.draw")[0]["shape"], "rect");
    }

    #[tokio::test]
    async fn an_app_that_opened_counts_in_drive_only() {
        for (mode, text, observed, opened) in [
            ("drive", "open Notes", json!({"opened_app": "Notas"}), Some("Notas")),
            ("dry-run", "open Notes", json!({"opened_app": "Notas"}), None),
            ("drive", "press tab", json!({"opened_app": "Notas"}), None),
            ("drive", "open Notes", json!({"opened_app": "a\nb"}), None),
            ("drive", "open Notes", json!(null), None),
        ] {
            let ran = World::new(mode).run(&line(text), observed).unwrap();
            assert_eq!(ran.opened.as_deref(), opened, "{mode} {text}");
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
        };
        drop(world.hands.run(line));
        assert!(!focused());
        tokio::time::advance(std::time::Duration::from_secs(2)).await;
        assert!(focused());
    }
}
