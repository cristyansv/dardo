//! Going to a tab or a window by its name, and to a tab of the terminal by its
//! number.

use std::thread;

use freefall_lines::{Nth, Tab as Wanted};

use super::*;

/// Runs behind the others, as Chat does.
const MUSIC: i32 = 700;

/// A bar in which the pressed tab is the one that is on.
pub(super) fn bar(names: &[&str], on: usize) -> (Arc<FakeElement>, Vec<Arc<FakeElement>>) {
    let tab = |name: &&str| FakeElement::new("AXRadioButton").titled(name).doing(&["AXPress"]);
    let tabs: Vec<_> = names.iter().map(tab).collect();
    let all: Vec<_> = tabs.iter().map(Arc::downgrade).collect();
    for (i, tab) in tabs.iter().enumerate() {
        let all = all.clone();
        let shows = move || {
            let is_pressed = |tab: &std::sync::Weak<FakeElement>| !tab.upgrade().unwrap().done().is_empty();
            let is_on = all.iter().position(is_pressed).unwrap_or(on) == i;
            let me = all[i].upgrade().unwrap();
            me.with("AXValue", Attribute::Flag(is_on));
        };
        let _ = tab.clone().meanwhile(shows);
    }
    (FakeElement::new("AXTabGroup").around(&tabs), tabs)
}

pub(super) fn window(name: &str, inside: &[Arc<FakeElement>]) -> Arc<FakeElement> {
    let window = FakeElement::new("AXWindow").titled(name).around(inside);
    window.taking(&["AXMain", "AXMinimized"]).doing(&["AXRaise"])
}

/// The app has these windows. The one that was made its main one last is.
pub(super) fn has(world: &World, pid: i32, windows: &[Arc<FakeElement>]) -> Arc<FakeElement> {
    let app = FakeElement::new("AXApplication").of(pid).around(windows);
    let listed = windows.iter().map(|window| window.clone() as Handle).collect();
    let app = app.with("AXWindows", Attribute::Elements(listed));
    let (me, windows) = (Arc::downgrade(&app), windows.to_vec());
    let app = app.meanwhile(move || {
        let is_main = |window: &&Arc<FakeElement>| window.done().contains(&"AXMain = true".into());
        let main: Handle = windows.iter().find(is_main).unwrap_or(&windows[0]).clone();
        let _ = me.upgrade().unwrap().with("AXMainWindow", Attribute::Element(main));
    });
    world.desk.describe(pid, app.clone());
    app
}

/// Notes is in front with a window, Chat behind it with two tabs, of which
/// the second is on.
fn tabbed() -> (World, Arc<FakeElement>, Vec<Arc<FakeElement>>) {
    let world = world();
    has(&world, NOTES, &[window("Groceries", &[])]);
    let (bar, tabs) = bar(&["✳ Audio", "Invoices"], 1);
    let chats = window("Invoices — 120×40", &[bar]);
    has(&world, CHAT, std::slice::from_ref(&chats));
    comes_forward(&world, CHAT);
    (world, chats, tabs)
}

/// The app does when it is opened.
fn comes_forward(world: &World, pid: i32) {
    let desk = world.desk.clone();
    world.mac.then(move || desk.bring_forward(pid));
}

impl World {
    fn tab(&mut self, name: &str, scope: &Scope) -> Result<Done, Refusal> {
        self.run(Order::Tab(Wanted::Named(name.into())), scope)
    }

    fn counts_to(&mut self, nth: u8) -> Result<Done, Refusal> {
        self.run(
            Order::Tab(Wanted::OfTheTerminal(Nth::At(nth))),
            &everywhere(Mode::Drive),
        )
    }

    fn drives_to(&mut self, name: &str) -> Result<Done, Refusal> {
        self.tab(name, &everywhere(Mode::Drive))
    }
}

fn why(done: Result<Done, Refusal>) -> String {
    done.unwrap_err().error.into_owned()
}

fn chat() -> (Opening, bool) {
    (Opening::Place(Place::App("/Applications/Chat.app".into())), true)
}

