//! Where a press may land when the agent has one app only: on a part of its
//! windows that nothing covers.

use freefall_protocol::NotDone;
use freefall_system::{Desk, Point};

use crate::order::Refusal;
use crate::plan::{Event, Input};

const COVERED: &str = "blocked by another app's window";

/// The places where the plan presses something, lets go of it or scrolls.
pub fn presses(plan: &[Event]) -> Vec<Point> {
    let place = |event: &Event| match event.input {
        Input::Down { at, .. } | Input::Up { at, .. } | Input::Scroll { at, .. } => Some(at),
        _ => None,
    };
    let mut places: Vec<Point> = plan.iter().filter_map(place).collect();
    places.dedup();
    places
}

/// Every window counts that would take the click, on every layer: a banner, the
/// Dock, a panel of another app or a button of Freefall.
pub fn check(desk: &dyn Desk, app: &str, pid: i32, places: &[Point]) -> Result<(), Refusal> {
    let own = std::process::id() as i32;
    for place in places {
        match desk.clicked(*place) {
            Some(window) if window.pid == pid && pid != own => {}
            Some(window) => return Err(covered_by(&window.owner)),
            None => {
                let why = format!(
                    "that point is not on a visible part of {app}'s windows (a gap or the border around them); aim \
                     inside a visible part of the app"
                );
                return Err(Refusal::saying(NotDone::OffTargetWindow, why));
            }
        }
    }
    Ok(())
}

/// The brain does not hear whose window it is.
pub fn covered_by(owner: &str) -> Refusal {
    let owner = if owner.is_empty() { "another window" } else { owner };
    Refusal::saying(NotDone::OffTargetWindow, COVERED).noted(format!("Blocked by {owner}"))
}

#[cfg(test)]
mod tests {
    use freefall_lines::Button;
    use freefall_system::testing::FakeDesk;
    use freefall_system::{Rect, Window};

    use super::*;
    use crate::order::Action;
    use crate::plan::{Held, To, plan};

    const TARGET: i32 = 500;
    const OTHER: i32 = 600;

    /// The app has a window at 100, 100 of 400 x 300.
    fn desk() -> FakeDesk {
        let desk = FakeDesk::new();
        desk.open_app(TARGET, "Notes", "org.example.notes");
        desk.open_app(OTHER, "Slack", "org.example.chat");
        desk.open_window(1, TARGET, Rect::new(100.0, 100.0, 400.0, 300.0));
        desk
    }

    fn floating(id: u32, pid: i32, layer: i64, area: Rect) -> Window {
        Window {
            id,
            pid,
            owner: String::new(),
            layer,
            area,
            alpha: 1.0,
        }
    }

    fn at(desk: &FakeDesk, x: f64, y: f64) -> Result<(), Refusal> {
        check(desk, "Notes", TARGET, &[Point::new(x, y)])
    }

    fn is_covered(result: Result<(), Refusal>, note: &str) {
        let refused = result.unwrap_err();
        assert_eq!(refused.error, format!("off_target_window: {COVERED}"));
        assert_eq!(refused.note.as_deref(), Some(note));
    }

    #[test]
    fn a_press_lands_on_the_app_or_nowhere() {
        let desk = desk();
        assert!(at(&desk, 150.0, 150.0).is_ok());
        let gap = at(&desk, 50.0, 50.0).unwrap_err();
        assert!(gap.error.starts_with("off_target_window: ") && gap.error.contains("Notes"));
        assert_eq!(gap.note, None);
        let places = [Point::new(150.0, 150.0), Point::new(50.0, 50.0)];
        assert!(check(&desk, "Notes", TARGET, &places).is_err(), "both ends of a drag");
        assert!(check(&desk, "Notes", TARGET, &[]).is_ok(), "keys have no place");
    }

    #[test]
    fn windows_of_others_block_on_every_layer() {
        for layer in [0, 3, 20, 23, 101] {
            let desk = desk();
            desk.show(floating(2, OTHER, layer, Rect::new(150.0, 150.0, 100.0, 80.0)));
            is_covered(at(&desk, 200.0, 200.0), "Blocked by Slack");
            assert!(at(&desk, 400.0, 300.0).is_ok());
        }
    }

    /// Many apps draw over the whole screen: Freefall does, too.
    #[test]
    fn one_that_lets_clicks_through_does_not() {
        for pid in [OTHER, std::process::id() as i32] {
            let desk = desk();
            desk.show(floating(2, pid, 1000, Rect::new(0.0, 0.0, 1440.0, 900.0)));
            assert!(at(&desk, 200.0, 200.0).is_err());
            desk.let_through(2);
            assert!(at(&desk, 200.0, 200.0).is_ok());
        }
    }

    #[test]
    fn the_menus_of_the_app_are_the_app() {
        let desk = desk();
        desk.show(floating(3, OTHER, 0, Rect::new(0.0, 0.0, 800.0, 600.0)));
        desk.show(floating(2, TARGET, 101, Rect::new(450.0, 150.0, 150.0, 200.0)));
        assert!(at(&desk, 470.0, 200.0).is_ok());
        assert!(at(&desk, 550.0, 300.0).is_ok(), "also where they hang over its window");
        assert!(at(&desk, 300.0, 300.0).is_err(), "and no other part");
    }

    #[test]
    fn a_window_without_a_name_blocks_too() {
        let desk = desk();
        desk.show(floating(2, 777, 0, Rect::new(150.0, 150.0, 100.0, 80.0)));
        is_covered(at(&desk, 200.0, 200.0), "Blocked by another window");
    }

    #[test]
    fn freefall_itself_is_never_the_app_to_act_in() {
        let own = std::process::id() as i32;
        let desk = desk();
        desk.open_window(9, own, Rect::new(0.0, 0.0, 800.0, 600.0));
        assert!(check(&desk, "Freefall", own, &[Point::new(5.0, 5.0)]).is_err());
    }

    #[test]
    fn a_line_presses_where_it_says() {
        let (here, there) = (Point::new(1.0, 1.0), Point::new(2.0, 2.0));
        let mut held = Held::default();
        let of = |action: Action, held: &Held| presses(&plan(&action, held, there));
        assert_eq!(of(Action::Drag { from: here, to: there }, &held), [here, there]);
        let (button, count) = (Button::Left, 3);
        assert_eq!(
            of(
                Action::Click {
                    at: here,
                    button,
                    count
                },
                &held
            ),
            [here]
        );
        assert!(of(Action::Move(here), &held).is_empty());
        assert!(of(Action::ReleaseMouse, &held).is_empty(), "nothing is down");
        held.note(
            &Input::Down {
                button,
                at: here,
                count: 1,
            },
            To::System,
        );
        assert_eq!(of(Action::ReleaseMouse, &held), [there]);
        assert_eq!(of(Action::ReleaseAll, &held), [there]);
    }
}
