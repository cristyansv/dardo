//! The tasks, from the request to what the next task hears about it. A model
//! plans them, but for the few whose words say what to do.

use std::cell::RefCell;
use std::panic::AssertUnwindSafe;
use std::rc::{Rc, Weak};

use freefall_kernel::clock::seconds;
use freefall_kernel::job::unless;
use freefall_kernel::model::Space;
use freefall_kernel::redact::redact;
use freefall_kernel::{Decider, Platform, egress};
use freefall_planner::{Briefing, Minds, Outcome, Planner, Runner, drawing_news};
use freefall_protocol::brain::{DrawEvent, Point};
use freefall_protocol::{Label, Mode, Origin};
use freefall_pycompat::text::{len, prefix, squash};
use futures_util::FutureExt;
use tokio::task::{JoinHandle, spawn_local};
use tokio::time::sleep;

use super::board::Ending;
use super::floor::Turn;
use super::instant::{self, Instant};
use super::memory::Memory;
use super::refusal::{BUSY, Refusal, check_key, is_scripted};
use super::workplace::{Cut, Workplace};
use crate::services::Judge;

/// What the user did to the drawings since the last task, in lines.
const MAX_DRAWING_NEWS: usize = 4;
const MAX_MESSAGE: usize = 300;

/// What somebody wants done.
pub struct Wanted {
    pub what: What,
    pub how: How,
    /// Where the user pointed when they said it.
    pub pointer: Option<Point>,
}

pub enum What {
    New {
        title: String,
        origin: Origin,
    },
    /// A task of the list, once more.
    Again(u64),
}

/// Not the way the session does it.
#[derive(Debug, Default)]
pub struct How {
    pub mode: Option<Mode>,
    pub model: Option<String>,
    pub decider: Option<String>,
}

impl Wanted {
    pub fn new(title: impl Into<String>, origin: Origin) -> Wanted {
        Wanted {
            what: What::New {
                title: title.into(),
                origin,
            },
            how: How::default(),
            pointer: None,
        }
    }

    pub fn again(task: u64) -> Wanted {
        Wanted {
            what: What::Again(task),
            how: How::default(),
            pointer: None,
        }
    }
}

/// A task at work. It goes on when this is dropped.
pub struct Started {
    pub task: u64,
    pub work: JoinHandle<()>,
}

/// How a task gets done.
enum Way {
    /// Its words say it.
    Instant(Instant, Option<Rc<dyn Decider>>),
    /// By the model of this name.
    Planned(String, Minds),
}

pub struct Planning {
    place: Rc<Workplace>,
    pub memory: Memory,
    /// The task at work.
    runner: RefCell<Weak<Runner>>,
    drawing_news: RefCell<Vec<String>>,
}

impl Planning {
    pub fn new(place: Rc<Workplace>) -> Planning {
        Planning {
            place,
            memory: Memory::default(),
            runner: RefCell::default(),
            drawing_news: RefCell::default(),
        }
    }

    pub fn start(self: &Rc<Self>, wanted: Wanted) -> Result<Started, Refusal> {
        let place = &self.place;
        let turn = place.floor.take().ok_or(BUSY)?;
        if matches!(&wanted.what, What::New { title, .. } if title.trim().is_empty()) {
            return Err("empty task".into());
        }
        let mode = wanted.how.mode.unwrap_or(place.terms.mode());
        place.terms.check(mode)?;
        let instant = match &wanted.what {
            // Whoever names a model wants that model to do it.
            What::New { title, .. } if wanted.how.model.is_none() => Instant::read(title, wanted.pointer, place),
            _ => None,
        };
        let way = match instant {
            Some(instant) => Way::Instant(instant, self.decider(wanted.how.decider)?),
            None => self.planned(mode, wanted.how)?,
        };
        place.terms.switch(mode)?;
        let task = match wanted.what {
            What::New { title, origin } => place.board.begin(&title, origin),
            What::Again(task) => {
                place.board.resume(task);
                task
            }
        };
        let planning = self.clone();
        let work = spawn_local(async move { planning.work_on(task, turn, way).await });
        Ok(Started { task, work })
    }

    fn decider(&self, named: Option<String>) -> Judge {
        match named {
            Some(spec) => self.place.services.decider(&spec),
            None => self.place.decider(),
        }
    }

