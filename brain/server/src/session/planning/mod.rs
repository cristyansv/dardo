//! The tasks, from the request to what the next task hears about it. A model
//! does them, but for the few whose words say what to do.

mod errand;
mod report;
mod wanted;

use std::cell::RefCell;
use std::convert::Infallible;
use std::future::pending;
use std::panic::AssertUnwindSafe;
use std::rc::{Rc, Weak};

use freefall_data::{By, End};
use freefall_gate::{AskedFor, is_an_answer};
use freefall_kernel::job::unless;
use freefall_kernel::model::Space;
use freefall_kernel::online::{OFFLINE, Online};
use freefall_kernel::{Conversation, Decider, egress};
use freefall_live::Ordered;
use freefall_planner::{Briefing, Minds, Outcome, Planner, Runner, drawing_news, untyped};
use freefall_protocol::brain::DrawEvent;
use freefall_protocol::{Label, Mode, Origin, Say, ev};
use freefall_text::tongue::Tongue;
use futures_util::FutureExt;
use tokio::task::{JoinHandle, spawn_local};
use tokio::time::sleep;

pub use self::wanted::{How, Wanted, What};
use super::asked::{Asked, Cause};
use super::board::Ending;
use super::floor::{Stop, Turn};
use super::instant::{self, Instant};
use super::memory::Memory;
use super::refusal::{BUSY, Refusal, check_key, is_scripted};
use super::trace::{Came, Trace};
use super::workplace::{Cut, Workplace};
use crate::services::Judge;

/// What the user did to the drawings since the last task, in lines.
const MAX_DRAWING_NEWS: usize = 4;
/// What the model of a task hears when it was at work before.
const AGAIN: &str = "This was stopped in the middle, for something else that the user asked for.";
const NOT_TWICE: &str = "Part of it may be done: look, and do nothing twice.";

/// A task at work. It goes on when this is dropped.
pub struct Started {
    pub task: u64,
    pub work: JoinHandle<()>,
}

/// How a task gets done.
enum Way {
    /// Its words say it. How a model does it is for when they do not.
    Instant(Instant, Option<Rc<dyn Decider>>, How),
    /// By a model that writes the whole way at once.
    Errand(Box<dyn Conversation>),
    /// Turn by turn, by the model of this name.
    Planned(String, Minds),
}

pub struct Planning {
    place: Rc<Workplace>,
    pub memory: Memory,
    /// The task at work.
    runner: RefCell<Weak<Runner>>,
    /// And what it is for.
    asked: RefCell<Weak<Asked>>,
    drawing_news: RefCell<Vec<String>>,
    /// The line that a task began with, which says what its words may mean: for
    /// the model that goes on with it.
    tried: RefCell<Option<(u64, String)>>,
    /// The requests of theirs that were stopped for the one at work, each for
    /// the next, until somebody takes them up again.
    left: RefCell<Vec<u64>>,
    /// Those that the one at work was told of.
    told: RefCell<Vec<u64>>,
    /// Those that were stopped before anything was done for them.
    unbegun: RefCell<Vec<u64>>,
    /// Started ahead for the next errand, by its spec.
    next: RefCell<Option<(String, Box<dyn Conversation>)>>,
}

impl Planning {
    pub fn new(place: Rc<Workplace>) -> Planning {
        Planning {
            place,
            memory: Memory::default(),
            runner: RefCell::default(),
            asked: RefCell::default(),
            drawing_news: RefCell::default(),
            tried: RefCell::default(),
            left: RefCell::default(),
            told: RefCell::default(),
            unbegun: RefCell::default(),
            next: RefCell::default(),
        }
    }

    /// What the user asks for now does not wait for what is at work.
    pub async fn begin(self: &Rc<Self>, wanted: Wanted) -> Result<(), Refusal> {
        let before = match &wanted.what {
            // Whoever is at work has heard it, and goes on.
            What::New { title, .. } if title.trim().is_empty() || is_an_answer(title) => None,
            _ => self.make_room().await,
        };
        self.start(wanted)?;
        // The one that was stopped was to do what it was told of, too.
        let told = self.told.take();
        let before = before.filter(|&task| self.place.board.made_room(task));
        self.left
            .replace(before.map_or(vec![], |task| [told, vec![task]].concat()));
        Ok(())
    }