#[test]
fn a_tab_of_an_app_behind_comes_to_the_front() {
    let (mut world, chats, tabs) = tabbed();
    let done = world.drives_to("audio").unwrap();
    assert_eq!(done.opened.as_deref(), Some("Chat"));
    assert_eq!(world.front(), Some(CHAT));
    assert_eq!(chats.done(), ["AXMain = true", "AXRaise"]);
    assert_eq!([tabs[0].done(), tabs[1].done()], [vec!["AXPress"], vec![]]);
    assert_eq!(world.mac.opened(), [chat()]);
    assert!(world.sent.sent().is_empty(), "no mouse and no keys");
}

#[test]
fn of_the_app_in_front_only_the_tab_is_pressed() {
    let (mut world, _, tabs) = tabbed();
    world.desk.bring_forward(CHAT);
    assert!(world.drives_to("audio").is_ok());
    assert_eq!(tabs[0].done(), ["AXPress"]);
    assert_eq!(world.mac.opened(), []);
    // It is there already.
    let (mut world, _, tabs) = tabbed();
    world.desk.bring_forward(CHAT);
    assert!(world.drives_to("invoices").is_ok());
    assert!(tabs[1].done().is_empty());
}

#[test]
fn a_window_is_found_by_its_own_name() {
    let mut world = world();
    let [groceries, laura] = ["Groceries", "Laura"].map(|name| window(name, &[]));
    has(&world, NOTES, &[groceries.clone(), laura.clone()]);
    assert!(world.drives_to("laura").is_ok());
    assert_eq!(laura.done(), ["AXMain = true", "AXRaise"]);
    assert!(groceries.done().is_empty());
}

#[test]
fn the_window_of_an_app_is_its_front_one() {
    let (mut world, chats, _) = tabbed();
    let done = world.drives_to("chat").unwrap();
    assert_eq!(done.opened.as_deref(), Some("Chat"));
    assert_eq!(chats.done(), ["AXMain = true", "AXRaise"]);
}

#[test]
fn a_window_in_the_dock_comes_back() {
    let mut world = world();
    let laura = window("Laura", &[]).with("AXMinimized", Attribute::Flag(true));
    has(&world, NOTES, &[window("Groceries", &[]), laura.clone()]);
    assert!(world.drives_to("laura").is_ok());
    assert_eq!(laura.done(), ["AXMinimized = false", "AXMain = true", "AXRaise"]);
}

/// With the tabs of macOS each has a window of its own, with a bar of its own:
/// once another shows, the old window and its buttons say nothing any more.
#[test]
fn a_tab_that_is_a_window_of_its_own_is_seen_in_that() {
    let mut world = world();
    let ((old, tabs), (new, _)) = (bar(&["Audio", "Invoices"], 1), bar(&["✳ Audio", "Invoices"], 0));
    let [old, new] = [("Invoices", old), ("Audio", new)].map(|(name, bar)| window(name, &[bar]));
    let app = has(&world, NOTES, &[old]);
    let (me, pressed) = (Arc::downgrade(&app), tabs[0].clone());
    let _ = app.meanwhile(move || {
        if !pressed.done().is_empty() {
            let _ = me
                .upgrade()
                .unwrap()
                .with("AXMainWindow", Attribute::Element(new.clone()));
        }
    });
    assert!(world.drives_to("audio").is_ok());
}

/// Notes, Chat and Music have these windows. The one that is meant comes up.
fn goes_to(wanted: &str, notes: &[&str], chat: &[&str], music: &[&str]) -> String {
    let mut world = world();
    world.desk.open_app(MUSIC, "Music", "org.example.music");
    world.desk.open_window(3, MUSIC, WINDOW);
    world.desk.open_window(CHATS, CHAT, WINDOW);
    world.desk.bring_forward(NOTES);
    let apps = [("Notes", NOTES, notes), ("Chat", CHAT, chat), ("Music", MUSIC, music)];
    let all = apps.map(|(app, pid, names)| {
        let windows: Vec<_> = names.iter().map(|name| window(name, &[])).collect();
        has(&world, pid, &windows);
        (app, pid, windows)
    });
    let desk = world.desk.clone();
    let raised: Vec<_> = all
        .iter()
        .flat_map(|(_, pid, windows)| windows.iter().map(move |window| (*pid, window.clone())))
        .collect();
    world.mac.then(move || {
        let (pid, _) = raised.iter().find(|(_, window)| !window.done().is_empty()).unwrap();
        desk.bring_forward(*pid);
    });
    world.drives_to(wanted).unwrap();
    let came = all.iter().flat_map(|(app, _, windows)| {
        let raised = windows.iter().position(|window| !window.done().is_empty());
        raised.map(|i| format!("{app} {}", i + 1))
    });
    came.collect::<Vec<_>>().join(", ")
}