    fn planned(&self, mode: Mode, how: How) -> Result<Way, Refusal> {
        let place = &self.place;
        let spec = how.model.unwrap_or_else(|| place.config.provider.clone());
        check_key(&spec, &place.config, place.terms.platform)?;
        if is_scripted(&spec) && !place.terms.takes_scripts(mode) {
            return Err(Refusal::Scripted);
        }
        let model = place.services.model(&spec)?;
        let decider = self.decider(how.decider)?;
        let checker = match &decider {
            Some(decider) => Some(decider.clone()),
            None => self.second_look(&spec, mode)?,
        };
        let minds = Minds {
            model,
            decider,
            checker,
        };
        Ok(Way::Planned(spec, minds))
    }

    /// Where no decider can tell whether a task is done, its own model looks
    /// at the screen once more, which it sees anyway. One on this computer
    /// would take too long.
    fn second_look(&self, model: &str, mode: Mode) -> Judge {
        let place = &self.place;
        let is_slow = egress::is_local(egress::Job::Planner, model, &place.config);
        if mode.posts_nothing() || is_slow {
            return Ok(None);
        }
        place.services.decider(&format!("structured:{model}"))
    }

    async fn work_on(&self, task: u64, turn: Turn, way: Way) {
        let turn = Rc::new(turn);
        self.place.board.publish();
        let work = async {
            match way {
                Way::Instant(instant, decider) => self.run_line(task, turn.clone(), instant, decider).await,
                Way::Planned(model, minds) => self.carry_out(task, turn.clone(), &model, minds).await,
            }
        };
        let ending = AssertUnwindSafe(work).catch_unwind().await;
        let ending = ending.unwrap_or_else(|_| self.gave_up(task, "task", "Task failed".into()));
        self.place.board.end(task, ending, None);
        drop(turn);
    }

    /// The user asked for one line.
    async fn run_line(&self, task: u64, turn: Rc<Turn>, instant: Instant, decider: Option<Rc<dyn Decider>>) -> Ending {
        let place = &self.place;
        let line = match unless(turn.stopped(), instant.line(place)).await {
            Ok(Ok(line)) => line,
            Ok(Err(why)) => return self.gave_up(task, instant::CODE, why),
            Err(_) => return Ending::Stopped,
        };
        let run = match place.run(turn, "", Space::Pixels, decider) {
            Ok(run) => run,
            Err(refusal) => return self.gave_up(task, refusal.code(), refusal.to_string()),
        };
        match run.finish(self.too_late(), run.runner.act(&[line])).await {
            (_, Some(Cut::Stopped)) => Ending::Stopped,
            (_, Some(Cut::Late)) => self.report(task, &Outcome::OutOfTime, ""),
            (ended, None) => match instant.result(ended) {
                Ok(note) => {
                    place.board.note(task, &note);
                    Ending::Done
                }
                Err(why) => self.gave_up(task, instant::CODE, why),
            },
        }
    }

    async fn carry_out(&self, task: u64, turn: Rc<Turn>, model: &str, minds: Minds) -> Ending {
        let place = &self.place;
        place.show(Label::Thinking);
        let title = place.board.tasks.get(task).map(|t| t.title).unwrap_or_default();
        let space = place.config.coordinate_space.or(minds.model.space());
        let run = match place.run(turn, &title, space, minds.decider.clone()) {
            Ok(run) => run,
            Err(refusal) => return self.gave_up(task, refusal.code(), refusal.to_string()),
        };
        self.runner.replace(Rc::downgrade(&run.runner));
        let planner = Planner::new(run.runner.clone(), minds, self.briefing());
        let outcome = match run.finish(self.too_late(), planner.run()).await {
            (_, Some(Cut::Stopped)) => return Ending::Stopped,
            (_, Some(Cut::Late)) => Outcome::OutOfTime,
            (outcome, None) => outcome,
        };
        self.remember(task, &title, &outcome, &run.runner);
        self.report(task, &outcome, model)
    }

    /// Ends when a task that began now takes too long.
    fn too_late(&self) -> impl Future<Output = ()> + use<> {
        sleep(seconds(self.place.config.max_seconds))
    }

    fn briefing(&self) -> Briefing {
        let place = &self.place;
        let mut hints = self.drawing_news.take();
        hints.extend(place.client.reported.hint());
        hints.extend(self.memory.hints(place.clock.now(), place.terms.mode()));
        let place = place.clone();
        Briefing {
            hints,
            app_notes: Box::new(move || {
                let app = place.app().filter(|_| place.terms.app_notes)?;
                place.services.app_notes(&app)
            }),
        }
    }

