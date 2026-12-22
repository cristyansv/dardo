//! What the model writes to have something done: one command on each line.

use std::fmt::Display;
use std::time::Duration;

use freefall_kernel::SessionClock;
use freefall_lines::{Grammar, Point, Verb, is_verb, said, verb_of};
use freefall_text::text::prefix;

use crate::eyes::Eyes;
use crate::targets::{ends, has_to_look};
use crate::tools::{Tools, Turn};

/// Of a command, when the model is told what came of it, in characters. It
/// knows what it wrote.
const MAX_LINE: usize = 160;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// On the screen, in the words of [`freefall_lines`]. `@"Send"` in it is
    /// the place of what is called so.
    Act(String),
    /// Until the screen has done what the last command makes it do, and for so
    /// long at most.
    Wait(Duration),
    /// A job for the planner.
    Delegate(String),
    /// A task for later.
    Task(String),
    /// Which tasks there are.
    Tasks,
    /// Nothing goes on that works for the user.
    Stop,
}

/// What came of a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub went_well: bool,
    /// For the model.
    pub told: String,
}

impl Command {
    /// `None`: these are words for the user, and those begin with a capital
    /// letter. The error says what the model wrote wrong.
    pub fn read(line: &str) -> Option<Result<Command, String>> {
        let line = line.trim_start_matches(|c: char| !c.is_alphabetic());
        if !line.starts_with(char::is_lowercase) {
            return None;
        }
        let rest = line.split_once(char::is_whitespace).map_or("", |(_, rest)| rest);
        let rest = rest.trim_matches(['`', ' ']);
        let words = |of: fn(String) -> Command| match said(rest) {
            Ok(words) if words.is_empty() => Err("it needs text in quotes".into()),
            Ok(words) => Ok(of(words)),
            Err(why) => Err(why.to_owned()),
        };
        Some(match &*verb_of(line)? {
            "delegate" => words(Command::Delegate),
            "task" => words(Command::Task),
            "tasks" if rest.is_empty() => Ok(Command::Tasks),
            "stop" if rest.is_empty() => Ok(Command::Stop),
            "wait" => Ok(wait(line)),
            verb if is_verb(verb) => Ok(Command::Act(line.to_owned())),
            _ => return None,
        })
    }

    /// Where it clicks, drags or scrolls, when it says so in pixels.
    pub fn points(&self) -> Vec<Point> {
        match self {
            Command::Act(line) => ends(line),
            _ => vec![],
        }
    }
}

/// What is wrong with it is for the grammar to say.
fn wait(line: &str) -> Command {
    let read = Grammar::default().read(line);
    match read.map(|read| read.map(|line| line.verb)) {
        Some(Ok(Verb::Wait(ms))) => Command::Wait(Duration::from_millis(ms)),
        _ => Command::Act(line.to_owned()),
    }
}

impl Outcome {
    /// `how` it ended, or why it did not.
    pub fn new(line: &str, went_well: bool, how: impl Display) -> Outcome {
        Outcome {
            went_well,
            told: format!("{} ({how})", prefix(line, MAX_LINE)),
        }
    }
}

/// Does the commands of one reply, one after another.
pub struct Doer<'a> {
    tools: &'a Tools,
    eyes: &'a Eyes,
    clock: SessionClock,
    /// When the last command on the screen ended.
    pub acted: Option<f64>,
    /// From the first command on the screen: nothing else acts between two of
    /// them.
    turn: Option<Turn<'a>>,
}

