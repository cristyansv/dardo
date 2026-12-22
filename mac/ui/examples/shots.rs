//! Pictures of the windows, without a window on the user's screen, and with
//! made-up data.
//!
//! `cargo run -p freefall-ui --example shots -- <folder>`

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    use std::path::PathBuf;
    use std::rc::Rc;

    use freefall_app::{Shortcut, View};
    use freefall_ui::testing::{Act, Content, OffScreen, Own, Sheet, Shown, Window, Windows, samples};
    use objc2::MainThreadMarker;
    use objc2_foundation::NSSize;

    let folder = PathBuf::from(std::env::args().nth(1).expect("the folder for the pictures"));
    let mtm = MainThreadMarker::new().expect("a program begins on its main thread");
    let act: Act = Rc::new(|_| {});
    let save = |name: String, window: OffScreen| {
        for (dark, light) in [(false, "light"), (true, "dark")] {
            window.is_dark(dark);
            window.save(&folder.join(format!("{name}-{light}.png")));
        }
    };

    let shoot_box = |name: &str, view: &View, own: &Own| {
        let Content::Box(page) = Shown::Box.content(view, own) else {
            unreachable!()
        };
        let sheet = Sheet::new(240.0, act.clone(), mtm);
        sheet.show(page, true);
        let size = NSSize::new(240.0, sheet.height());
        save(format!("box-{name}"), OffScreen::new(sheet.view(), size, mtm));
    };
    let own = samples::own();
    let mut taken = samples::own();
    taken.keyboard.taken = vec![Shortcut::talk()];
    for (name, view, own) in [
        ("ready", samples::ready(), &own),
        ("live", samples::live(), &own),
        ("broken", samples::broken(), &own),
        ("blind", samples::blind(), &own),
        ("taken", samples::ready(), &taken),
    ] {
        shoot_box(name, &view, own);
    }

    let shoot = |name: String, window: Window, shown: Shown, view: &View, own: &Own| {
        let windows = Windows::new(act.clone(), Rc::new(|| {}), mtm);
        let frame = windows.frame(window);
        windows.show(shown.content(view, own), true);
        save(name, OffScreen::instead_of(&frame.window, mtm));
    };
    let mut records = samples::own();
    records.is_recording = true;
    for (name, own) in [("usual", &own), ("taken", &taken), ("records", &records)] {
        let name = format!("settings-{name}");
        shoot(name, Window::Settings, Shown::Settings, &samples::used(), own);
    }
    shoot(
        "history".into(),
        Window::History,
        Shown::History,
        &samples::busy(200),
        &own,
    );
    for (name, view) in [
        ("asks", samples::installed()),
        ("allowing", samples::allowing()),
        ("refused", samples::refused()),
        ("stale", samples::stale()),
        ("done", samples::ready()),
    ] {
        shoot(
            format!("first-{name}"),
            Window::FirstSteps,
            Shown::FirstSteps,
            &view,
            &own,
        );
    }
}