    /// They said "cancel", and everything stopped: now what an app asks in front of
    /// them goes, too. When it stays, a model looks at it. Before that it is no task,
    /// and nobody waits for it.
    pub fn cancel(self: &Rc<Self>, cancel: Instant, trace: Trace) {
        let planning = self.clone();
        spawn_local(async move {
            let place = &planning.place;
            let Some(turn) = place.floor.take_for(trace.clone()) else {
                return;
            };
            // "Paused" says that something was stopped.
            let rests = place.client.wire.label();
            match cancel.run(place, turn).await {
                Ordered::Unknown { tried, .. } => {
                    let wanted = Wanted {
                        tried,
                        trace: trace.clone(),
                        ..Wanted::new(cancel.title(), Origin::User)
                    };
                    if let Err(refusal) = trace.unless_begun(planning.begin(wanted).await) {
                        place.error(refusal.code(), refusal.to_string());
                    }
                }
                came => {
                    trace.ends(End::Done);
                    if came == Ordered::Nothing && !place.floor.is_busy() {
                        place.client.rest(rests);
                    }
                }
            }
        });
    }

    /// Whoever acts stops for something that the user asks for. Returns what they
    /// had typed themselves: nobody else would take it up again.
    pub async fn make_room(&self) -> Option<u64> {
        let board = &self.place.board;
        let theirs = board.current().filter(|&task| board.is_by_user(task));
        self.place.make_room().await;
        theirs
    }

    pub fn start(self: &Rc<Self>, wanted: Wanted) -> Result<Started, Refusal> {
        let place = &self.place;
        let turn = place.floor.take_for(wanted.trace.clone()).ok_or(BUSY)?;
        if matches!(&wanted.what, What::New { title, .. } if title.trim().is_empty()) {
            return Err("empty task".into());
        }
        let mode = wanted.how.mode.unwrap_or(place.terms.mode());
        place.terms.check(mode)?;
        let instant = match &wanted.what {
            // Whoever names a model wants that model to do it.
            What::New { title, .. } if wanted.how.model.is_none() && wanted.tried.is_none() => {
                Instant::read(title, wanted.pointer, false, place)
            }
            _ => None,
        };
        let way = match instant {
            Some(instant) => {
                let decider = self.decider(wanted.how.decider.clone())?;
                Way::Instant(instant, decider, wanted.how)
            }
            None => self.by_a_model(mode, wanted.how)?,
        };
        place.terms.switch(mode)?;
        let task = match wanted.what {
            What::New { title, origin } => place.board.begin(&title, origin),
            What::Again(task) => {
                place.board.resume(task);
                task
            }
        };
        if let Some(line) = wanted.tried {
            self.tried.replace(Some((task, line)));
        }
        let cause = match (wanted.asked, place.board.is_by_user(task)) {
            (Some(asked), _) => Cause {
                task: self.title(task),
                asked,
                ..Cause::default()
            },
            (None, true) => Cause::request(self.title(task)),
            (None, false) => Cause {
                task: self.title(task),
                ..Cause::default()
            },
        };
        let (planning, asked) = (self.clone(), Asked::once(cause));
        self.asked.replace(Rc::downgrade(&asked));
        let work = spawn_local(async move { planning.work_on(task, asked, turn, way).await });
        Ok(Started { task, work })
    }

    fn decider(&self, named: Option<String>) -> Judge {
        match named {
            Some(spec) => self.place.services.decider(&spec),
            None => self.place.decider(),
        }
    }

    fn by_a_model(&self, mode: Mode, how: How) -> Result<Way, Refusal> {
        match self.for_an_errand(mode, &how) {
            Some(model) => Ok(Way::Errand(model)),
            None => self.planned(mode, how),
        }
    }

