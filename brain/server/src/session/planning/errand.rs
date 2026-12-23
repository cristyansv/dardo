//! A request that a model does as it does things in Live: it writes the whole
//! way at once, and looks again only where it has to. That takes a model that
//! is kept running, which is Claude Code. The planner asks the others.

use std::rc::{Rc, Weak};

use freefall_kernel::job::unless;
use freefall_kernel::{Conversation, Frame, ModelError, StreamTiming};
use freefall_live::{Answer, Errand, Reaches, instructions};
use freefall_planner::{Briefing, Outcome};
use freefall_protocol::{Label, Mode};
use futures_util::StreamExt;
use futures_util::future::{LocalBoxFuture, join};
use futures_util::stream::LocalBoxStream;
use tokio::sync::oneshot;

use super::{How, Planning};
use crate::session::asked::Asked;
use crate::session::board::Ending;
use crate::session::desk::LiveDesk;
use crate::session::floor::Turn;
use crate::session::spoken::Spoken;
use crate::session::workplace::{Cut, cut};

impl Planning {
    /// Has a model started for what the user asks next.
    pub async fn get_ready(&self) {
        let spec = self.place.config.provider.clone();
        if let Some(mut model) = self.for_an_errand(self.place.terms.mode(), &How::default()) {
            // Whoever asks it gets the problem.
            let _ = model.ready().await;
            self.next.replace(Some((spec, model)));
        }
    }

    /// `None`: the planner has to do it. Only Drive has all of the screen to
    /// act on.
    pub(super) fn for_an_errand(&self, mode: Mode, how: &How) -> Option<Box<dyn Conversation>> {
        if mode != Mode::Drive || how.decider.is_some() {
            return None;
        }
        let place = &self.place;
        let spec = how.model.as_ref().unwrap_or(&place.config.provider);
        match self.next.take() {
            Some((ready, model)) if ready == *spec => Some(model),
            _ => {
                let system = instructions(place.terms.platform, Reaches::AsRequest);
                place.services.conversation(spec, &system)
            }
        }
    }

    pub(super) async fn run_errand(
        self: &Rc<Self>,
        task: u64,
        asked: Rc<Asked>,
        turn: Rc<Turn>,
        model: Box<dyn Conversation>,
    ) -> Ending {
        let place = &self.place;
        place.show(Label::Thinking);
        let (title, spec) = (asked.cause().task, model.name().to_owned());
        let Briefing { hints, app_notes } = self.briefing(task, turn.trace());
        let about = app_notes().map(|notes| notes.told().join("\n"));
        let desk = LiveDesk {
            place: place.clone(),
            planning: self.clone(),
            turn: Some(turn.clone()),
            asked,
            spoken: Spoken::new(place.clone(), turn.trace().clone()).into(),
            live: Weak::new(),
        };
        let (begins, began) = oneshot::channel();
        let begins = Some(begins);
        let errand = Errand {
            model: Box::new(Watched { model, begins }),
            finder: desk.finder(None),
            online: place.config.online.clone(),
            steps: place.config.most_turns() as usize,
        };
        let work = errand.run(about.into_iter().chain(hints).collect(), &title);
        // A request that interrupts this one must not wait until a model has
        // started for it. Before the first reply, that would slow this one down.
        let next = async {
            let _ = began.await;
            self.get_ready().await;
        };
        let work = async { join(work, next).await.0 };
        let outcome = match unless(cut(&turn, self.too_late()), work).await {
            Err((Cut::Stopped, _)) => return Ending::Stopped,
            Err((Cut::Late, _)) => Outcome::OutOfTime,
            Ok(Answer::Given(words)) => Outcome::Done {
                summary: Some(words).filter(|words| !words.is_empty()),
            },
            Ok(Answer::Asked(question)) => Outcome::Asked { question },
            Ok(Answer::GaveUp(failure)) => return self.did_not_work(task, &title, &failure),
            Ok(Answer::Unfinished(steps)) => Outcome::OutOfTurns(steps as u32),
            Ok(Answer::Stuck) => Outcome::Stuck(vec![]),
            Ok(Answer::Failed(error)) => Outcome::call_failed(&spec, &error, ""),
        };
        self.remember(task, &title, &outcome, "");
        self.report(task, &outcome, &spec)
    }
}