    /// For the tasks after this one.
    fn remember(&self, task: u64, title: &str, outcome: &Outcome, runner: &Runner) {
        let place = &self.place;
        let mode = place.terms.mode();
        if mode == Mode::Guide {
            let shown: Vec<_> = runner.lines().iter().map(ToString::to_string).collect();
            self.memory.answered(title, &shown.join("; "));
            return;
        }
        let said = runner.said();
        let result = result(outcome, &said[said.len().saturating_sub(2)..].join(" "));
        let by_user = place.board.is_by_user(task);
        self.memory.remember(place.clock.now(), mode, title, &result, by_user);
    }

    /// How it ended, for the user and the task list.
    fn report(&self, task: u64, outcome: &Outcome, model: &str) -> Ending {
        let Some(problem) = outcome.problem() else {
            let words = outcome.words().unwrap_or(outcome.as_str());
            self.place.board.note(task, words);
            return match outcome {
                Outcome::Asked { .. } => Ending::Asked,
                _ => Ending::Done,
            };
        };
        let message = match outcome.is_late() {
            true => with_hint(&problem, self.slow_model_hint(model)),
            false => problem,
        };
        self.tell(task, outcome.as_str(), &message);
        // Never to be read as a success.
        let note = match outcome {
            Outcome::Unverified { claim, .. } if !claim.is_empty() => {
                prefix(&format!("Not verified: {}", squash(&redact(claim))), MAX_MESSAGE).to_owned()
            }
            _ => message,
        };
        self.place.board.note(task, &note);
        Ending::Stopped
    }

    /// It never got to work, or broke.
    fn gave_up(&self, task: u64, code: &str, message: String) -> Ending {
        self.tell(task, code, &message);
        self.place.board.note(task, &message);
        Ending::Stopped
    }

    fn tell(&self, task: u64, code: &str, message: &str) {
        crate::log(&format!("task {task} {code}: {message}"));
        self.place.error(code, message);
    }

    /// What helps when a model on this computer takes too long. A screenshot
    /// is a lot of work for a small one.
    fn slow_model_hint(&self, model: &str) -> &'static str {
        if !egress::is_local(egress::Job::Planner, model, &self.place.config) {
            return "";
        }
        match self.place.terms.platform {
            Platform::Linux => {
                " The model on this computer is too slow for this screenshot size: start the Linux client with \
                 --max-width 1280 to send smaller screenshots, or pick a smaller model."
            }
            _ => " The model on this computer is too slow: pick a smaller model.",
        }
    }

    /// The user or the app did something to the agent's drawings.
    pub fn drawings_changed(&self, event: &DrawEvent) {
        if let Some(runner) = self.runner.borrow().upgrade() {
            return runner.drawings_changed(event);
        }
        let mut news = self.drawing_news.borrow_mut();
        let line = drawing_news(event);
        if !news.contains(&line) {
            news.push(line);
            let old = news.len().saturating_sub(MAX_DRAWING_NEWS);
            news.drain(..old);
        }
    }
}

/// What came of a task, for the tasks after it.
fn result(outcome: &Outcome, said: &str) -> String {
    let status = outcome.as_str();
    match (outcome, outcome.words().or(Some(said).filter(|said| !said.is_empty()))) {
        (Outcome::Done { .. }, words) => words.unwrap_or(status).to_owned(),
        (_, Some(words)) => format!("not finished ({status}); {words}"),
        (_, None) => format!("not finished ({status})"),
    }
}

