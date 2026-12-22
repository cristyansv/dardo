//! Where a press may land when the agent has one app only: on a part of its
//! windows that nothing covers.

use freefall_system::{Desk, Known, Point};

use crate::order::Refusal;
use crate::plan::{Event, Input};

const COVERED: &str = "off_target_window: blocked by another app's window";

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

/// Every window counts, on every layer: a banner, the Dock or a panel of
/// another app takes the click that was meant for what is under it.
/// `ours`: Freefall's windows, which clicks fall through in part.
pub fn check(desk: &dyn Desk, ours: &Known, app: &str, pid: i32, places: &[Point]) -> Result<(), Refusal> {
    if places.is_empty() {
        return Ok(());
    }
    let own = std::process::id() as i32;
    let windows = desk.windows();
    let solid = |window: &&freefall_system::Window| {
        let falls_through = window.pid == own && ours.click_through.contains(&window.id);
        window.alpha > 0.0 && !falls_through
    };
    for place in places {
        if ours.taking_clicks().any(|part| part.contains(*place)) {
            return Err(covered_by("Freefall"));
        }
        let top = windows.iter().filter(solid).find(|window| window.area.contains(*place));
        match top {
            Some(window) if window.pid == pid && pid != own => {}
            Some(window) => return Err(covered_by(&window.owner)),
            None => {
                return Err(Refusal::new(format!(
                    "off_target_window: that point is not on a visible part of {app}'s windows (a gap or the border \
                     around them); aim inside a visible part of the app"
                )));
            }
        }
    }
    Ok(())
}

/// The brain does not hear whose window it is.
fn covered_by(owner: &str) -> Refusal {
    let owner = if owner.is_empty() { "another window" } else { owner };
    Refusal::new(COVERED).noted(format!("Blocked by {owner}"))
}

#[cfg(test)]
mod tests {
    use freefall_lines::Button;
    use freefall_system::testing::FakeDesk;
    use freefall_system::{OwnWindows, Rect, Window};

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
        check(desk, &Known::default(), "Notes", TARGET, &[Point::new(x, y)])
    }

    fn is_covered(result: Result<(), Refusal>, note: &str) {
        let refused = result.unwrap_err();
        assert_eq!(refused.error, COVERED);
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
        assert!(
            check(&desk, &Known::default(), "Notes", TARGET, &places).is_err(),
            "both ends of a drag"
        );
        assert!(
            check(&desk, &Known::default(), "Notes", TARGET, &[]).is_ok(),
            "keys have no place"
        );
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

    #[test]
    fn one_that_nobody_sees_does_not() {
        let desk = desk();
        desk.show(Window {
            alpha: 0.0,
            ..floating(2, OTHER, 3, Rect::new(150.0, 150.0, 100.0, 80.0))
        });
        assert!(at(&desk, 200.0, 200.0).is_ok());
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
    fn clicks_fall_through_freefall_but_not_through_its_buttons() {
        let own = std::process::id() as i32;
        let desk = desk();
        desk.show(floating(42, own, 1000, Rect::new(0.0, 0.0, 800.0, 600.0)));
        let ours = OwnWindows::default();
        let try_at = |x, y| check(&desk, &ours.now(), "Notes", TARGET, &[Point::new(x, y)]);
        assert!(
            try_at(200.0, 200.0).is_err(),
            "it takes every click until it says otherwise"
        );
        ours.click_through([42]);
        assert!(try_at(200.0, 200.0).is_ok());
        ours.take_clicks("pill", vec![Rect::new(180.0, 180.0, 60.0, 40.0)]);
        is_covered(try_at(200.0, 200.0), "Blocked by Freefall");
        assert!(try_at(300.0, 300.0).is_ok());
        desk.show(floating(42, OTHER, 1001, Rect::new(290.0, 290.0, 50.0, 50.0)));
        assert!(
            try_at(300.0, 300.0).is_err(),
            "the same number of another app is not ours"
        );
    }

    #[test]
    fn freefall_itself_is_never_the_app_to_act_in() {
        let own = std::process::id() as i32;
        let desk = desk();
        desk.open_window(9, own, Rect::new(0.0, 0.0, 800.0, 600.0));
        assert!(check(&desk, &Known::default(), "Freefall", own, &[Point::new(5.0, 5.0)]).is_err());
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