/// A conversation that drops `begins` when its first reply does.
struct Watched {
    model: Box<dyn Conversation>,
    begins: Option<oneshot::Sender<()>>,
}

impl Conversation for Watched {
    fn name(&self) -> &str {
        self.model.name()
    }

    fn ready(&mut self) -> LocalBoxFuture<'_, Result<bool, ModelError>> {
        self.model.ready()
    }

    fn ask<'a>(
        &'a mut self,
        text: &'a str,
        images: &'a [Rc<Frame>],
        timing: &'a StreamTiming,
    ) -> LocalBoxStream<'a, Result<String, ModelError>> {
        let begins = &mut self.begins;
        Box::pin(
            self.model
                .ask(text, images, timing)
                .inspect(move |_| drop(begins.take())),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_kernel::ModelError;
    use freefall_kernel::online::OFFLINE;
    use freefall_kernel::testing::{Reply, ScriptedModel};
    use freefall_planner::why_unread;
    use freefall_protocol::Origin;
    use freefall_protocol::brain::Unread;
    use serde_json::json;
    use tokio::time::sleep;

    use super::*;
    use crate::session::calls::Call;
    use crate::session::planning::Wanted;
    use crate::session::testing::{World, judged_by_words, named};

    /// The model that is kept running plays `replies`; the planner has none.
    fn world<R: Into<Reply>>(mode: &str, replies: impl IntoIterator<Item = R>) -> (World, Rc<ScriptedModel>) {
        let (world, _) = World::planning(json!({"mode": mode}), [""; 0]);
        let kept = ScriptedModel::new(replies);
        world.services.kept.replace(Some(kept.clone()));
        (world, kept)
    }

    async fn ask(world: &World, wanted: Wanted) -> serde_json::Value {
        let started = world.session.planning.start(wanted).unwrap();
        started.work.await.unwrap();
        // Let the app read the last of it.
        sleep(Duration::from_millis(1)).await;
        json!(world.place.board.describe(started.task).unwrap())
    }

    fn typed(words: &str) -> Wanted {
        Wanted::new(words, Origin::User)
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_whole_way_is_one_reply() {
        let (world, model) = world("drive", ["press tab\npress space\nDONE Checked."]);
        let done = ask(&world, typed("check the box")).await;
        assert_eq!(world.app.lines(), ["press tab", "press space"]);
        assert_eq!((&done["state"], &done["notes"]), (&json!("done"), &json!(["Checked."])));
        assert_eq!(world.app.heard("say"), [json!({"text": "Checked."})]);
        assert_eq!(world.app.labels(), ["Thinking", "Working", "Listening"]);
        let told = model.prompt(0);
        assert!(
            told.contains("[the user asks] check the box") && model.sent.borrow()[0].images == 1,
            "{told}"
        );
        assert!(!world.place.floor.is_busy());
    }

    /// What the model is told, and the lines that ran by the time it answers.
    async fn first_step(terms: serde_json::Value, open: &[&str], words: &str) -> (String, Vec<String>) {
        let slow = Reply {
            before_first: Duration::from_secs(1),
            ..Reply::from("DONE")
        };
        let (world, _) = World::planning(terms, [""; 0]);
        let model = ScriptedModel::new([slow]);
        world.services.kept.replace(Some(model.clone()));
        world.app.apps.replace(vec!["Safari"]);
        world
            .place
            .config
            .open
            .set(open.iter().map(|name| (*name).into()).collect());
        ask(&world, typed(words)).await;
        (model.prompt(0), world.app.lines())
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn an_app_opens_while_the_model_reads_the_request() {
        let terms = || json!({"mode": "drive", "capabilities": ["ax.app"]});
        let (told, lines) = first_step(terms(), &[], "Abre Safari y busca vuelos a Roma").await;
        assert_eq!(lines, ["open \"Safari\""]);
        assert!(told.contains("runs already: open \"Safari\"."), "{told}");
        for (terms, words) in [
            // Nothing here is called so.
            (terms(), "Abre Roma y busca un hotel"),
            // It covers what they mean.
            (terms(), "Abre Safari y resume esta página"),
            // The app cannot say what there is.
            (json!({"mode": "drive"}), "Abre Safari y busca vuelos a Roma"),
        ] {
            let (told, lines) = first_step(terms, &[], words).await;
            assert!(lines.is_empty() && !told.contains("runs already"), "{words}: {told}");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_tab_comes_to_the_front_while_the_model_reads_the_request() {
        let terms = || json!({"mode": "drive", "capabilities": ["ax.app"]});
        let open = &["✳ freefall"][..];
        for words in [
            "Vete a Freefall y dile que siga",
            "Vete a la pestaña de Freefall y dile que siga",
        ] {
            let (told, lines) = first_step(terms(), open, words).await;
            assert_eq!(lines, ["tab \"Freefall\""], "{words}");
            assert!(told.contains("runs already: tab \"Freefall\"."), "{told}");
            assert!(!told.contains('✳'), "what else is open is nobody's business: {told}");
        }
        for (open, words) in [
            (&[][..], "Vete a la pestaña de Freefall y dile que siga"),
            (open, "Vete a la pestaña de Audio y dile que siga"),
            // Its place is not known, nor whether there are so many.
            (open, "Vete al tab dos y dile que siga"),
        ] {
            let (told, lines) = first_step(terms(), open, words).await;
            assert!(lines.is_empty() && !told.contains("runs already"), "{words}: {told}");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn without_internet_it_waits_and_makes_room_for_another() {
        for (last, asks, lines, others) in [
            (
                "then save it",
                "then save it",
                &["press tab"][..],
                "\"check the box\" and \"and the one below it\".",
            ),
            // That needs no model, and then the one before it goes on.
            (
                "next tab",
                "and the one below it",
                &["press control+tab", "press tab"],
                "\"check the box\".",
            ),
        ] {
            let (world, model) = world("drive", ["press tab\nDONE Sent."]);
            world.place.config.online.set(false);
            for words in ["check the box", "and the one below it", last] {
                world.session.planning.begin(typed(words)).await.unwrap();
                sleep(Duration::from_secs(600)).await;
            }
            assert_eq!(
                (model.turns(), world.app.labels().pop()),
                (0, Some("Thinking".to_owned()))
            );
            assert_eq!(world.app.values("say", "text"), [OFFLINE[0]; 3]);
            world.place.config.online.set(true);
            sleep(Duration::from_secs(1)).await;
            assert_eq!(world.app.lines(), lines);
            assert_eq!(model.turns(), 1);
            let told = model.prompt(0);
            assert!(told.contains(&format!("[the user asks] {asks}")), "{told}");
            let others = format!("another one of theirs that was at work: {others}");
            assert!(told.contains(&others), "{told}");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_users_own_words_go_along() {
        let (world, model) = world("drive", ["DONE", "DONE"]);
        ask(&world, typed("look what is new in context")).await;
        assert!(!model.prompt(0).contains("own words"));
        world.place.config.words.set(vec!["Kontext".into()]);
        ask(&world, typed("look what is new in context")).await;
        let told = model.prompt(1);
        assert!(
            told.contains("as they write them: Kontext.") && told.contains("new in context"),
            "{told}"
        );
    }

    /// What the user is asked while a request runs that is these lines, written
    /// by the planner and by the model that is kept running. They say yes.
    async fn questions(asked: &str, lines: &str, can: &[&str], setup: impl Fn(&World)) -> [Vec<String>; 2] {
        let mut questions = [vec![], vec![]];
        for (at_once, questions) in [false, true].into_iter().zip(&mut questions) {
            let planned = ScriptedModel::new([&*format!("{lines}done \"did it\"\n")]);
            let terms = json!({"mode": "drive", "capabilities": can});
            let world = World::with(terms, planned, judged_by_words());
            if at_once {
                let kept = ScriptedModel::new([&*format!("{lines}DONE Did it.")]);
                world.services.kept.replace(Some(kept));
            }
            world.app.says_yes.set(true);
            setup(&world);
            ask(&world, typed(asked)).await;
            *questions = world.app.values("confirm.request", "summary");
        }
        questions
    }

    /// Where nobody knows what a click or a Return does, what was asked says
    /// how risky it is.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_gate_hears_what_was_asked_whoever_writes_the_lines() {
        const MESSAGE: &str = "press cmd+n\ntype \"Bob\"\npress return\ntype \"I am late\"\npress return\n";
        const CLICK: &str = "click 10 10\n";
        for (asked, lines, asks) in [
            // They said so.
            ("Send Bob a message: I am late", MESSAGE, 0),
            ("Delete the last report", CLICK, 0),
            ("Note down that Bob is late", MESSAGE, 0),
            ("Open the last report", CLICK, 0),
            ("Pay the invoice of March", CLICK, 1),
        ] {
            for questions in questions(asked, lines, &[], |_| {}).await {
                assert_eq!(questions.len(), asks, "{asked}: {questions:?}");
            }
        }
    }

    /// Mail throws a letter away with it and asks nothing.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_nobody_said_to_delete_asks_before_the_delete_key() {
        let app = |world: &World| {
            let letter = named("AXRow", "Ana, Lunch on Friday");
            world.app.there.replace(Some(letter.clone()));
            world.app.focused.replace(Some(letter));
        };
        let lines = "click 10 10\npress delete\n";
        let asks = ["Delete “Ana, Lunch on Friday”?"];
        for (asked, expected) in [
            ("Delete the email from Ana", &[][..]),
            ("Borra el correo de Ana", &[]),
            ("Answer the email from Ana", &asks),
            ("Go back to the list", &asks),
            ("Contesta al correo de Ana", &["¿Borro «Ana, Lunch on Friday»?"]),
        ] {
            for questions in questions(asked, lines, &["ax.at", "ax.focus"], app).await {
                assert_eq!(questions, expected, "{asked}");
            }
        }
    }

    /// The way everybody fills in a form: the name, Tab, the password.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_password_asks_after_a_tab_as_after_a_click() {
        for lines in [
            "click 10 10\ntype \"hunter2\"\n",
            "click 10 10\npress tab\ntype \"hunter2\"\n",
        ] {
            let app = |world: &World| {
                let password = named("AXSecureTextField", "Password");
                let clicked = if lines.contains("tab") {
                    named("AXTextField", "Name")
                } else {
                    password.clone()
                };
                world.app.there.replace(Some(clicked));
                world.app.focused.replace(Some(password));
            };
            for questions in questions("fill in what Bob uses", lines, &["ax.at", "ax.focus"], app).await {
                assert_eq!(questions, ["Type your password?"], "{lines}");
            }
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn when_it_is_over_the_app_has_forgotten_where_it_worked() {
        let (world, _) = world("drive", ["press tab\nDONE"]);
        ask(&world, typed("check the box")).await;
        let lines = vec!["press tab".into()];
        world.session.call(Call::Act { lines }).await.unwrap();
        assert_eq!(world.app.lines(), ["press tab", "press tab"]);
        assert!(world.app.heard("live.activity").is_empty(), "nobody has to say it");
    }

    /// It waits in Claude Code, which compacts its conversation: the app presses
    /// no key for it.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_no_key_can_hurry_is_never_said_to_be_sent() {
        for words in ["y envía", "envíalo", "send it"] {
            let replies = ["press ctrl+x\npress ctrl+s\nDONE Enviado.", "DONE Está en la cola."];
            let (world, model) = world("drive", replies);
            world.app.fails.borrow_mut().push_back("compacting");
            let done = ask(&world, typed(words)).await;
            assert_eq!(world.app.lines(), ["press control+x"], "{words}");
            assert_eq!(world.app.heard("say"), [json!({"text": "Está en la cola."})], "{words}");
            assert_eq!(done["notes"], json!(["Está en la cola."]), "{words}");
            let told = model.prompt(1);
            assert!(told.contains("goes by itself when that is done"), "{told}");
        }
    }

    /// The key went out, and Claude Code answers something else first.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_waits_in_a_queue_is_never_said_to_be_sent() {
        let replies = ["type \"go on\"\npress return\nDONE Sent.", "DONE It is in the queue."];
        let (world, model) = world("drive", replies);
        world.app.unread.set(Some(Unread::Queued));
        ask(&world, typed("tell Claude to go on")).await;
        assert_eq!(world.app.values("say", "text"), ["It is in the queue."]);
        let told = model.prompt(1);
        assert!(told.contains(why_unread(Unread::Queued)), "{told}");
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_question_and_a_failure_end_the_task_as_such() {
        let (world, _) = world("drive", ["Which Marta?"]);
        ask(&world, typed("text Marta")).await;
        let reports = world.place.board.reports(1);
        assert_eq!(reports[0]["outcome"], "needs_input");

        let (world, _) = self::world("drive", [ModelError::other("no network")]);
        let failed = ask(&world, typed("text Marta")).await;
        assert_eq!(failed["state"], "stopped");
        let error = &world.app.heard("error")[0];
        assert!(error["message"].as_str().unwrap().contains("no network"), "{error}");
        assert_eq!((&error["code"], &error["tried"]), (&json!("error"), &json!([])));
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_did_not_work_is_told_with_what_was_tried() {
        let failed = "failed \"I cannot find it.\" \"Look in Downloads: it is not there\"";
        let (world, model) = world("drive", ["press tab", failed, "DONE"]);
        world.session.planning.memory.set("likes tea").unwrap();
        let ended = ask(&world, typed("send the contract to Ana")).await;
        assert_eq!(
            (&ended["state"], &ended["notes"]),
            (&json!("stopped"), &json!(["I cannot find it."]))
        );
        let tried = ["Look in Downloads: it is not there"];
        let error = json!({"code": "failed", "message": "I cannot find it.", "tried": tried});
        assert_eq!(world.app.heard("error"), [error]);
        assert!(world.app.heard("say").is_empty(), "once is enough");
        // The next one need not try the same. That card was no drawing of it.
        world
            .say("draw.event", json!({"kind": "dismissed", "by": "user"}))
            .await;
        ask(&world, typed("look for it again")).await;
        let told = model.prompt(2);
        let result = "result: not finished (stopped); I cannot find it. Tried: Look in Downloads: it is not there";
        assert!(told.contains(result) && !told.contains("dismissed"), "{told}");
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_stop_ends_it_in_the_middle_of_a_line() {
        let (world, _) = world("drive", ["press tab\npress space\nDONE"]);
        world.app.takes.set(Duration::from_secs(3));
        let started = world.session.planning.start(typed("check the box")).unwrap();
        sleep(Duration::from_secs(1)).await;
        let nack = json!({"scope": "user-input", "cmd_ids": [], "released": []});
        world.say("computer.input.nack", nack).await;
        started.work.await.unwrap();
        assert_eq!(world.app.lines(), ["press tab"]);
        assert_eq!(
            json!(world.place.board.describe(started.task).unwrap())["state"],
            "stopped"
        );
        assert!(!world.place.floor.is_busy());
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_planner_keeps_what_is_not_for_an_errand() {
        for mode in ["background", "guide"] {
            let (world, model) = world(mode, ["DONE"]);
            ask(&world, typed("tidy up")).await;
            assert_eq!(model.turns(), 0, "{mode}");
            assert_eq!(world.services.asked.borrow()[0], "claude-code:m");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_next_request_finds_a_model_that_has_started() {
        let (world, model) = world("drive", ["DONE One.", "DONE Two."]);
        let planning = &world.session.planning;
        ask(&world, typed("tidy up")).await;
        let (spec, _) = planning.next.take().expect("one is ready");
        assert_eq!(spec, "claude-code:m");
        planning.get_ready().await;
        ask(&world, typed("tidy up again")).await;
        assert_eq!(model.turns(), 2);
    }

    /// The start of its program would be the longest part of it.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_request_that_interrupts_another_waits_for_no_start() {
        let thinks = Reply {
            before_first: Duration::from_secs(9999),
            ..Reply::from("DONE")
        };
        let replies = ["press tab".into(), thinks, "press space\nDONE".into()];
        let (world, _) = world::<Reply>("drive", replies);
        let start = Duration::from_secs(9);
        world.services.starts_in.set(start);
        for (words, lines) in [
            ("check the box", &["press tab"][..]),
            ("check the other box", &["press tab", "press space"]),
        ] {
            sleep(start).await;
            world.session.planning.begin(typed(words)).await.unwrap();
            sleep(Duration::from_secs(1)).await;
            assert_eq!(world.app.lines(), lines, "{words}");
        }
    }
}
