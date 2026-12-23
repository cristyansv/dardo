//! Freefall runs, too, and a line may name it.

use super::*;

const SETTINGS: u32 = 8;
const ICON: Point = Point::new(1000.0, 10.0);

/// It has its settings open, with a field in them, and an icon in the menu bar.
fn with_freefall(world: &World) -> [Arc<FakeElement>; 2] {
    let area = Rect::new(600.0, 400.0, 300.0, 200.0);
    let icon = FakeElement::new("AXMenuBarItem").of(own()).doing(&["AXPress"]);
    let icon = icon.placed(Rect::new(990.0, 0.0, 20.0, 20.0));
    let field = field().of(own()).doing(&["AXConfirm"]);
    let field = field.placed(Rect::new(640.0, 440.0, 100.0, 20.0));
    let bar = FakeElement::new("AXMenuBar")
        .of(own())
        .around(std::slice::from_ref(&icon));
    let app = FakeElement::new("AXApplication")
        .of(own())
        .around(&[icon.clone(), field.clone()])
        .with("AXExtrasMenuBar", Attribute::Element(bar))
        .with("AXFocusedUIElement", Attribute::Element(field.clone()));
    world.desk.open_app(own(), "Freefall", "org.example.freefall");
    world.desk.open_window(SETTINGS, own(), area);
    world.desk.show_menu_bar(MENU, Rect::new(0.0, 0.0, 1440.0, 24.0));
    world.desk.describe(own(), app);
    world.desk.bring_forward(NOTES);
    [icon, field]
}

/// What accessibility does in Freefall itself runs in the thread of the hands, and
/// a press of its icon ended the program.
#[test]
fn no_line_acts_in_freefall_itself() {
    let mut world = world();
    let [icon, field] = with_freefall(&world);
    let shared = world.desk.process(own());
    for (mode, shared) in [Mode::Drive, Mode::Background]
        .into_iter()
        .flat_map(|mode| [(mode, None), (mode, shared)])
    {
        for sees_itself in [false, true] {
            let name = "Freefall".into();
            let scope = Scope {
                mode,
                app: Some(Target { name, shared }),
                sees_itself,
            };
            for order in [
                using(use_of(&icon, Deed::Press)),
                using(use_of(&field, Deed::Focus)),
                using(use_of(&field, Deed::Type("hi".into()))),
                Order::Act(click(ICON)),
                Order::Act(text("hi")),
                Order::Act(Action::Press(vec!["return"])),
                Order::Tab(Tab::Named("Freefall".into())),
            ] {
                let refused = world.run(order, &scope).unwrap_err();
                assert!(refused.error.starts_with("bad_command: Freefall "), "{refused:?}");
            }
        }
    }
    assert!(icon.done().is_empty() && field.done().is_empty());
    assert!(world.sent.sent().is_empty());
}

/// "Open Freefall" is fine. What comes next is neither for it nor for the app that
/// is in front.
#[test]
fn what_comes_after_freefall_was_opened_needs_another_app() {
    let mut world = world();
    let [icon, field] = with_freefall(&world);
    let behind = everywhere(Mode::Background);
    world
        .mac
        .knows("freefall", Place::App("/Applications/Freefall.app".into()));
    world.mac.opens_in(own(), "Freefall");
    world.open("Freefall", &behind).unwrap();
    for action in [click(ICON), text("hi"), Action::Press(vec!["return"])] {
        let refused = world.run(Order::Act(action), &behind).unwrap_err();
        assert!(refused.error.starts_with("no_target_app: Freefall "), "{refused:?}");
    }
    assert!(icon.done().is_empty() && field.done().is_empty());
    assert!(world.sent.sent().is_empty());
    world.act(click(INSIDE), &behind).unwrap();
    world.sent.sent();
    world.act(text("hi"), &behind).unwrap();
    assert_eq!(world.sent.sent(), [(Input::Text("hi".into()), To::Process(NOTES))]);
}