#[test]
fn the_best_name_wins_and_then_the_app_that_was_used_last() {
    for (notes, chat, music, goes) in [
        (&["Audio"][..], &["Audio"][..], &["Audio"][..], "Notes 1"),
        (&["Groceries"], &["Audio"], &["Audio"], "Chat 1"),
        // Over the ones in front of it.
        (&["Audio plan"], &["The audio"], &["✳ audio"], "Music 1"),
        (&["The audio"], &["Audio plan"], &["Groceries"], "Chat 1"),
        (&["Groceries", "Audio", "Audio"], &[], &[], "Notes 2"),
    ] {
        assert_eq!(
            goes_to("audio", notes, chat, music),
            goes,
            "{notes:?} {chat:?} {music:?}"
        );
    }
}

#[test]
fn of_two_tabs_the_one_that_was_on_is_meant() {
    let (mut world, chats, _) = tabbed();
    let (bar, tabs) = bar(&["Audio", "Invoices", "Audio"], 2);
    let _ = chats.around(&[bar]);
    assert!(world.drives_to("audio").is_ok());
    assert!(tabs.iter().all(|tab| tab.done().is_empty()), "it is on already");
}

#[test]
fn when_nobody_has_the_name_it_says_which_there_are() {
    let (mut world, chats, tabs) = tabbed();
    for mode in [Mode::Drive, Mode::DryRun] {
        let refused = world.tab("river bank", &everywhere(mode)).unwrap_err();
        assert_eq!(
            refused.error,
            "no_tab: Notes: \"Groceries\"; Chat: \"✳ Audio\", \"Invoices\""
        );
        assert_eq!(
            (refused.at, refused.note),
            (None, None),
            "nothing was done, and nobody is told"
        );
    }
    assert!(chats.done().is_empty() && tabs.iter().all(|tab| tab.done().is_empty()));
    assert_eq!(world.mac.opened(), []);
}

#[test]
fn of_many_names_every_app_tells_some() {
    let (mut world, chats, _) = tabbed();
    let names: Vec<String> = (0..60).map(|n| format!("{n} {}", "a long name ".repeat(9))).collect();
    let names: Vec<&str> = names.iter().map(|name| &**name).chain(["Twice", "Twice"]).collect();
    has(
        &world,
        NOTES,
        &names.iter().map(|name| window(name, &[])).collect::<Vec<_>>(),
    );
    let _ = chats.around(&[bar(&["Twice", "Twice", "Once"], 2).0]);
    let told = why(world.drives_to("river bank"));
    assert!(told.starts_with("no_tab: Notes: \"0 a long name a"), "{told}");
    assert!(told.ends_with("…\" and 23 more; Chat: \"Twice\", \"Once\""), "{told}");
    let told: Vec<&str> = told.split('"').skip(1).step_by(2).collect();
    assert_eq!(told.len(), 40);
    assert!(told.iter().all(|name| name.chars().count() <= 60));
}

#[test]
fn a_dry_run_finds_it_and_goes_nowhere() {
    let (mut world, chats, tabs) = tabbed();
    let done = world.tab("audio", &everywhere(Mode::DryRun)).unwrap();
    assert_eq!(done.opened, None);
    assert!(chats.done().is_empty() && tabs[0].done().is_empty());
    assert_eq!(world.mac.opened(), []);
}

#[test]
fn with_one_app_nobody_else_is_asked() {
    let (mut world, _, _) = tabbed();
    let chat = FakeElement::new("AXApplication").of(CHAT);
    world.desk.describe(CHAT, chat.clone());
    let told = why(world.tab("audio", &only_notes(Mode::Drive)));
    assert_eq!(told, "no_tab: Notes: \"Groceries\"");
    assert_eq!(chat.reads(), 0);
    world.desk.quit(NOTES);
    assert_eq!(why(world.tab("audio", &only_notes(Mode::Drive))), "no_target_app");
}

