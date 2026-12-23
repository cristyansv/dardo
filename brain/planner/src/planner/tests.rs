use std::time::Duration;

use freefall_kernel::decider::{NOT_SHOWN, NOTHING_TO_SEE, SHOWN};
use freefall_kernel::testing::{Reply as Script, ScriptedDecider, ScriptedModel};
use freefall_kernel::{FrameRing, ModelError, SessionClock};
use freefall_lines::Command;
use freefall_protocol::Mode;
use futures_util::future::join;
use tokio::task::LocalSet;
use tokio::time::sleep;

use super::ask::CUT_OFF;
use super::*;
use crate::circles::AGAIN;
use crate::journal::Journal;
use crate::settings::Settings;
use crate::story::Ended;
use crate::testing::{World, frame_at, screen, settings};

const CLICK: &str = "click 10 10\n";
const DONE: &str = "done \"it is open\"\n";

struct Run {
    world: World,
    model: Rc<ScriptedModel>,
    outcome: Outcome,
}

impl Run {
    fn ran(&self) -> Vec<String> {
        self.world.hands.ran()
    }

    /// What turn `n` heard.
    fn prompt(&self, n: usize) -> String {
        self.model.prompt(n - 1)
    }
}

fn planner(world: &World, model: &Rc<ScriptedModel>) -> Planner {
    let decider: Rc<dyn Decider> = world.decider.clone();
    let briefing = Briefing {
        hints: vec!["remember this".into()],
        app_notes: Box::new(|| None),
    };
    let minds = Minds {
        model: model.clone(),
        online: world.online.clone(),
        checker: Some(decider.clone()),
        decider: Some(decider),
    };
    Planner::new(world.runner(), minds, briefing)
}

async fn run<R: Into<Script>>(world: World, replies: impl IntoIterator<Item = R>) -> Run {
    let model = ScriptedModel::new(replies);
    let outcome = LocalSet::new().run_until(planner(&world, &model).run()).await;
    Run { world, model, outcome }
}

fn done(summary: &str) -> Outcome {
    Outcome::Done {
        summary: Some(summary.into()),
    }
}

#[tokio::test(start_paused = true)]
async fn a_task_in_one_turn() {
    let run = run(World::new(settings()), ["open \"Notes\"\ndone \"it is open\"\n"]).await;
    assert_eq!((run.outcome.clone(), run.model.turns()), (done("it is open"), 1));
    assert_eq!(run.ran(), ["open \"Notes\"", "done \"it is open\""]);
    let prompt = run.prompt(1);
    assert!(
        prompt.starts_with("Task: open Notes\n") && prompt.contains("remember this"),
        "{prompt}"
    );
}

#[tokio::test(start_paused = true)]
async fn lines_run_while_the_model_is_still_writing() {
    let world = World::new(settings());
    let reply = Script {
        deltas: [CLICK, "wait 5\n", DONE].map(Into::into).into(),
        between: Duration::from_secs(2),
        ..Script::default()
    };
    let model = ScriptedModel::new([reply]);
    let (ring, planner) = (world.ring.clone(), planner(&world, &model));
    LocalSet::new().run_until(planner.run()).await;
    // The click changed the screen long before the reply ended at 4 s.
    assert!(ring.changed_after(0.0).unwrap().t < 0.1);
}

/// When a journal was told what, in milliseconds.
struct Told(SessionClock, RefCell<Vec<(u64, String)>>);

impl Told {
    fn hears(&self, what: impl Into<String>) {
        let ms = (self.0.now() * 1000.0).round() as u64;
        self.1.borrow_mut().push((ms, what.into()));
    }
}