impl<'a> Doer<'a> {
    pub fn new(tools: &'a Tools, eyes: &'a Eyes, clock: SessionClock) -> Doer<'a> {
        Doer {
            tools,
            eyes,
            clock,
            acted: None,
            turn: None,
        }
    }

    /// `line`: the command as the model wrote it.
    pub async fn run(&mut self, line: &str, command: &Command) -> Outcome {
        let how = match command {
            Command::Act(line) => {
                let began = self.clock.now();
                let outcome = self.act(line).await;
                // What `open` opens is there when it ends, so the screen may
                // have changed for the last time by then.
                let opens = verb_of(line).is_some_and(|verb| verb == "open");
                self.acted = Some(if opens { began } else { self.clock.now() });
                return outcome;
            }
            Command::Wait(limit) => {
                let since = self.acted.unwrap_or_else(|| self.clock.now());
                self.eyes.settle(since, *limit).await;
                Ok("ok".into())
            }
            Command::Delegate(job) => {
                // The planner takes it.
                self.turn = None;
                let task = self.tools.delegate(job);
                task.map(|task| format!("the planner works on it as task #{task}; you get a note when it ends"))
            }
            Command::Task(title) => Ok(format!("noted as task #{}", self.tools.add_task(title))),
            Command::Tasks => Ok(self.tools.tasks().to_string()),
            Command::Stop => {
                // It waits until nobody has it.
                self.turn = None;
                self.tools.stop().await;
                Ok("ok".into())
            }
        };
        match how {
            Ok(how) => Outcome::new(line, true, how),
            Err(why) => Outcome::new(line, false, why),
        }
    }

    async fn act(&mut self, line: &str) -> Outcome {
        if self.turn.is_none() {
            self.turn = match self.tools.take_turn() {
                Ok(turn) => Some(turn),
                Err(why) => return Outcome::new(line, false, why),
            };
        }
        // It may be what the command before this one brings: something else
        // of that name could be there until then, and a menu still moves.
        if let Some(t) = self.acted.filter(|_| has_to_look(line)) {
            self.eyes.settled(t).await;
        }
        let turn = self.turn.as_ref().expect("it was taken");
        match turn.act(line).await {
            Ok(ended) => {
                let on = ended.on.iter().map(|name| format!(" on {name}")).collect::<String>();
                Outcome::new(&format!("{}{on}", ended.line), ended.ran(), ended.how)
            }
            Err(why) => Outcome::new(line, false, why),
        }
    }
}

#[cfg(test)]
mod tests {
    use freefall_planner::How;
    use futures_util::future::join;
    use tokio::sync::mpsc::unbounded_channel;
    use tokio::task::LocalSet;
    use tokio::time::{Instant, sleep};

    use super::*;
    use crate::desk::Desk;
    use crate::testing::{World, button};

    fn read(line: &str) -> Command {
        Command::read(line).unwrap().unwrap()
    }

    #[test]
    fn a_command_is_in_small_letters_and_words_are_not() {
        for (line, command) in [
            ("click 640 212", Command::Act("click 640 212".into())),
            ("- `click 640 212`", Command::Act("click 640 212`".into())),
            ("2. press enter", Command::Act("press enter".into())),
            ("doubleclick @\"Mail\"", Command::Act("doubleclick @\"Mail\"".into())),
            ("circle 640 212 30", Command::Act("circle 640 212 30".into())),
            ("wait 800", Command::Wait(Duration::from_millis(800))),
            ("wait a bit", Command::Act("wait a bit".into())),
            ("delegate \"tidy \\\"up\\\"\"", Command::Delegate("tidy \"up\"".into())),
            ("task \"buy milk\"", Command::Task("buy milk".into())),
            ("`tasks`", Command::Tasks),
            ("stop", Command::Stop),
        ] {
            assert_eq!(read(line), command, "{line}");
        }
        for words in [
            "Click on File, then on Export.",
            "Stop",
            "stop the music first",
            "¿Lo abro?",
            "ya está abierto",
            "3",
            "",
        ] {
            assert_eq!(Command::read(words), None, "{words}");
        }
        for (line, why) in [
            ("delegate", "it needs text in quotes"),
            ("task \"\"", "it needs text in quotes"),
            ("delegate \"tidy the", "unterminated quoted string"),
        ] {
            assert_eq!(Command::read(line), Some(Err(why.into())), "{line}");
        }
    }

    #[test]
    fn knows_where_a_command_points() {
        for (line, points) in [
            ("click 640 212", &[(640, 212)][..]),
            ("drag 1 2 30 40", &[(1, 2), (30, 40)]),
            ("scroll 5 6 0 5", &[(5, 6)]),
            ("type \"12 34\"", &[]),
            ("click @\"Apply\"", &[]),
            ("circle 1 2 3", &[]),
            ("tasks", &[]),
        ] {
            assert_eq!(read(line).points(), points, "{line}");
        }
    }

    /// Do them, and say what came of each.
    async fn outcomes(world: &World, lines: &[&str]) -> Vec<Outcome> {
        let (tools, eyes) = (world.tools(unbounded_channel().0), world.eyes());
        let mut doer = Doer::new(&tools, &eyes, world.clock);
        let mut outcomes = vec![];
        for line in lines {
            outcomes.push(doer.run(line, &read(line)).await);
        }
        outcomes
    }