/// It has windows, too, as its settings, and nobody means those.
#[test]
fn the_agent_itself_is_not_asked() {
    let (mut world, _, _) = tabbed();
    let own = std::process::id() as i32;
    world.desk.open_app(own, "Agent", "org.example.agent");
    world.desk.bring_forward(NOTES);
    let itself = has(&world, own, &[window("Audio settings", &[])]);
    assert!(why(world.drives_to("audio settings")).starts_with("no_tab: "));
    assert_eq!(itself.reads(), 0);
}

#[test]
fn in_the_background_it_shows_in_its_window_and_nothing_comes_to_the_front() {
    let (mut world, chats, tabs) = tabbed();
    let done = world.tab("audio", &everywhere(Mode::Background)).unwrap();
    assert!(done.opened.is_none() && done.stayed_behind);
    assert_eq!(tabs[0].done(), ["AXPress"]);
    assert_eq!(chats.done(), ["AXMain = true"], "it is not raised");
    assert_eq!((world.mac.opened(), world.front()), (vec![], Some(NOTES)));
    assert_eq!(
        world.runner.app().map(|app| app.pid),
        Some(CHAT),
        "the next keys go there"
    );
}

#[test]
fn a_tab_that_does_not_come_is_no_success() {
    let (mut world, chats, _) = tabbed();
    // It takes the press, and nothing changes.
    let deaf = FakeElement::new("AXRadioButton").titled("Audio").doing(&["AXPress"]);
    let deaf = deaf.with("AXValue", Attribute::Flag(false));
    let _ = chats.clone().around(&[FakeElement::new("AXTabGroup").around(&[deaf])]);
    let refused = world.drives_to("audio").unwrap_err();
    assert!(refused.error.starts_with("tab_failed: "), "{}", refused.error);
    assert!(refused.at.is_some(), "some of it was done");
    // It cannot be pressed at all.
    let mute = FakeElement::new("AXRadioButton").titled("Audio");
    let _ = chats.around(&[FakeElement::new("AXTabGroup").around(&[mute.with("AXValue", Attribute::Flag(false))])]);
    let start = Instant::now();
    assert!(why(world.drives_to("audio")).starts_with("tab_failed: "));
    assert!(start.elapsed() < SHOWS_WITHIN, "it knows at once");
}

#[test]
fn a_window_that_stays_behind_another_is_no_success() {
    let mut world = world();
    let deaf = FakeElement::new("AXWindow").titled("Laura");
    has(&world, NOTES, &[window("Groceries", &[]), deaf]);
    assert!(why(world.drives_to("laura")).starts_with("tab_failed: "));
}

#[test]
fn the_picture_after_it_is_of_when_it_was_there() {
    let (mut world, _, _) = tabbed();
    let start = Instant::now();
    let desk = world.desk.clone();
    world.mac.then(move || {
        let desk = desk.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(60));
            desk.bring_forward(CHAT);
        });
    });
    let done = world.drives_to("audio").unwrap();
    assert!(done.at.duration_since(start) >= Duration::from_millis(30));
}

/// Until its answer is there for the others.
#[test]
fn an_app_that_hangs_holds_nobody_up() {
    let (mut world, _, _) = tabbed();
    world.desk.open_app(MUSIC, "Music", "org.example.music");
    world.desk.open_window(3, MUSIC, WINDOW);
    let hangs = FakeElement::new("AXApplication").of(MUSIC);
    let hangs = hangs.meanwhile(|| thread::sleep(Duration::from_secs(20)));
    world.desk.describe(MUSIC, hangs);
    let start = Instant::now();
    // It was used after Chat, so its answer is worth some waiting.
    assert!(world.drives_to("audio").is_ok());
    assert!(start.elapsed() < Duration::from_secs(5));
    // None is better than the whole name in the app in front.
    has(&world, CHAT, &[window("Audio", &[])]);
    let start = Instant::now();
    assert!(world.drives_to("audio").is_ok());
    assert!(start.elapsed() < Duration::from_millis(200), "{:?}", start.elapsed());
}

#[test]
fn a_stop_while_the_apps_are_asked_leaves_all_as_it_is() {
    let (mut world, chats, tabs) = tabbed();
    let brake = world.brake.clone();
    let _ = chats.clone().meanwhile(move || brake.pull());
    assert_eq!(why(world.drives_to("audio")), "interrupted");
    assert!(chats.done().is_empty() && tabs[0].done().is_empty());
}