impl Journal for Told {
    fn note(&self, _: &'static str, _: serde_json::Value) {}

    fn asks(&self) {
        self.hears("asks");
    }

    fn writes(&self) {
        self.hears("writes");
    }

    fn rejected(&self, line: &str, why: &str) {
        self.hears(format!("rejected {line}: {why}"));
    }

    fn ended(&self, _: &Command, line: &Ended) {
        self.hears(line.to_string());
    }
}

#[tokio::test(start_paused = true)]
async fn a_journal_hears_when_the_model_is_asked_and_writes_and_how_each_line_ended() {
    let mut world = World::new(settings());
    world.hands.fails.borrow_mut().extend([None, Some("no_echo")]);
    let told = Rc::new(Told(world.clock, RefCell::default()));
    world.journal = told.clone();
    let reply = Script {
        deltas: [CLICK, "type \"hi\"\nclick 1\n"].map(Into::into).into(),
        before_first: Duration::from_millis(700),
        between: Duration::from_millis(400),
        ..Script::default()
    };
    run(world, [reply]).await;
    let told = told.1.borrow();
    assert_eq!(told[0], (0, "asks".into()));
    let of = |what: &str| {
        told.iter()
            .filter(|(_, it)| it.starts_with(what))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(of("writes").iter().map(|(ms, _)| *ms).collect::<Vec<_>>(), [700, 1100]);
    assert_eq!(of("click"), [(705, "click 10 10 (ok)".into())]);
    assert_eq!(of("type")[0].1, "type \"hi\" (error: no_echo)");
    assert!(of("rejected click 1: ")[0].0 == 1100, "{told:?}");
}

#[tokio::test(start_paused = true)]
async fn the_model_hears_what_happened_and_sees_the_new_screen() {
    let world = World::new(settings());
    world.decider.probability.set(0.6);
    let run = run(world, [CLICK, "press return\ndone \"sent\"\n"]).await;
    assert_eq!((run.outcome.clone(), run.model.turns()), (done("sent"), 2));
    assert!(
        run.prompt(2).contains("Confirmed commands: click 10 10 (ok)"),
        "{}",
        run.prompt(2)
    );
}

#[tokio::test(start_paused = true)]
async fn a_question_for_the_user_ends_the_run() {
    let run = run(World::new(settings()), ["say \"Which Ana?\"\n"]).await;
    assert_eq!(
        run.outcome,
        Outcome::Asked {
            question: "Which Ana?".into()
        }
    );
}

/// "Wait, save it first": what they say instead of a yes is what they want now.
#[tokio::test(start_paused = true)]
async fn what_they_say_to_a_line_that_asks_is_heard_in_the_next_turn() {
    let world = World::new(settings());
    world.user.says.replace(["espera, guarda antes".to_owned()].into());
    let replies = [
        "press cmd+q\npress tab\ndone \"tidy\"\n",
        "press cmd+s\npress cmd+q\ndone \"saved\"\n",
    ];
    let run = run(world, replies).await;
    assert_eq!(run.outcome, done("saved"));
    assert_eq!(run.ran(), ["press cmd+s", "press cmd+q", "done \"saved\""]);
    assert_eq!(run.world.user.asked.borrow().len(), 2);
    let told = run.prompt(2);
    let said = "press cmd+q (not run: the user was asked about it, and said this instead: \"espera, guarda antes\")";
    assert!(told.contains(said) && told.contains("waits for their yes"), "{told}");
}

#[tokio::test(start_paused = true)]
async fn done_is_not_believed_when_the_screen_does_not_show_it() {
    let world = World::new(Settings {
        max_turns: 2,
        ..settings()
    });
    world.decider.probability.set(0.6);
    *world.decider.choice.borrow_mut() = Some(NOT_SHOWN.into());
    let run = run(
        world,
        [format!("{CLICK}{DONE}").as_str(), "press tab\ndone \"now it is\"\n"],
    )
    .await;
    assert!(
        run.prompt(2)
            .contains("You wrote done, but the screen does not show it.")
    );
    let Outcome::Unverified { claim, why } = run.outcome else {
        panic!("{:?}", run.outcome)
    };
    assert!(claim == "now it is" && why.ends_with("no turns left"), "{why}");
}

/// Sending a message twice is worse than not being sure.
#[tokio::test(start_paused = true)]
async fn nobody_has_to_do_again_what_leaves_no_trace() {
    let sends = format!("{CLICK}{DONE}");
    let first = [sends.as_str(), "inspect 0 0 50 50\n", DONE, CLICK];
    for (said, turns, why) in [
        (
            NOTHING_TO_SEE,
            1,
            "the model said done, and nothing on the screen could show it",
        ),
        (NOT_SHOWN, 3, "the model said done, but the screen does not show it"),
    ] {
        let world = World::new(settings());
        world.decider.probability.set(0.6);
        *world.decider.choice.borrow_mut() = Some(said.into());
        let run = run(world, first).await;
        let unverified = Outcome::Unverified {
            claim: "it is open".into(),
            why: why.into(),
        };
        assert_eq!((run.outcome.clone(), run.model.turns()), (unverified, turns), "{said}");
        assert_eq!(run.ran().iter().filter(|line| line.starts_with("click")).count(), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn without_a_decider_the_checker_looks_once_at_the_end() {
    let world = World::new(settings());
    let model = ScriptedModel::new([CLICK, CLICK, DONE]);
    let checker = Rc::new(ScriptedDecider::default());
    let mut planner = planner(&world, &model);
    planner.minds.decider = None;
    planner.minds.checker = Some(checker.clone());
    let outcome = LocalSet::new().run_until(planner.run()).await;
    assert_eq!((outcome, model.turns()), (done("it is open"), 3));
    assert_eq!(*checker.asked.borrow(), [["shown"]]);
}

#[tokio::test(start_paused = true)]
async fn a_claim_that_nothing_can_check_is_told_as_such() {
    let world = World::new(settings());
    let mut planner = planner(&world, &ScriptedModel::new([format!("{CLICK}{DONE}").as_str()]));
    planner.minds.decider = None;
    planner.minds.checker = None;
    let outcome = LocalSet::new().run_until(planner.run()).await;
    let Outcome::Unverified { why, .. } = outcome else {
        panic!("{outcome:?}")
    };
    assert_eq!(why, "the model said done, and nothing could check it");
}

#[tokio::test(start_paused = true)]
async fn done_after_a_click_that_did_nothing_is_not_done() {
    let world = World::new(settings());
    world.hands.reacts.set(false);
    let model = ScriptedModel::new([format!("{CLICK}{DONE}").as_str(), DONE]);
    let mut planner = planner(&world, &model);
    planner.minds.decider = None;
    planner.minds.checker = None;
    let outcome = LocalSet::new().run_until(planner.run()).await;
    let prompt = model.prompt(1);
    assert!(
        prompt.contains("No visible screen change after click 10 10"),
        "{prompt}"
    );
    assert!(prompt.contains("the last action changed nothing on screen"));
    assert!(matches!(outcome, Outcome::Unverified { .. }) && model.turns() == 2);
}

/// Some buttons change nothing one can see. The checker knows them.
#[tokio::test(start_paused = true)]
async fn whoever_looks_at_the_screen_also_judges_a_click_that_changed_nothing() {
    for (said, verified) in [(SHOWN, true), (NOTHING_TO_SEE, false)] {
        let world = World::new(settings());
        world.hands.reacts.set(false);
        *world.decider.choice.borrow_mut() = Some(said.into());
        let run = run(world, [format!("{CLICK}{DONE}").as_str(), CLICK]).await;
        assert_eq!(
            (run.outcome == done("it is open"), run.model.turns()),
            (verified, 1),
            "{said}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_task_the_screen_shows_complete_ends_without_another_turn() {
    let world = World::new(settings());
    world.decider.probability.set(0.9);
    let run = run(world, [CLICK, "click 99 99\n"]).await;
    assert_eq!(run.outcome, Outcome::Done { summary: None });
    assert_eq!(run.ran(), ["click 10 10"]);
}

#[tokio::test(start_paused = true)]
async fn a_busy_model_is_asked_once_more_with_the_same_news() {
    let world = World::new(settings());
    world.decider.probability.set(0.6);
    let busy = || ModelError::status(503, None, "busy");
    let replies = [Script::from("click 10 10\nclick 5000 1\n"), busy().into(), DONE.into()];
    let first = run(world, replies).await;
    assert_eq!((first.outcome.clone(), first.model.turns()), (done("it is open"), 3));
    assert!(first.prompt(2).contains("rejected") && first.prompt(3).contains("rejected"));

    let second = run(World::new(settings()), [busy(), busy()]).await;
    let Outcome::Failed { why, model, .. } = second.outcome else {
        panic!("{:?}", second.outcome)
    };
    assert!(why.contains("after one retry") && model.is_some(), "{why}");
}

#[tokio::test(start_paused = true)]
async fn a_call_that_breaks_after_a_line_ran_is_not_repeated() {
    let breaks = |error| {
        let reply = Script {
            error: Some(error),
            ..CLICK.into()
        };
        run(World::new(settings()), [reply, DONE.into()])
    };
    let run = breaks(ModelError::other("refused")).await;
    assert!(matches!(run.outcome, Outcome::Failed { .. }) && run.model.turns() == 1);
    // It goes on from there.
    let run = breaks(ModelError::network("reset")).await;
    assert_eq!((run.outcome.clone(), run.model.turns()), (done("it is open"), 2));
    let told = run.prompt(2);
    assert!(told.contains(CUT_OFF) && told.contains("click 10 10"), "{told}");
}

/// The internet goes as soon as the model was asked so many times, for ten
/// minutes.
async fn run_offline(replies: impl IntoIterator<Item = Script>, asked: usize) -> Run {
    let world = World::new(settings());
    world.decider.probability.set(0.6);
    let model = ScriptedModel::new(replies);
    let planner = planner(&world, &model);
    let goes = async {
        while model.turns() < asked {
            sleep(Duration::from_millis(100)).await;
        }
        world.online.set(false);
        sleep(Duration::from_secs(600)).await;
        assert_eq!(model.turns(), asked, "not meanwhile");
        world.online.set(true);
    };
    let ((), outcome) = LocalSet::new().run_until(join(goes, planner.run())).await;
    Run { world, model, outcome }
}

/// A program may say it before anybody is sure.
fn no_way() -> Script {
    Script {
        before_first: Duration::from_secs(1),
        between: Duration::from_secs(1),
        ..ModelError::other("no way to it").into()
    }
}

#[tokio::test(start_paused = true)]
async fn without_internet_a_run_waits() {
    let run = run_offline([DONE.into()], 0).await;
    assert_eq!((run.outcome.clone(), run.model.turns()), (done("it is open"), 1));
}

#[tokio::test(start_paused = true)]
async fn a_reply_that_loses_the_internet_goes_on_from_what_it_did() {
    let long = Script {
        deltas: [CLICK, "click 20 20\n"].map(Into::into).into(),
        between: Duration::from_secs(9),
        ..Script::default()
    };
    let fails = Script {
        deltas: vec![CLICK.into()],
        before_first: Duration::ZERO,
        ..no_way()
    };
    for reply in [long, fails] {
        let run = run_offline([reply, DONE.into()], 1).await;
        assert_eq!((run.outcome.clone(), run.model.turns()), (done("it is open"), 2));
        assert_eq!(run.ran(), ["click 10 10", "done \"it is open\""]);
        assert!(run.prompt(2).contains(CUT_OFF));
    }
}

/// It has written nothing yet.
#[tokio::test(start_paused = true)]
async fn a_model_that_loses_the_internet_is_asked_again_with_the_same_news() {
    let late = Script {
        before_first: Duration::from_secs(9),
        ..DONE.into()
    };
    for reply in [late, no_way()] {
        let run = run_offline(["click 10 10\nclick 5000 1\n".into(), reply, DONE.into()], 2).await;
        assert_eq!((run.outcome.clone(), run.model.turns()), (done("it is open"), 3));
        assert!(run.prompt(2).contains("rejected"));
        let told = run.prompt(3);
        assert!(told.contains("rejected") && !told.contains(CUT_OFF), "{told}");
    }
}

#[tokio::test(start_paused = true)]
async fn going_round_in_circles_ends_the_run() {
    let world = World::new(settings());
    world.hands.reacts.set(false);
    world.decider.probability.set(0.3);
    let run = run(world, [CLICK; 6]).await;
    assert_eq!(run.outcome, Outcome::Stuck(vec!["click 10 10".into()]));
    assert_eq!((run.ran().len(), run.model.turns()), (2, 3));
    assert!(run.prompt(3).contains("exactly the same actions"));
}

/// It opens a menu, closes it, and opens it again. The limits of the turns and
/// of the time are for whoever wants them.
#[tokio::test(start_paused = true)]
async fn a_longer_circle_ends_the_run_too() {
    let world = World::new(Settings {
        max_turns: u32::MAX,
        max_time: Duration::MAX,
        ..settings()
    });
    world.hands.reacts.set(false);
    world.decider.probability.set(0.3);
    let run = run(world, ["click 10 10\n", "press escape\n"].into_iter().cycle().take(20)).await;
    assert_eq!((run.outcome.as_str(), run.model.turns()), ("stuck", 5));
    assert!(run.prompt(4).contains(AGAIN) && run.prompt(4).ends_with("Turn 4. Reply with command lines only."));
}

#[tokio::test(start_paused = true)]
async fn turns_and_time_run_out() {
    let short = |settings| {
        let world = World::new(settings);
        world.decider.probability.set(0.3);
        world
    };
    let clicks = ["click 1 1\n", "click 2 2\n", "click 3 3\n"];
    let turns = run(
        short(Settings {
            max_turns: 3,
            ..settings()
        }),
        clicks,
    )
    .await;
    assert_eq!(turns.outcome, Outcome::OutOfTurns(3));
    let slow = clicks.map(|c| Script {
        before_first: Duration::from_secs(40),
        ..c.into()
    });
    let time = run(short(settings()), slow).await;
    assert_eq!((time.outcome, time.model.turns()), (Outcome::OutOfTime, 2));
}

#[tokio::test(start_paused = true)]
async fn a_stop_ends_the_run_at_once_and_lets_the_mouse_go() {
    let world = World::new(settings());
    let reply = Script {
        deltas: ["move 5 5\nhold mouse\nmove 50 50\n", "release mouse\n"]
            .map(Into::into)
            .into(),
        between: Duration::from_secs(20),
        ..Script::default()
    };
    let model = ScriptedModel::new([reply]);
    let planner = planner(&world, &model);
    let start = Instant::now();
    let stop = async {
        sleep(Duration::from_secs(1)).await;
        planner.runner.stop("you said stop");
    };
    let (outcome, ()) = LocalSet::new()
        .run_until(futures_util::future::join(planner.run(), stop))
        .await;
    assert_eq!(outcome, Outcome::Stopped("you said stop".into()));
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(world.hands.ran()[3..], ["move 5 5", "release mouse"]);
}

#[tokio::test(start_paused = true)]
async fn a_screen_that_changes_by_itself_ends_the_turn() {
    let world = World::new(settings());
    let reply = Script {
        deltas: ["wait 5\n", "click 10 10\n"].map(Into::into).into(),
        between: Duration::from_secs(5),
        ..Script::default()
    };
    let model = ScriptedModel::new([reply, DONE.into()]);
    let (planner, ring) = (planner(&world, &model), world.ring.clone());
    let dialog = async {
        sleep(Duration::from_secs(2)).await;
        ring.push(frame_at(2, 2.0));
    };
    let (outcome, ()) = LocalSet::new()
        .run_until(futures_util::future::join(planner.run(), dialog))
        .await;
    assert_eq!((outcome, model.turns()), (done("it is open"), 2));
    assert_eq!(world.hands.ran(), ["wait 5", "done \"it is open\""]);
    assert!(model.prompt(1).contains("The screen changed unexpectedly"));
}

#[tokio::test(start_paused = true)]
async fn a_run_waits_while_the_client_holds_the_screen() {
    let world = World::new(settings());
    world.hold.report(Some("a password field".into()));
    let (hold, ring) = (world.hold.clone(), world.ring.clone());
    let model = ScriptedModel::new([DONE, DONE]);
    let first = planner(&world, &model);
    let resume = async {
        sleep(Duration::from_secs(10)).await;
        hold.report(None);
        ring.notify();
        let mut frame = frame_at(2, 10.0);
        frame.hold_generation = hold.mark();
        ring.push(frame);
    };
    let (outcome, ()) = LocalSet::new()
        .run_until(futures_util::future::join(first.run(), resume))
        .await;
    assert_eq!(outcome, done("it is open"));

    world.hold.report(Some("a password field".into()));
    let outcome = LocalSet::new().run_until(planner(&world, &model).run()).await;
    assert!(
        outcome
            .problem()
            .unwrap()
            .contains("stopped sending the screen: a password field")
    );
}

#[tokio::test(start_paused = true)]
async fn a_run_says_why_it_never_saw_the_screen() {
    for (kept_back, why) in [
        (None, LATE),
        (
            Some("a password field"),
            "the app stopped sending the screen: a password field",
        ),
    ] {
        let world = World {
            ring: Rc::new(FrameRing::new(8)),
            ..World::new(settings())
        };
        world.hold.report(kept_back.map(Into::into));
        let model = ScriptedModel::new([DONE]);
        let outcome = LocalSet::new().run_until(planner(&world, &model).run()).await;
        assert!(outcome.problem().unwrap().contains(why), "{outcome:?}");
        assert_eq!(model.turns(), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn guide_answers_once_and_looks_closer_when_it_asks_to() {
    let guide = || {
        World::new(Settings {
            mode: Mode::Guide,
            ..settings()
        })
    };
    let answered = run(guide(), ["say \"Click Send\"\n", "say \"again\"\n"]).await;
    assert_eq!((answered.outcome, answered.model.turns()), (done("Click Send"), 1));

    let world = guide();
    world.ring.push(screen(2, 0.0, None));
    let looked = run(world, ["inspect 10 10 100 100\n", "say \"It is blue\"\n"]).await;
    assert_eq!((looked.outcome.clone(), looked.model.turns()), (done("It is blue"), 2));
    assert_eq!(looked.model.sent.borrow()[1].images, 2);
    assert!(looked.prompt(2).contains("Image 2 shows inspect (10, 10, 110, 110)"));

    let refused = run(guide(), ["click 1 1\n", "say \"Click it\"\n"]).await;
    assert!(refused.model.turns() == 2 && refused.prompt(2).contains("Guide mode never acts"));
}

#[tokio::test(start_paused = true)]
async fn opening_an_app_is_done_only_when_it_is_in_front() {
    let world = World::new(Settings {
        max_turns: 1,
        ..settings()
    });
    world.hands.report.borrow_mut().front_app = Some("Slack".into());
    let run = run(world, ["open \"Notes\"\ndone \"it is open\"\n"]).await;
    assert!(run.outcome.problem().unwrap().contains("\"Notes\" is not in front"));
}
