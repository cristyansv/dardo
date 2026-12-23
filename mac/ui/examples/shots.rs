//! Pictures of the windows, without a window on the user's screen, and with
//! made-up data. What is behind a window shines through its picture. Those
//! that end in "1x" are as on a display with one pixel for each point.
//!
//! `cargo run -p freefall-ui --example shots -- <folder>`

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::Arc;

    use freefall_app::{Missing, Settings, Update, View};
    use freefall_protocol::Label;
    use freefall_ui::testing::host::Display;
    use freefall_ui::testing::{Act, OffScreen, Own, Shown, Window, Windows, samples};
    use objc2::MainThreadMarker;
    use objc2_foundation::{NSPoint, NSRect, NSSize};

    let folder = PathBuf::from(std::env::args().nth(1).expect("the folder for the pictures"));
    let mtm = MainThreadMarker::new().expect("a program begins on its main thread");
    let act: Act = Rc::new(|_| {});
    let save = |name: String, window: OffScreen| {
        for (dark, light) in [(false, "light"), (true, "dark")] {
            for (pixels, at) in [(2.0, ""), (1.0, "-1x")] {
                window.is_dark(dark);
                window.has_pixels(pixels);
                window.save(&folder.join(format!("{name}-{light}{at}.png")));
            }
        }
    };

    let screen = NSRect::new(NSPoint::ZERO, NSSize::new(1512.0, 945.0));
    let display = Display {
        frame: screen,
        visible: screen,
        notch: None,
    };
    // `lit`: so many rows down is the one under the pointer.
    let shoot_box = |name: &str, view: &View, own: &Own, lit: usize| {
        let windows = Windows::new(act.clone(), Rc::new(|| {}), mtm);
        windows.show(Shown::Box.content(view, own), true);
        let panel = OffScreen::instead_of(windows.menu_box.open(None, display), mtm);
        (0..lit).for_each(|_| windows.menu_box.step(1));
        save(format!("box-{name}"), panel);
    };
    let own = samples::own();
    let mut taken = samples::own();
    taken.keyboard.dictates = true;
    let asks = View {
        doing: Some(Label::Asking),
        ..samples::working()
    };
    let release = samples::release;
    let news = [
        ("up-to-date", samples::with_news(Update::UpToDate)),
        ("updating", samples::with_news(Update::Coming(release()))),
        ("out", samples::with_news(Update::Out(release()))),
        ("no-answer", samples::with_news(Update::NoAnswer)),
    ];
    for (name, view) in &news {
        shoot_box(name, view, &own, 0);
    }
    for (name, view, own, lit) in [
        ("listening", samples::ready(), &own, 0),
        ("muted", samples::muted(), &own, 1),
        ("on-a-call", samples::on_a_call(), &own, 0),
        ("broken", samples::broken(), &own, 0),
        ("loading", samples::loading(), &own, 0),
        ("no-internet", samples::without_internet(), &own, 0),
        ("behind", samples::behind(), &own, 2),
        ("working", samples::working(), &own, 2),
        ("asks", asks, &own, 0),
        ("blind", samples::blind(), &own, 1),
        ("taken", samples::ready(), &taken, 0),
        ("starting", View::default(), &own, 0),
        ("records-voice", samples::recorded(), &own, 0),
    ] {
        shoot_box(name, &view, own, lit);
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
    for (name, view) in &news {
        let name = format!("settings-{name}");
        shoot(name, Window::Settings, Shown::Settings, view, &own);
    }
    let with = |change: fn(&mut Settings)| {
        let mut view = samples::used();
        change(Arc::make_mut(&mut view.settings));
        view
    };
    for (name, view) in [
        ("asks", with(|settings| settings.ask(true))),
        ("at-once", with(|settings| settings.count_down(false))),
    ] {
        let name = format!("settings-{name}");
        shoot(name, Window::Settings, Shown::Settings, &view, &own);
    }
    let view = samples::with_keys("option+space");
    shoot("settings-keys".into(), Window::Settings, Shown::Settings, &view, &own);
    let name = "settings-records-voice".into();
    shoot(name, Window::Settings, Shown::Settings, &samples::recorded(), &own);
    let view = samples::with_words(&["STAGE", "Supabase", "RevenueCat", "Ada Byron"]);
    shoot("my-words".into(), Window::MyWords, Shown::MyWords, &view, &own);
    shoot(
        "my-words-none".into(),
        Window::MyWords,
        Shown::MyWords,
        &samples::ready(),
        &own,
    );
    let asks = Own {
        forgets: true,
        ..samples::own()
    };
    let name = "history-asks".into();
    shoot(name, Window::History, Shown::History, &samples::ready(), &asks);
    // The third one failed, and its words are long.
    let failed = Own {
        order: samples::ready().orders.get(2).map(|order| order.at),
        ..samples::own()
    };
    for (name, view, own) in [
        ("history", samples::busy(200), &own),
        ("history-failed", samples::ready(), &failed),
        ("history-none", samples::new(), &own),
    ] {
        shoot(name.into(), Window::History, Shown::History, &view, own);
    }
    let without_claude = samples::without_claude;
    let (program, sign_in) = (Some(Missing::Program), Some(Missing::SignIn));
    for (name, view) in [
        ("no-claude", without_claude(program, false)),
        ("claude-comes", without_claude(program, true)),
        ("claude-offline", samples::offline()),
        ("signed-out", without_claude(sign_in, false)),
        ("signs-in", without_claude(sign_in, true)),
        ("claude-is-here", without_claude(None, false)),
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