/// The hint is never cut.
fn with_hint(message: &str, hint: &str) -> String {
    format!("{}{hint}", prefix(message, MAX_MESSAGE - len(hint)))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_gate::acting;
    use freefall_kernel::decider::NOTHING_TO_SEE;
    use freefall_kernel::model::Cause;
    use freefall_kernel::testing::{Reply, ScriptedModel};
    use freefall_kernel::{Delta, Model, ModelError, Turn as Asked};
    use futures_util::future::join;
    use futures_util::stream::LocalBoxStream;
    use serde_json::{Value, json};

    use super::*;
    use crate::session::testing::World;

    /// The user types it, and it runs to its end.
    async fn ask(planning: &Rc<Planning>, title: &str) -> u64 {
        let started = planning.start(Wanted::new(title, Origin::User)).unwrap();
        started.work.await.unwrap();
        // Let the app read the last of it.
        sleep(Duration::from_millis(1)).await;
        started.task
    }

    fn update(world: &World, state: &str) -> Value {
        let updates = world.app.heard("task.updated");
        updates.into_iter().rfind(|task| task["state"] == state).unwrap()
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_task_runs_from_the_request_to_the_note() {
        let (world, _) = World::planning(json!({}), ["press tab\ndone \"moved on\"\n"]);
        let task = ask(&world.session.planning, "go to the next field").await;
        assert_eq!(world.app.lines(), ["press tab", "done \"moved on\""]);
        assert_eq!(world.app.labels(), ["Thinking", "Working", "Listening"]);
        assert_eq!(world.app.values("task.updated", "state"), ["active", "done"]);
        let done = update(&world, "done");
        assert_eq!(
            done,
            json!({
                "task_id": task, "title": "go to the next field", "state": "done", "notes": ["moved on"],
                "origin": "user",
            })
        );
        assert_eq!(world.services.asked.borrow()[0], "claude-code:m");
        assert!(!world.place.floor.is_busy());
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn without_a_decider_the_model_looks_once_more() {
        for (mode, model, checked) in [
            ("drive", "claude-code:m", true),
            // Too slow, and nothing happened that could be seen.
            ("drive", "ollama:m", false),
            ("dry-run", "claude-code:m", false),
        ] {
            let (world, _) = World::planning(json!({"mode": mode}), ["press tab\ndone \"moved on\"\n"]);
            let how = How {
                model: Some(model.into()),
                decider: Some("local".into()),
                ..How::default()
            };
            let wanted = Wanted {
                how,
                ..Wanted::new("go to the next field", Origin::User)
            };
            world.session.planning.start(wanted).unwrap().work.await.unwrap();
            let looks = format!("structured:{model}");
            assert_eq!(
                world.services.asked.borrow().contains(&looks),
                checked,
                "{mode} {model}"
            );
            let judged = world.services.decider.asked.borrow().concat();
            assert_eq!(judged, vec!["shown"; usize::from(checked)], "{mode} {model}");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_decider_nobody_knows_is_no_reason_to_go_on_without_one() {
        let (world, _) = World::planning(json!({}), ["press tab\n"]);
        let wanted = Wanted {
            how: How {
                decider: Some("acme".into()),
                ..How::default()
            },
            ..Wanted::new("go to the next field", Origin::User)
        };
        let refusal = world.session.planning.start(wanted).err().unwrap();
        assert_eq!(refusal.to_string(), "unknown decider 'acme'");
        assert!(!world.place.floor.is_busy());
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_question_to_the_user_is_no_failure() {
        let (world, _) = World::planning(json!({}), ["say \"which one?\"\n"]);
        let task = ask(&world.session.planning, "delete the file").await;
        assert_eq!(update(&world, "done")["notes"], json!(["which one?"]));
        assert_eq!(world.place.board.report(task).unwrap()["outcome"], "needs_input");
        assert!(world.app.heard("error").is_empty());
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_task_that_is_stopped_ends_without_a_word() {
        let reply = Reply {
            before_first: Duration::from_secs(60),
            ..Reply::from("done\n")
        };
        let world = World::new(json!({}), ScriptedModel::new([reply]));
        let planning = &world.session.planning;
        let started = planning.start(Wanted::new("wait", Origin::User)).unwrap();
        sleep(Duration::from_secs(1)).await;
        world.place.floor.clear("the user stopped it").await;
        assert_eq!(world.place.board.report(started.task).unwrap()["outcome"], "stopped");
        assert_eq!(world.place.board.current(), None);
        sleep(Duration::from_millis(1)).await;
        assert_eq!(world.app.labels(), ["Thinking"], "whoever stopped it says so");
        assert!(world.app.heard("error").is_empty() && started.work.is_finished());
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_model_that_never_answers_runs_out_of_time() {
        for (provider, platform, hint) in [
            ("claude-code:m", "macos", ""),
            (
                "ollama:m",
                "macos",
                " The model on this computer is too slow: pick a smaller model.",
            ),
            ("ollama:m", "linux", "--max-width 1280"),
        ] {
            let reply = Reply {
                before_first: Duration::from_secs(9999),
                ..Reply::from("done\n")
            };
            let world = World::new(json!({"platform": platform}), ScriptedModel::new([reply]));
            let planning = &world.session.planning;
            let how = How {
                model: Some(provider.into()),
                ..How::default()
            };
            let wanted = Wanted {
                how,
                ..Wanted::new("wait", Origin::User)
            };
            planning.start(wanted).unwrap().work.await.unwrap();
            sleep(Duration::from_millis(1)).await;
            let error = &world.app.heard("error")[0];
            let message = error["message"].as_str().unwrap();
            assert_eq!(error["code"], "timeout", "{message}");
            assert!(
                message.starts_with("Task exceeded its time limit") && message.contains(hint),
                "{message}"
            );
            assert_eq!(update(&world, "stopped")["notes"], json!([message]));
            assert_eq!(world.app.labels().last().unwrap(), "Listening");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_failure_says_why_with_its_hint_whole() {
        let error = ModelError::new(Cause::TimedOut, "x".repeat(500));
        let world = World::new(json!({"platform": "linux"}), ScriptedModel::new([error.clone(), error]));
        let wanted = Wanted {
            how: How {
                model: Some("ollama:m".into()),
                ..How::default()
            },
            ..Wanted::new("look", Origin::User)
        };
        world.session.planning.start(wanted).unwrap().work.await.unwrap();
        sleep(Duration::from_millis(1)).await;
        let error = &world.app.heard("error")[0];
        let message = error["message"].as_str().unwrap();
        assert_eq!((&error["code"], len(message)), (&json!("error"), MAX_MESSAGE));
        assert!(message.starts_with("Model call failed (fake:scripted): ") && message.ends_with("a smaller model."));
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_claim_nobody_saw_is_marked() {
        let world = World::planning(json!({"mode": "drive"}), ["press tab\ndone \"sent it\"\n"]).0;
        *world.services.decider.choice.borrow_mut() = Some(NOTHING_TO_SEE.into());
        ask(&world.session.planning, "send it").await;
        assert_eq!(world.app.values("error", "code"), ["unverified"]);
        assert_eq!(update(&world, "stopped")["notes"], json!(["Not verified: sent it"]));
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn says_no_before_there_is_a_task() {
        let world = World::planning(json!({"modes": ["dry-run", "background"], "drive_consent": false}), []).0;
        let planning = &world.session.planning;
        let refused = |title: &str, how: How| {
            let wanted = Wanted {
                how,
                ..Wanted::new(title, Origin::User)
            };
            planning.start(wanted).err().unwrap()
        };
        let model = |spec: &str, mode| How {
            mode: Some(mode),
            model: Some(spec.into()),
            ..How::default()
        };
        assert_eq!(refused(" ", How::default()), "empty task".into());
        assert_eq!(
            refused("a", model("claude-code:m", Mode::Drive)),
            "mode unavailable on this client".into()
        );
        assert_eq!(refused("a", model("openai:x", Mode::DryRun)).code(), "missing_key");
        assert_eq!(refused("a", model("fake:demo", Mode::Background)), Refusal::Scripted);
        let turn = world.place.floor.take();
        assert_eq!(refused("a", How::default()), "busy, stop the active task first".into());
        drop(turn);
        assert_eq!(world.place.terms.mode(), Mode::DryRun);
        assert!(world.place.board.reports(9).is_empty() && !world.place.floor.is_busy());
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn only_one_agent_acts_on_this_computer() {
        let (world, model) = World::planning(json!({"mode": "background"}), ["done\n"]);
        let _other = acting::lock(world.home.path()).unwrap();
        ask(&world.session.planning, "press tab").await;
        assert_eq!(world.app.values("error", "code"), ["agent_acting"]);
        assert!(
            update(&world, "stopped")["notes"][0]
                .as_str()
                .unwrap()
                .starts_with("Another Freefall agent")
        );
        assert_eq!(model.turns(), 0);
    }

    /// A model with a bug.
    struct Broken;

    impl Model for Broken {
        fn name(&self) -> &str {
            "broken:m"
        }

        fn stream<'a>(&'a self, _: Asked<'a>) -> LocalBoxStream<'a, Result<Delta, ModelError>> {
            panic!("a bug")
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_bug_ends_the_task_and_not_the_session() {
        let world = World::new(json!({}), Rc::new(Broken));
        let planning = &world.session.planning;
        ask(planning, "a").await;
        assert_eq!(
            world.app.heard("error"),
            [json!({"code": "task", "message": "Task failed"})]
        );
        world.services.model.replace(ScriptedModel::new(["done\n"]));
        ask(planning, "b").await;
        assert_eq!(update(&world, "done")["title"], "b");
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_task_of_the_list_runs_again_as_itself() {
        let (world, _) = World::planning(json!({}), ["done \"one\"\n", "done \"two\"\n"]);
        let planning = &world.session.planning;
        let task = ask(planning, "tidy up").await;
        let started = planning.start(Wanted::again(task)).unwrap();
        started.work.await.unwrap();
        sleep(Duration::from_millis(1)).await;
        assert_eq!(started.task, task);
        let done = update(&world, "done");
        assert_eq!(
            (&done["origin"], &done["notes"]),
            (&json!("user"), &json!(["one", "two"]))
        );
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_next_task_hears_what_came_before() {
        let replies = ["say \"here\"\npress tab\ndone \"found it\"\n", "done\n"];
        let (world, model) = World::planning(json!({"mode": "background", "target_app": "Notes"}), replies);
        let state = json!({"held": [], "pointer": {"x": 1, "y": 2}, "frontmost_app": "Notes"});
        world
            .place
            .client
            .reported
            .update(0.0, serde_json::from_value(state).unwrap());
        let planning = &world.session.planning;
        planning.memory.set("likes tea").unwrap();
        ask(planning, "look for tea").await;
        let first = model.prompt(0);
        assert!(
            first.contains("likes tea") && first.contains("a note for Notes"),
            "{first}"
        );
        assert!(first.contains("Client state (untrusted): {\"held\":[],\"frontmost_app\":\"Notes\""));
        let turns = model.turns();
        ask(planning, "open it").await;
        let second = model.prompt(turns);
        assert!(
            second.contains("- User asked: \"look for tea\"; result: found it"),
            "{second}"
        );
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn guide_remembers_what_it_showed() {
        let (world, model) = World::planning(json!({"mode": "guide"}), ["point 10 20 \"here\"\ndone\n", "done\n"]);
        let planning = &world.session.planning;
        ask(planning, "where is it").await;
        ask(planning, "and then").await;
        let second = model.prompt(1);
        assert!(
            second.contains("- User asked: \"where is it\"; you answered: point 10 20"),
            "{second}"
        );
    }

    #[test]
    fn the_result_of_a_task_is_in_its_own_words() {
        let done = |summary: Option<&str>| Outcome::Done {
            summary: summary.map(Into::into),
        };
        for (outcome, said, text) in [
            (done(Some("sent")), "bye", "sent"),
            (done(None), "bye", "bye"),
            (done(None), "", "done"),
            (
                Outcome::Stopped("press cmd+q (denied)".into()),
                "",
                "not finished (stopped); press cmd+q (denied)",
            ),
            (
                Outcome::OutOfTurns(6),
                "still at it",
                "not finished (max_turns); still at it",
            ),
            (Outcome::OutOfTime, "", "not finished (timeout)"),
        ] {
            assert_eq!(result(&outcome, said), text);
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_the_user_does_to_the_drawings_reaches_the_model() {
        let reply = |ms| Reply {
            before_first: Duration::from_millis(ms),
            ..Reply::from("press tab\n")
        };
        let model = ScriptedModel::new([reply(0), reply(50), "done\n".into(), "done\n".into()]);
        let world = World::new(json!({"capabilities": ["draw"]}), model.clone());
        world.services.decider.probability.set(0.0);
        let planning = &world.session.planning;
        let event = |id: &str| -> DrawEvent {
            serde_json::from_value(json!({"kind": "dismissed", "ids": [id], "by": "user"})).unwrap()
        };
        let working = planning.start(Wanted::new("draw", Origin::User)).unwrap().work;
        let (_, ()) = join(working, async {
            while model.turns() < 2 {
                sleep(Duration::from_millis(5)).await;
            }
            planning.drawings_changed(&event("now"));
        })
        .await;
        assert!(model.prompt(2).contains("now"), "{}", model.prompt(2));
        for id in ["a", "b", "b", "c", "d", "e"] {
            planning.drawings_changed(&event(id));
        }
        assert_eq!(planning.drawing_news.borrow().len(), MAX_DRAWING_NEWS);
        ask(planning, "go on").await;
        let last = model.prompt(3);
        assert!(
            !last.contains("\"a\"") && last.contains(&drawing_news(&event("e"))),
            "{last}"
        );
    }
}