    fn planned(&self, mode: Mode, how: How) -> Result<Way, Refusal> {
        let place = &self.place;
        let spec = how.model.unwrap_or_else(|| place.config.provider.clone());
        check_key(&spec, &place.config, &place.terms)?;
        if is_scripted(&spec) && !place.terms.takes_scripts(mode) {
            return Err(Refusal::Scripted);
        }
        let model = place.services.model(&spec)?;
        let decider = self.decider(how.decider)?;
        let checker = match &decider {
            Some(decider) => Some(decider.clone()),
            None => self.second_look(&spec, mode)?,
        };
        // One on this computer needs none.
        let online = match egress::is_local(egress::Job::Planner, &spec, &place.config) {
            true => Online::default(),
            false => place.config.online.clone(),
        };
        let minds = Minds {
            model,
            online,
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

    async fn work_on(self: &Rc<Self>, task: u64, asked: Rc<Asked>, turn: Turn, way: Way) {
        let turn = Rc::new(turn);
        // The app forgets where it worked when a task begins, and when it ends.
        self.place.board.publish();
        self.place.forgot();
        let work = async {
            match way {
                Way::Instant(instant, decider, how) => {
                    self.run_lines(task, asked, turn.clone(), instant, decider, how).await
                }
                Way::Errand(model) => self.run_errand(task, asked, turn.clone(), model).await,
                Way::Planned(model, minds) => self.carry_out(task, asked, turn.clone(), &model, minds).await,
            }
        };
        let ending = AssertUnwindSafe(work).catch_unwind().await;
        let mut ending = ending.unwrap_or_else(|_| self.gave_up(task, "task", "Task failed".into()));
        let stop = turn.stop();
        if ending == Ending::Stopped && stop == Some(Stop::MadeRoom) {
            self.place.board.note(task, Stop::MadeRoom.as_str());
            ending = Ending::MadeRoom;
        }
        self.place.board.end(task, ending);
        self.record(task, ending, stop, turn.trace());
        self.place.forgot();
        drop(turn);
        // This one needed no model that could go on with it.
        let mut left = self.left.take();
        if let Some(last) = left.pop().filter(|_| stop.is_none()) {
            self.left.replace(left);
            // What they had asked for may be done, so they hear of it now.
            let title = self.title(last);
            let asked = AskedFor::default().in_the_tongue_of(&title);
            let again = Wanted {
                asked: Some(asked),
                trace: self.place.orders(&title, By::Again, Came::now(self.place.clock)),
                ..Wanted::again(last)
            };
            // It has ended, and says why.
            let _ = self.start(again);
        }
        self.get_ready().await;
    }

    pub fn title(&self, task: u64) -> String {
        self.place.board.tasks.get(task).map(|t| t.title).unwrap_or_default()
    }

    /// The user asked for lines that no model has to write.
    async fn run_lines(
        self: &Rc<Self>,
        task: u64,
        asked: Rc<Asked>,
        turn: Rc<Turn>,
        instant: Instant,
        decider: Option<Rc<dyn Decider>>,
        how: How,
    ) -> Ending {
        let place = &self.place;
        let lines = match unless(turn.stopped(), instant.lines(place)).await {
            Ok(Ok(Some(lines))) => lines,
            Ok(Ok(None)) => {
                let ending = self.hand_on(task, asked, turn, how).await;
                return ending.unwrap_or_else(|| self.gave_up(task, instant::CODE, instant.has_no_place()));
            }
            Ok(Err(why)) => return self.gave_up(task, instant::CODE, why),
            Err(_) => return Ending::Stopped,
        };
        let this_line = Asked::once(instant.cause(place.board.is_by_user(task)));
        let run = match place.run(turn.clone(), this_line, Space::Pixels, decider) {
            Ok(run) => run,
            Err(refusal) => return self.gave_up(task, refusal.code(), refusal.to_string()),
        };
        match run.finish(self.too_late(), run.runner.act(&lines)).await {
            (_, Some(Cut::Stopped)) => Ending::Stopped,
            (_, Some(Cut::Late)) => self.report(task, &Outcome::OutOfTime, ""),
            (ended, None) => match instant.came(place, ended).await {
                Ordered::Done(line) => {
                    place.board.note(task, &format!("instant: {}", untyped(&line)));
                    Ending::Done
                }
                Ordered::Waits { told, .. } => {
                    place.board.note(task, told);
                    place.client.wire.tell(ev::SAY, &Say { text: told.into() });
                    Ending::Done
                }
                Ordered::Nothing => Ending::Done,
                Ordered::Failed(why) => self.gave_up(task, instant::CODE, why),
                Ordered::Unknown { why, tried } => {
                    drop(run);
                    self.tried.replace(tried.map(|line| (task, line)));
                    let ending = self.hand_on(task, asked, turn, how).await;
                    ending.unwrap_or_else(|| self.gave_up(task, instant::CODE, why))
                }
            },
        }
    }

    /// Its words did not say it: a model does it. `None`: there is none.
    async fn hand_on(self: &Rc<Self>, task: u64, asked: Rc<Asked>, turn: Rc<Turn>, how: How) -> Option<Ending> {
        match self.by_a_model(self.place.terms.mode(), how).ok()? {
            Way::Errand(model) => Some(self.run_errand(task, asked, turn, model).await),
            Way::Planned(model, minds) => Some(self.carry_out(task, asked, turn, &model, minds).await),
            Way::Instant(..) => None,
        }
    }

    async fn carry_out(&self, task: u64, asked: Rc<Asked>, turn: Rc<Turn>, model: &str, minds: Minds) -> Ending {
        let place = &self.place;
        place.show(Label::Thinking);
        let title = asked.cause().task;
        let trace = turn.trace().clone();
        let space = place.config.coordinate_space.or(minds.model.space());
        let run = match place.run(turn, asked, space, minds.decider.clone()) {
            Ok(run) => run,
            Err(refusal) => return self.gave_up(task, refusal.code(), refusal.to_string()),
        };
        self.runner.replace(Rc::downgrade(&run.runner));
        let online = minds.online.clone();
        let planner = Planner::new(run.runner.clone(), minds, self.briefing(task, &trace));
        let says_so = async {
            online.goes().await;
            let text = Tongue::of(&title).pick(OFFLINE).into();
            place.client.wire.tell(ev::SAY, &Say { text });
            pending::<Infallible>().await
        };
        let work = async {
            // It is large, and whoever waits for it would hold it twice.
            let Ok(outcome) = unless(says_so, Box::pin(planner.run())).await;
            outcome
        };
        let outcome = match run.finish(self.too_late(), work).await {
            (_, Some(Cut::Stopped)) => return Ending::Stopped,
            (_, Some(Cut::Late)) => Outcome::OutOfTime,
            (outcome, None) => outcome,
        };
        if place.terms.mode() == Mode::Guide {
            let shown: Vec<_> = run.runner.lines().iter().map(ToString::to_string).collect();
            self.memory.answered(&title, &shown.join("; "));
        } else {
            let said = run.runner.said();
            let last = said[said.len().saturating_sub(2)..].join(" ");
            self.remember(task, &title, &outcome, &last);
        }
        self.report(task, &outcome, model)
    }

    /// The user said this, and not to a line that waits for them. Whether that is
    /// all: a task at work has heard it, and it asks for nothing else.
    pub fn overhears(&self, words: &str) -> bool {
        let at_work = self.asked.borrow().upgrade();
        at_work.is_some_and(|asked| {
            asked.overhear(words);
            is_an_answer(words)
        })
    }

    /// Ends when a task that began now takes too long.
    fn too_late(&self) -> impl Future<Output = ()> + use<> {
        sleep(self.place.config.most_time())
    }

    fn briefing(&self, task: u64, trace: &Trace) -> Briefing {
        let place = &self.place;
        let mut hints = self.drawing_news.take();
        let tried = self.tried.take().filter(|(of, _)| *of == task);
        hints.extend(tried.map(|(_, line)| format!("This was tried before you, and it did not work: {line}")));
        hints.extend(place.board.made_room(task).then(|| format!("{AGAIN} {NOT_TWICE}")));
        let left = self.left.take();
        if !left.is_empty() {
            let titles: Vec<_> = left.iter().map(|&task| format!("{:?}", self.title(task))).collect();
            hints.push(format!(
                "This request stopped another one of theirs that was at work: {}. When it is about that, do them as \
                 one. Else do it first, and then what is left of the other, unless they no longer want that. \
                 {NOT_TWICE}",
                titles.join(" and ")
            ));
        }
        let unbegun = self.unbegun.borrow();
        for &task in left.iter().rev().filter(|task| unbegun.contains(task)) {
            trace.takes_along(&self.title(task));
        }
        self.told.replace(left);
        hints.extend(place.client.reported.hint());
        hints.extend(place.config.words.told());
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_gate::acting;
    use freefall_kernel::decider::NOTHING_TO_SEE;
    use freefall_kernel::model::Cause;
    use freefall_kernel::testing::{Reply, ScriptedModel};
    use freefall_kernel::{Config, Model, ModelError, Turn as Asked};
    use freefall_text::text::len;
    use futures_util::future::join;
    use futures_util::stream::LocalBoxStream;
    use serde_json::{Value, json};

    use super::report::MAX_MESSAGE;
    use super::*;
    use crate::session::testing::{World, judged_by_words};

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
    async fn without_internet_it_says_so_and_waits_unless_the_model_is_here() {
        for (model, turns) in [("claude-code:m", 0), ("ollama:m", 1)] {
            let (world, asked) = World::planning(json!({"mode": "background"}), ["press tab\ndone \"moved on\"\n"]);
            world.place.config.online.set(false);
            let how = How {
                model: Some(model.into()),
                ..How::default()
            };
            let wanted = Wanted {
                how,
                ..Wanted::new("go to the next field", Origin::User)
            };
            let started = world.session.planning.start(wanted).unwrap();
            sleep(Duration::from_secs(600)).await;
            assert_eq!(asked.turns(), turns, "{model}");
            assert_eq!(world.app.values("say", "text"), vec![OFFLINE[0]; 1 - turns]);
            world.place.config.online.set(true);
            started.work.await.unwrap();
            assert_eq!(world.app.lines(), ["press tab", "done \"moved on\""]);
        }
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

    /// Played as a model did it: each turn begins with the app. It asked four
    /// times, because the task says "send".
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_message_asks_once_right_before_it_is_sent_or_not_at_all() {
        let turns = [
            "open \"Messages\"\nclick 20 20\n",
            "open \"Messages\"\nclick 60 80\ntype \"I am late\"\n",
            "open \"Messages\"\nclick 60 80\npress return\n",
            "done \"told Bob\"\n",
        ];
        for (origin, asks) in [
            // Another program wants it.
            (Origin::Model, &["Send the message?"][..]),
            (Origin::User, &[]),
        ] {
            let asked = json!({"mode": "drive", "capabilities": ["ax.at"]});
            let world = World::with(asked, ScriptedModel::new(turns), judged_by_words());
            let field = json!({"role": "AXTextArea", "title": "Message", "x": 0, "y": 0, "w": 128, "h": 96});
            world.app.there.replace(Some(field));
            world.app.says_yes.set(true);
            world.app.draws_in.set(Duration::from_millis(1));
            let wanted = Wanted::new("Send Bob a message: I am late", origin);
            world.session.planning.start(wanted).unwrap().work.await.unwrap();
            assert_eq!(world.app.lines().last().unwrap(), "done \"told Bob\"");
            assert_eq!(world.app.values("confirm.request", "summary"), asks, "{origin:?}");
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
    async fn a_task_can_have_a_time_limit() {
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
            let config = Config {
                max_seconds: 120.0,
                ..Config::default()
            };
            let world = World::with(json!({"platform": platform}), ScriptedModel::new([reply]), config);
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
            assert_eq!(
                (&error["code"], &error["tried"]),
                (&json!("timeout"), &json!([])),
                "{message}"
            );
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
        let errors = world.app.heard("error");
        assert_eq!((errors.len(), &errors[0]["code"]), (1, &json!("unverified")));
        assert_eq!(errors[0].get("tried"), None, "it may be done");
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
        assert_eq!(refused("a", How::default()), BUSY.into());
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

        fn stream<'a>(&'a self, _: Asked<'a>) -> LocalBoxStream<'a, Result<String, ModelError>> {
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