    fn told(outcomes: &[Outcome]) -> Vec<(bool, &str)> {
        outcomes.iter().map(|it| (it.went_well, &*it.told)).collect()
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_else_acts_between_two_commands() {
        let world = World::new();
        world.desk.shows([button("Search field", 1016, 558)]);
        let came = outcomes(&world, &["click @\"search field\"", "type \"Jev\"", "press enter"]).await;
        assert_eq!(
            told(&came),
            [
                (true, "click 1036 568 (ok)"),
                (true, "type \"Jev\" (ok)"),
                (true, "press enter (ok)")
            ]
        );
        assert_eq!((world.desk.turns.get(), world.desk.is_acting()), (1, false));
    }

    #[tokio::test(start_paused = true)]
    async fn says_why_a_command_did_not_go_well() {
        let world = World::new();
        world
            .desk
            .ends
            .borrow_mut()
            .extend([Ok(How::Denied("no".into())), Err("held: a password field".into())]);
        let long = format!("type \"{}\"", "a".repeat(500));
        let came = outcomes(&world, &["click 1 2", "press tab", "click @t9", &long]).await;
        assert_eq!(
            told(&came)[..3],
            [
                (false, "click 1 2 (denied: no)"),
                (false, "press tab (held: a password field)"),
                (false, "click @t9 (unknown ref t9)"),
            ]
        );
        assert!(came[3].told.ends_with("aaa (ok)") && came[3].told.len() < 200);
        let turn = world.desk.take_turn();
        let came = outcomes(&world, &["press tab"]).await;
        assert_eq!(
            told(&came),
            [(false, "press tab (busy: another action is running, and stop ends it)")]
        );
        drop(turn);
    }

    #[tokio::test(start_paused = true)]
    async fn waits_for_the_screen_and_not_for_the_time() {
        let world = World::new();
        let start = Instant::now();
        let changes = async {
            sleep(Duration::from_millis(300)).await;
            world.push_screen(0.3, Some((40, 40)));
        };
        let (came, ()) = join(outcomes(&world, &["press tab", "wait 5000", "wait 700"]), changes).await;
        assert_eq!(told(&came)[1], (true, "wait 5000 (ok)"));
        assert_eq!(
            start.elapsed().as_millis(),
            450,
            "it had settled, and did not change again"
        );
        outcomes(&world, &["press tab", "wait 700"]).await;
        assert_eq!(start.elapsed().as_millis(), 1150);
    }

    #[tokio::test(start_paused = true)]
    async fn looks_for_a_name_on_what_the_command_before_it_brings() {
        let world = World::new();
        world.desk.shows([button("Sound", 0, 0)]);
        let start = Instant::now();
        let menu = async {
            sleep(Duration::from_millis(200)).await;
            world.push_screen(0.2, Some((40, 40)));
            sleep(Duration::from_millis(100)).await;
            world.desk.shows([button("Sound", 100, 40)]);
            world.push_screen(0.3, Some((80, 40)));
        };
        let (came, ()) = join(outcomes(&world, &["click 5 5", "click @\"Sound\""]), menu).await;
        assert_eq!(told(&came)[1], (true, "click 120 50 (ok)"));
        assert_eq!(start.elapsed().as_millis(), 450, "it had stopped moving");
        // Pixels are from the screenshot, and wait for nothing.
        outcomes(&world, &["click 5 5", "click 6 6"]).await;
        assert_eq!(start.elapsed().as_millis(), 450);
    }

    #[tokio::test(start_paused = true)]
    async fn what_open_opens_is_there_when_it_ends() {
        let world = World::new();
        world.desk.shows([button("Bluetooth", 100, 40)]);
        world.desk.takes.set(Duration::from_millis(800));
        let start = Instant::now();
        let window = async {
            sleep(Duration::from_millis(600)).await;
            world.push_screen(0.6, Some((40, 40)));
        };
        join(
            outcomes(&world, &["open \"System Settings\"", "click @\"Bluetooth\""]),
            window,
        )
        .await;
        assert_eq!(
            start.elapsed().as_millis(),
            2 * 800,
            "it did not wait for more to change"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_planner_and_a_stop_get_the_turn() {
        let world = World::new();
        LocalSet::new()
            .run_until(async {
                let lines = [
                    "press tab",
                    "delegate \"tidy up\"",
                    "press tab",
                    "stop",
                    "task \"buy milk\"",
                    "tasks",
                ];
                let came = outcomes(&world, &lines).await;
                assert_eq!(
                    told(&came)[1..],
                    [
                        (
                            true,
                            "delegate \"tidy up\" (the planner works on it as task #1; you get a note when it ends)"
                        ),
                        (true, "press tab (ok)"),
                        (true, "stop (ok)"),
                        (true, "task \"buy milk\" (noted as task #2)"),
                        (true, "tasks ([\"tidy up\",\"buy milk\"])"),
                    ]
                );
                assert_eq!((world.desk.turns.get(), world.desk.stops.get()), (2, 1));
            })
            .await;
    }
}