/// A terminal behind the app in front, with a window of these tabs, of which the
/// first is on.
fn terminal(names: &[&str]) -> (World, Vec<Arc<FakeElement>>) {
    let world = world();
    has(&world, NOTES, &[window("Groceries", &[])]);
    world.desk.open_app(MUSIC, "Terminal", "com.apple.Terminal");
    world.desk.bring_forward(NOTES);
    let (bar, tabs) = bar(names, 0);
    let inside = if names.is_empty() { vec![] } else { vec![bar] };
    has(&world, MUSIC, &[window("ana — 120×40", &inside)]);
    comes_forward(&world, MUSIC);
    (world, tabs)
}

#[test]
fn a_number_goes_to_that_tab_of_the_terminal() {
    let (mut world, tabs) = terminal(&["zsh", "zsh", "zsh"]);
    let done = world.counts_to(3).unwrap();
    assert_eq!(done.opened.as_deref(), Some("Terminal"));
    assert_eq!(world.front(), Some(MUSIC));
    let pressed: Vec<usize> = tabs.iter().map(|tab| tab.done().len()).collect();
    assert_eq!(pressed, [0, 0, 1]);
    assert!(world.sent.sent().is_empty(), "no mouse and no keys");
    // It is there already.
    let (mut world, tabs) = terminal(&["zsh", "zsh"]);
    assert!(world.counts_to(1).is_ok());
    assert_eq!(world.front(), Some(MUSIC));
    assert!(tabs[0].done().is_empty());
}

#[test]
fn a_tab_without_a_name_is_counted_as_well() {
    let (mut world, tabs) = terminal(&["ana", "", "vim"]);
    assert!(world.counts_to(3).is_ok());
    assert_eq!(tabs[2].done(), ["AXPress"]);
}

#[test]
fn the_last_tab_needs_no_counting() {
    let last = Order::Tab(Wanted::OfTheTerminal(Nth::Last));
    let (mut world, tabs) = terminal(&["ana", "zsh", "zsh"]);
    assert!(world.run(last.clone(), &everywhere(Mode::Drive)).is_ok());
    let pressed: Vec<usize> = tabs.iter().map(|tab| tab.done().len()).collect();
    assert_eq!(pressed, [0, 0, 1]);
    // A window without a bar is the last one, too.
    let (mut world, _) = terminal(&[]);
    assert!(world.run(last, &everywhere(Mode::Drive)).is_ok());
    assert_eq!(world.front(), Some(MUSIC));
}

/// All have one name, so it is known by its place.
#[test]
fn a_numbered_tab_that_does_not_come_is_no_success() {
    let (mut world, _) = terminal(&[]);
    let stuck = |name: &&str| FakeElement::new("AXRadioButton").titled(name).doing(&["AXPress"]);
    let tabs: Vec<_> = ["zsh", "zsh"].iter().map(stuck).collect();
    tabs[0].clone().with("AXValue", Attribute::Flag(true));
    tabs[1].clone().with("AXValue", Attribute::Flag(false));
    let bar = FakeElement::new("AXTabGroup").around(&tabs);
    has(&world, MUSIC, &[window("ana", &[bar])]);
    assert_eq!(code(world.counts_to(2)), Err("tab_failed"));
}

#[test]
fn without_such_a_tab_it_says_how_many_there_are() {
    let (mut world, tabs) = terminal(&["zsh", "zsh"]);
    assert_eq!(why(world.counts_to(3)), "no_tab: Terminal has 2 tabs");
    assert!(tabs.iter().all(|tab| tab.done().is_empty()));
    assert_eq!(world.front(), Some(NOTES));
    // A window without a bar is the first and the only one.
    let (mut world, _) = terminal(&[]);
    assert!(world.counts_to(1).is_ok());
    assert_eq!(world.front(), Some(MUSIC));
    let (mut world, _) = terminal(&[]);
    let told = "no_tab: Terminal does not tell its tabs; press cmd+2 there may do it";
    assert_eq!(why(world.counts_to(2)), told);
    // Nobody else is a terminal.
    let (mut world, ..) = tabbed();
    assert_eq!(why(world.counts_to(1)), "no_tab: no terminal has a window");
}
