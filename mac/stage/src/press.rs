//! What the user presses, and whether that counts.

use std::time::Instant;

use crate::board::Mark;
use crate::paint::Button;
use crate::scene::Scene;
use crate::touch::Touch;

/// What the pointer is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Target {
    /// `None`: between its buttons.
    Pill(Option<Button>),
    /// By its number.
    Drawing(u64),
}

/// From the button of the mouse going down until it comes up.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Press {
    does: Touch,
    /// Which question it answers, by when that came up.
    asked: Option<Instant>,
}

impl Press {
    /// `None`: nothing happens there. `posting`: whether Freefall itself
    /// presses something now.
    pub fn new(on: Target, scene: &Scene, posting: bool, now: Instant) -> Option<Press> {
        let button = match on {
            Target::Pill(button) => button?,
            Target::Drawing(number) => return Some(Press::plain(Touch::Dismiss(number))),
        };
        let question = scene.question.as_ref();
        let does = match button {
            Button::Stop => return Some(Press::plain(Touch::Stop)),
            Button::No => Touch::No,
            Button::Yes => Touch::Yes,
        };
        let counts = does == Touch::No || question.is_some_and(|question| !posting && question.takes_yes(now));
        counts.then(|| Press {
            does,
            asked: question.map(|question| question.wait.since),
        })
    }

    fn plain(does: Touch) -> Press {
        Press { does, asked: None }
    }

    /// It does something only where it began.
    pub fn end(self, on: Option<Target>, scene: &Scene, posting: bool, now: Instant) -> Option<Touch> {
        let end = Press::new(on?, scene, posting, now)?;
        (end == self).then_some(self.does)
    }
}

/// What a right click on a drawing offers.
pub(crate) fn menu(mark: &Mark) -> Vec<(&'static str, Touch)> {
    let others = mark
        .is_on_window
        .then_some(("Erase drawings in this window", Touch::DismissWindow(mark.number)));
    [("Erase this drawing", Touch::Dismiss(mark.number))]
        .into_iter()
        .chain(others)
        .chain([("Erase all drawings", Touch::Clear), ("Pause drawing", Touch::Pause)])
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::choices::Choices;
    use crate::stage::Stage;
    use crate::testing::drawn;

    const YES: Target = Target::Pill(Some(Button::Yes));
    const NO: Target = Target::Pill(Some(Button::No));

    struct World {
        stage: Stage,
        start: Instant,
        scene: tokio::sync::watch::Receiver<Scene>,
    }

    impl World {
        fn new() -> World {
            let start = Instant::now();
            let (stage, scene) = Stage::new(Choices::default(), start);
            World { stage, start, scene }
        }

        fn at(&self, ms: u64) -> Instant {
            self.start + Duration::from_millis(ms)
        }

        fn ask(&mut self, ms: u64) {
            let now = self.at(ms);
            self.stage.ask("Press Send", Duration::from_secs(5), now);
        }

        /// Pressed at one moment and let go at the other.
        fn press(&self, on: Target, down: u64, up: u64, posting: bool) -> Option<Touch> {
            let scene = self.scene.borrow();
            let press = Press::new(on, &scene, posting, self.at(down))?;
            press.end(Some(on), &scene, posting, self.at(up))
        }
    }

    #[test]
    fn a_yes_counts_only_when_the_user_had_time_to_read() {
        let mut world = World::new();
        assert_eq!(world.press(YES, 0, 0, false), None, "nobody asks");
        world.ask(0);
        assert_eq!(world.press(YES, 499, 499, false), None);
        assert_eq!(world.press(YES, 499, 700, false), None, "it was on its way before");
        assert_eq!(world.press(YES, 500, 600, false), Some(Touch::Yes));
        assert_eq!(world.press(NO, 0, 0, false), Some(Touch::No), "a no always counts");
    }

    #[test]
    fn no_yes_counts_while_freefall_itself_presses_something() {
        let mut world = World::new();
        world.ask(0);
        assert_eq!(world.press(YES, 1000, 1100, true), None);
        assert_eq!(world.press(NO, 1000, 1100, true), Some(Touch::No));
        let scene = world.scene.borrow();
        let press = Press::new(YES, &scene, false, world.at(1000)).unwrap();
        assert_eq!(press.end(Some(YES), &scene, true, world.at(1100)), None);
    }

    #[test]
    fn a_press_ends_where_it_began() {
        let world = World::new();
        let scene = world.scene.borrow();
        let press = |on: Target| Press::new(on, &scene, false, world.start).unwrap();
        let end = |press: Press, on: Option<Target>| press.end(on, &scene, false, world.start);
        let stop = Target::Pill(Some(Button::Stop));
        assert_eq!(end(press(stop), Some(stop)), Some(Touch::Stop));
        assert_eq!(end(press(stop), Some(Target::Pill(None))), None);
        assert_eq!(end(press(stop), None), None);
        assert_eq!(
            end(press(Target::Drawing(3)), Some(Target::Drawing(3))),
            Some(Touch::Dismiss(3))
        );
        assert_eq!(end(press(Target::Drawing(3)), Some(Target::Drawing(4))), None);
        assert_eq!(Press::new(Target::Pill(None), &scene, false, world.start), None);
    }

    #[test]
    fn it_does_not_answer_the_question_after() {
        let mut world = World::new();
        world.ask(0);
        let press = Press::new(YES, &world.scene.borrow(), false, world.at(1000)).unwrap();
        world.ask(1200);
        assert_eq!(press.end(Some(YES), &world.scene.borrow(), false, world.at(3000)), None);
    }

    #[test]
    fn a_menu_speaks_of_a_window_only_when_there_is_one() {
        let (scene, _) = drawn(&["box 100 100 200 80"], Instant::now());
        let mut mark = (*scene.marks[0]).clone();
        let mut titles = |is_on_window| {
            mark.is_on_window = is_on_window;
            let items = menu(&mark).into_iter();
            items.map(|(title, _)| title).collect::<Vec<_>>()
        };
        let all = [
            "Erase this drawing",
            "Erase drawings in this window",
            "Erase all drawings",
            "Pause drawing",
        ];
        assert_eq!(titles(true), all);
        assert_eq!(titles(false), [all[0], all[2], all[3]]);
    }
}
