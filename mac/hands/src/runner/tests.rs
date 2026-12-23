mod aside;
mod cancels;
mod closes;
mod itself;
mod moves;
mod tab;

use std::collections::VecDeque;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use freefall_lines::keys::Key;
use freefall_lines::{Button, Deed, Reach, Tab};
use freefall_system::testing::{FakeDesk, FakeElement};
use freefall_system::{Attribute, Element, OwnWindows, Point, Rect, Unanswered, Window};

use super::open::SHOWS_WITHIN;
use super::send::LOOK;
use super::*;
use crate::brake::Brake;
use crate::order::{Action, Target, Use};
use crate::pages::testing::page;
use crate::places::Place;
use crate::plan::Input;
use crate::testing::{FakeFrames, FakePoster, FakeWorkspace};
use crate::workspace::{Opened, Opening};

/// Its window is at 100, 100 and of 400 x 300.
const NOTES: i32 = 500;
const CHAT: i32 = 600;
const MENU: u32 = 7;
/// The window of Chat, once it has one.
const CHATS: u32 = 2;
const ANSWER: u32 = 9;
const WINDOW: Rect = Rect::new(0.0, 0.0, 300.0, 200.0);
const INSIDE: Point = Point::new(150.0, 150.0);
const OUTSIDE: Point = Point::new(50.0, 50.0);

struct World {
    desk: Arc<FakeDesk>,
    own: OwnWindows,
    sent: FakePoster,
    mac: FakeWorkspace,
    frames: FakeFrames,
    runner: Runner,
    brake: Brake,
}

/// Notes is in front, with a window. Chat runs behind it.
fn world() -> World {
    let desk = Arc::new(FakeDesk::new());
    desk.open_app(CHAT, "Chat", "org.example.chat");
    desk.open_app(NOTES, "Notes", "org.example.notes");
    desk.open_window(1, NOTES, Rect::new(100.0, 100.0, 400.0, 300.0));
    let own = OwnWindows::default();
    let (sent, mac, frames) = (FakePoster::default(), FakeWorkspace::default(), FakeFrames::default());
    let runner = Runner::new(
        desk.clone(),
        own.clone(),
        Box::new(sent.clone()),
        Box::new(mac.clone()),
        Box::new(frames.clone()),
    );
    World {
        desk,
        own,
        sent,
        mac,
        frames,
        runner,
        brake: Brake::default(),
    }
}

impl World {
    /// So long after so many events, this happens on the Mac.
    fn later(&self, events: usize, after: Duration, happens: impl FnOnce(&FakeDesk) + Send + 'static) {
        let desk = self.desk.clone();
        let mut happens = Some(happens);
        self.sent.after(events, move || {
            let (desk, happens) = (desk.clone(), happens.take().expect("once"));
            thread::spawn(move || {
                thread::sleep(after);
                happens(&desk);
            });
        });
    }

    fn run(&mut self, order: Order, scope: &Scope) -> Result<Done, Refusal> {
        self.runner.run(&order, scope, &self.brake.ticket())
    }

    fn act(&mut self, action: Action, scope: &Scope) -> Result<Done, &'static str> {
        code(self.run(Order::Act(action), scope))
    }

    fn open(&mut self, name: &str, scope: &Scope) -> Result<Done, &'static str> {
        code(self.run(Order::Open(name.into()), scope))
    }

    /// Notes with this in its window, the last one with the caret.
    fn show(&self, elements: &[Arc<FakeElement>]) {
        let app = FakeElement::new("AXApplication").placed(Rect::new(0.0, 0.0, 1440.0, 900.0));
        let caret: Handle = elements.last().unwrap().clone();
        let app = app.with("AXFocusedUIElement", Attribute::Element(caret));
        self.desk.describe(NOTES, app.around(elements).of(NOTES));
    }

    /// Freefall shows an answer over Notes, on every layer that is not that
    /// of a menu.
    fn show_answer(&self) {
        self.desk.show(Window {
            id: ANSWER,
            pid: own(),
            owner: "Freefall".into(),
            layer: 999,
            area: Rect::new(100.0, 100.0, 150.0, 100.0),
            alpha: 1.0,
        });
        self.own.draw_on([ANSWER]);
    }

    /// Chat has a window, in front of all others.
    fn show_chat(&self) {
        self.desk.open_window(CHATS, CHAT, WINDOW);
        self.desk.bring_forward(CHAT);
    }

    /// Chat is known by its name, and opens when it is asked to.
    fn chat_opens(&self) {
        self.mac.knows("chat", Place::App("/Applications/Chat.app".into()));
        self.mac.opens_in(CHAT, "Chat");
    }

    fn front(&self) -> Option<i32> {
        self.desk.front().map(|app| app.pid)
    }

    /// Where a scroll went, and how far down. By the picture alone it would be
    /// 500 points.
    fn scroll(&mut self, at: Point, reach: Reach, scope: &Scope) -> (Point, i32) {
        self.act(scroll(at, reach), scope).unwrap();
        self.turned().unwrap()
    }

    /// Where the wheel turned, and how far down.
    fn turned(&self) -> Option<(Point, i32)> {
        let turn = |(input, _)| match input {
            Input::Scroll { at, down, .. } => Some((at, -down)),
            _ => None,
        };
        let turns = self.sent.sent().into_iter().filter_map(turn);
        turns.reduce(|(at, far), (_, down)| (at, far + down))
    }

    /// The keys that went out, and where.
    fn keys(&self) -> Vec<(Key, To)> {
        let sent = self.sent.sent().into_iter();
        let key = |(input, to)| match input {
            Input::KeyDown(key) => Some((key, to)),
            _ => None,
        };
        sent.filter_map(key).collect()
    }
}

fn own() -> i32 {
    std::process::id() as i32
}

/// Without what comes after the colon.
fn code(done: Result<Done, Refusal>) -> Result<Done, &'static str> {
    done.map_err(|refused| match refused.error {
        std::borrow::Cow::Borrowed(error) => error.split(':').next().unwrap(),
        std::borrow::Cow::Owned(error) => error.split(':').next().unwrap().to_owned().leak(),
    })
}

fn everywhere(mode: Mode) -> Scope {
    Scope {
        mode,
        app: None,
        sees_itself: false,
    }
}

/// Notes, and nothing else.
fn only_notes(mode: Mode) -> Scope {
    let app = Some(Target {
        name: "Notes".into(),
        shared: None,
    });
    Scope {
        app,
        ..everywhere(mode)
    }
}

fn click(at: Point) -> Action {
    let (button, count) = (Button::Left, 1);
    Action::Click { at, button, count }
}

fn text(text: &str) -> Action {
    Action::Type(text.into())
}

fn scroll(at: Point, reach: Reach) -> Action {
    let (by, reach) = ((0.0, 500.0), Some(reach));
    Action::Scroll { at, by, reach }
}

fn field() -> Arc<FakeElement> {
    let field = FakeElement::new("AXTextField").of(NOTES).holding("");
    field.placed(Rect::new(140.0, 140.0, 100.0, 20.0)).writing().taking(&[
        "AXFocused",
        "AXSelectedText",
        "AXSelectedTextRange",
        "AXValue",
    ])
}

fn button() -> Arc<FakeElement> {
    let button = FakeElement::new("AXButton")
        .of(NOTES)
        .titled("Send")
        .doing(&["AXPress"]);
    button.placed(Rect::new(140.0, 140.0, 100.0, 20.0))
}

fn use_of(element: &Arc<FakeElement>, deed: Deed) -> Use {
    let element: Handle = element.clone();
    Use {
        as_it_was: element.facts().unwrap(),
        element,
        deed,
        seen: Rect::new(0.0, 0.0, 1440.0, 900.0),
        only_ax: false,
    }
}

fn using(it: Use) -> Order {
    Order::Use(Box::new(it))
}

#[test]
fn a_guide_never_acts() {
    let mut world = world();
    let button = button();
    for order in [
        Order::Act(click(INSIDE)),
        using(use_of(&button, Deed::Press)),
        Order::Open("Notes".into()),
        Order::Tab(Tab::Named("Notes".into())),
        Order::Cancel { any: true },
        Order::Copy(PNG.into()),
    ] {
        assert_eq!(code(world.run(order, &everywhere(Mode::Guide))), Err("guide_mode"));
    }
    assert!(world.sent.sent().is_empty() && world.mac.opened().is_empty() && world.mac.copied().is_empty());
    assert!(button.done().is_empty());
}

#[test]
fn a_dry_run_only_says_what_it_would_hold() {
    let mut world = world();
    let dry = everywhere(Mode::DryRun);
    for action in [click(OUTSIDE), text("hi"), Action::Hold("shift")] {
        assert!(world.act(action, &dry).is_ok());
    }
    let is_nowhere = |(_, to): &(Input, To)| *to == To::Nowhere;
    assert!(world.sent.sent().iter().all(is_nowhere));
    assert_eq!(world.runner.held(), ["shift"]);
    assert_eq!(
        world.act(Action::Press(vec!["cmd", "shift", "q"]), &dry),
        Err("bad_command")
    );
    assert!(world.runner.held().is_empty());
    let button = button();
    assert!(
        world
            .run(using(use_of(&button, Deed::Press)), &only_notes(Mode::DryRun))
            .is_ok()
    );
    assert!(world.run(Order::Copy(PNG.into()), &dry).is_ok());
    assert!(button.done().is_empty() && world.mac.copied().is_empty());
}

#[test]
fn on_the_whole_screen_everything_goes_to_the_mac() {
    let mut world = world();
    let drive = everywhere(Mode::Drive);
    world.desk.bring_forward(CHAT);
    for action in [click(OUTSIDE), text("hi"), Action::Press(vec!["cmd", "space"])] {
        assert!(world.act(action, &drive).is_ok());
    }
    let sent = world.sent.sent();
    assert_eq!(sent.len(), 8);
    assert!(sent.iter().all(|(_, to)| *to == To::System));
}

fn drive_and_background() -> [Scope; 4] {
    let scopes = |mode| [everywhere(mode), only_notes(mode)];
    let ([one, two], [three, four]) = (scopes(Mode::Drive), scopes(Mode::Background));
    [one, two, three, four]
}

#[test]
fn a_page_is_what_can_be_seen_of_what_scrolls_there() {
    let mut world = world();
    for scope in &drive_and_background() {
        let window = world.scroll(INSIDE, Reach::Pages(1.0), scope);
        assert_eq!(window, (INSIDE, 210), "it does not say what scrolls: {scope:?}");
    }
    let text = FakeElement::new("AXTextArea").placed(Rect::new(110.0, 140.0, 380.0, 900.0));
    let area = FakeElement::new("AXScrollArea").placed(Rect::new(110.0, 140.0, 380.0, 200.0));
    let bar = FakeElement::new("AXToolbar").placed(Rect::new(100.0, 100.0, 400.0, 40.0));
    let window = FakeElement::new("AXWindow").placed(Rect::new(100.0, 100.0, 400.0, 300.0));
    world.show(&[window.around(&[bar, area.around(&[text])])]);
    for scope in &drive_and_background() {
        let mut far = |reach| world.scroll(INSIDE, reach, scope);
        assert_eq!(far(Reach::Pages(1.0)), (INSIDE, 180), "{scope:?}");
        assert_eq!(far(Reach::Pages(-0.5)), (INSIDE, -90));
        assert!(far(Reach::Bottom).1 > 100_000 && far(Reach::Top).1 < -100_000);
    }
    let drive = everywhere(Mode::Drive);
    for (section, far) in [(Reach::NextSection, 180), (Reach::PreviousSection, -180)] {
        assert_eq!(
            world.scroll(INSIDE, section, &drive),
            (INSIDE, far),
            "it has no headings"
        );
    }
    let on_the_bar = Point::new(150.0, 110.0);
    let middle = Point::new(300.0, 240.0);
    assert_eq!(world.scroll(on_the_bar, Reach::Pages(1.0), &drive), (middle, 180));
    let nowhere = world.scroll(OUTSIDE, Reach::Pages(1.0), &drive);
    assert_eq!(nowhere, (OUTSIDE, 500), "no window is there");
}

#[test]
fn a_scroll_in_the_middle_of_the_screen_is_for_the_app_in_front() {
    const MIDDLE: Point = Point::new(720.0, 450.0);
    let drive = everywhere(Mode::Drive);
    let mut world = world();
    // Notes is in front, beside the middle.
    world
        .desk
        .open_window(CHATS, CHAT, Rect::new(600.0, 100.0, 700.0, 700.0));
    let notes = Point::new(300.0, 250.0);
    let near = Point::new(MIDDLE.x + 2.0, MIDDLE.y - 1.0);
    assert_eq!(world.scroll(near, Reach::Pages(1.0), &drive), (notes, 210));
    let by_pixels = |at| Action::Scroll {
        at,
        by: (0.0, 70.0),
        reach: None,
    };
    world.act(by_pixels(MIDDLE), &drive).unwrap();
    assert_eq!(world.turned(), Some((notes, 70)));
    let in_chat = Point::new(700.0, 500.0);
    assert_eq!(
        world.scroll(in_chat, Reach::Pages(1.0), &drive),
        (in_chat, 490),
        "it says where"
    );
    world.desk.bring_forward(CHAT);
    assert_eq!(world.scroll(MIDDLE, Reach::Pages(1.0), &drive), (MIDDLE, 490));
}

fn heading(title: &str, y: f64, h: f64) -> Arc<FakeElement> {
    let heading = FakeElement::new("AXHeading").titled(title);
    heading.placed(Rect::new(200.0, y, 250.0, h))
}

impl World {
    /// A page of which 200 points can be seen, from 140 on: a section comes to
    /// 160.
    fn show_page(&self, parts: &[Arc<FakeElement>]) {
        let page = FakeElement::new("AXWebArea").placed(Rect::new(110.0, 140.0, 380.0, 200.0));
        self.show(&[page.around(parts)]);
    }
}

#[test]
fn a_section_comes_to_the_top() {
    let beside = Point::new(120.0, 200.0);
    let over = Point::new(325.0, 200.0);
    let words = |words: &str| scroll(beside, Reach::Words(words.into()));
    for scope in &drive_and_background() {
        let mut world = world();
        world.show_page(&[heading("Setup", 140.0, 1.0), heading("Install", 290.0, 20.0)]);
        assert_eq!(world.act(words("Prices"), scope), Err("no_such_text"));
        assert_eq!(world.turned(), None);
        let went = world.scroll(beside, Reach::NextSection, scope);
        assert_eq!(went, (over, 130), "{scope:?}");
    }
    let mut world = world();
    world.show_page(&[heading("Install", 160.0, 20.0)]);
    assert!(world.act(words("install"), &everywhere(Mode::Drive)).is_ok());
    assert_eq!(world.turned(), None, "it is there");
}

/// Its browser says of what is below only that it is.
#[test]
fn what_is_far_below_comes_into_view_first() {
    let mut world = world();
    // The page keeps some room at its top free: it is not quite the middle.
    let part = heading("Usage", 339.0, 1.0).coming_to(Rect::new(200.0, 240.0, 250.0, 20.0));
    let usage = || Reach::Words("usage".into());
    world.show_page(std::slice::from_ref(&part));
    let dry = everywhere(Mode::DryRun);
    assert!(world.act(scroll(INSIDE, usage()), &dry).is_ok());
    assert!(part.done().is_empty(), "it only says what it would do");
    let is_nowhere = |(_, to): (Input, To)| to == To::Nowhere;
    assert!(world.sent.sent().into_iter().all(is_nowhere));
    assert_eq!(world.scroll(INSIDE, usage(), &everywhere(Mode::Drive)).1, 80);
    assert_eq!(part.done(), ["AXScrollToVisible"]);
    // Fifty times a second while something is waited for.
    assert!(part.reads() < 12, "a page that jumped is there");
}

/// A wheel that turns while the page still glides turns for nothing. Chrome
/// tells only now and then where things are on the way.
#[test]
fn a_page_that_glides_is_waited_for() {
    let at = |y: f64| Rect::new(200.0, y, 250.0, 20.0);
    let edge = Rect::new(200.0, 339.0, 250.0, 1.0);
    for (way, far, arrives_ms) in [
        // 700 points, and it tells of the last one before it is there.
        (
            &[
                (0, edge),
                (340, at(270.0)),
                (500, at(236.0)),
                (670, at(231.0)),
                (730, at(230.0)),
            ][..],
            70,
            730,
        ),
        // 7600 points.
        (
            &[
                (0, edge),
                (1000, at(320.0)),
                (1200, at(280.0)),
                (1350, at(238.0)),
                (1500, at(230.0)),
            ],
            70,
            1500,
        ),
        // At the end of a page nothing comes to the middle.
        (&[(0, edge), (340, at(310.0)), (500, at(300.0))], 140, 500),
    ] {
        let mut world = world();
        world.show_page(&[heading("Usage", 339.0, 1.0).gliding(way)]);
        let start = Instant::now();
        let went = world.scroll(INSIDE, Reach::Words("usage".into()), &everywhere(Mode::Drive));
        assert_eq!(went.1, far, "{way:?}");
        assert!(start.elapsed() > Duration::from_millis(arrives_ms), "{way:?}");
    }
}

#[test]
fn the_second_of_two_sections_is_counted_from_the_first() {
    let mut world = world();
    let parts = [heading("One", 260.0, 20.0), heading("Two", 330.0, 10.0)];
    world.show_page(&parts);
    let drive = everywhere(Mode::Drive);
    assert_eq!(world.scroll(INSIDE, Reach::NextSection, &drive).1, 100);
    // The browser is late to tell.
    let tells = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        for (part, y) in parts.into_iter().zip([160.0, 230.0]) {
            let _ = part.placed(Rect::new(200.0, y, 250.0, 20.0));
        }
    });
    assert_eq!(world.scroll(INSIDE, Reach::NextSection, &drive).1, 70);
    tells.join().unwrap();
}

#[test]
fn with_one_app_no_press_lands_outside_of_it() {
    let mut world = world();
    let drive = only_notes(Mode::Drive);
    let (from, to) = (INSIDE, OUTSIDE);
    for action in [
        click(OUTSIDE),
        Action::Drag { from, to },
        Action::Drag { from: to, to: from },
        Action::Scroll {
            at: OUTSIDE,
            by: (0.0, 40.0),
            reach: None,
        },
    ] {
        assert_eq!(world.act(action, &drive), Err("off_target_window"));
        assert!(world.sent.sent().is_empty());
    }
    world.desk.open_window(2, CHAT, Rect::new(140.0, 140.0, 50.0, 50.0));
    let refused = world.run(Order::Act(click(INSIDE)), &drive).unwrap_err();
    assert_eq!(refused.note.as_deref(), Some("Blocked by Chat"));
    assert!(world.act(click(Point::new(300.0, 300.0)), &drive).is_ok());
    assert!(world.act(Action::Move(OUTSIDE), &drive).is_ok(), "it presses nothing");
}

#[test]
fn a_button_that_cannot_go_up_there_goes_back() {
    let mut world = world();
    let drive = only_notes(Mode::Drive);
    for action in [
        Action::Move(INSIDE),
        Action::HoldMouse(Button::Left),
        Action::Move(OUTSIDE),
    ] {
        assert!(world.act(action, &drive).is_ok());
    }
    world.sent.sent();
    assert_eq!(world.act(Action::ReleaseMouse, &drive), Err("off_target_window"));
    let (button, count) = (Button::Left, 1);
    let back = [
        Input::Drag(button, INSIDE),
        Input::Up {
            button,
            at: INSIDE,
            count,
        },
    ];
    assert_eq!(world.sent.sent(), back.map(|input| (input, To::System)));
    assert!(world.runner.held().is_empty());
}

#[test]
fn with_one_app_the_keys_go_to_it_alone() {
    let mut world = world();
    let drive = only_notes(Mode::Drive);
    assert!(world.act(Action::Press(vec!["cmd", "c"]), &drive).is_ok());
    assert_eq!(world.keys(), [("cmd", To::Process(NOTES)), ("c", To::Process(NOTES))]);
    assert_eq!(
        world.act(Action::Press(vec!["cmd", "space"]), &drive),
        Err("bad_command")
    );
    assert!(world.sent.sent().is_empty());
}

/// A shortcut in a menu: a character, and the modifiers as accessibility
/// numbers them (shift 1, option 2, control 4, and 8 without cmd).
fn at_keys((character, modifiers): (&str, u8)) -> Arc<FakeElement> {
    FakeElement::new("AXMenuItem")
        .with("AXMenuItemCmdChar", Attribute::Text(character.into()))
        .with("AXMenuItemCmdModifiers", Attribute::Number(modifiers.into()))
}

/// An app with a menu that has only these, the last one in a menu of its own at
/// the top.
fn with_menu(items: &[(&str, u8)]) -> Arc<FakeElement> {
    let around = |role: &str, inside: &[Arc<FakeElement>]| FakeElement::new(role).around(inside);
    let mut items: VecDeque<_> = items.iter().copied().map(at_keys).collect();
    if let Some(last) = items.pop_back() {
        items.push_front(around("AXMenuItem", &[around("AXMenu", &[last])]));
    }
    let menu = around("AXMenu", items.make_contiguous());
    let bar = around("AXMenuBar", &[around("AXMenuBarItem", &[menu])]);
    FakeElement::new("AXApplication").with("AXMenuBar", Attribute::Element(bar))
}

/// On a keyboard without keys for the signs, as a Spanish one.
#[test]
fn a_shortcut_goes_to_the_keys_that_a_menu_has_for_it() {
    let mut world = world();
    for (keys, there) in [
        ("cmd [", "cmd ñ"),
        ("cmd option [", "cmd option ñ"),
        ("cmd control [", "cmd control ñ"),
        ("cmd shift [", "cmd shift ñ"),
        ("cmd shift ]", "cmd shift ´"),
        ("cmd =", "cmd *"),
        ("cmd shift =", "cmd +"),
        ("cmd /", "cmd '"),
        ("cmd `", "cmd <"),
    ] {
        world.sent.moves(&names(keys), &names(there));
    }
    for (keys, items, pressed) in [
        ("cmd [", &[("N", 0), ("Ñ", 0), ("´", 0)][..], "cmd ñ"),
        ("cmd [", &[("Ñ", 1), ("Ñ", 2), ("Ñ", 8)], "cmd ["),
        ("cmd option [", &[("Ñ", 2)], "cmd option ñ"),
        ("cmd option [", &[("Ñ", 0)], "cmd option ["),
        ("cmd control [", &[("Ñ", 4)], "cmd control ñ"),
        ("cmd shift ]", &[("´", 0), ("´", 1)], "cmd shift ´"),
        // No menu has it there. The next tab has other keys, too, in most apps.
        ("cmd shift ]", &[("Ñ", 1), ("\t", 13), ("\t", 12)], "control tab"),
        ("cmd shift [", &[("\t", 12), ("\t", 13)], "control shift tab"),
        ("cmd shift ]", &[("\t", 4)], "cmd shift ]"),
        ("cmd =", &[("+", 0)], "cmd +"),
        ("cmd shift =", &[], "cmd +"),
        // The Mac itself takes this one, and a web page looks at the sign.
        ("cmd `", &[], "cmd <"),
        ("cmd /", &[], "cmd /"),
        // Nothing moved here.
        ("cmd c", &[("C", 0)], "cmd c"),
    ] {
        world.desk.describe(NOTES, with_menu(items));
        let press = Action::Press(names(keys));
        world.act(press, &everywhere(Mode::Drive)).unwrap();
        let sent: Vec<_> = world.keys().into_iter().map(|(key, _)| key).collect();
        assert_eq!(sent, names(pressed), "{keys} with {items:?}");
    }
}

#[test]
fn the_menus_are_those_of_the_app_that_gets_the_keys() {
    let mut world = world();
    world.sent.moves(&["cmd", "["], &["cmd", "ñ"]);
    let chat = with_menu(&[]);
    world.desk.describe(NOTES, with_menu(&[("Ñ", 0)]));
    world.desk.describe(CHAT, chat.clone());
    fn last(world: &mut World, keys: &[Key], scope: &Scope) -> (Key, To) {
        world.act(Action::Press(keys.to_vec()), scope).unwrap();
        world.keys().pop().unwrap()
    }
    let back = ["cmd", "["];
    let sent = last(&mut world, &back, &only_notes(Mode::Drive));
    assert_eq!(sent, ("ñ", To::Process(NOTES)));
    world.desk.bring_forward(CHAT);
    let sent = last(&mut world, &back, &only_notes(Mode::Background));
    assert_eq!(sent, ("ñ", To::Process(NOTES)));
    assert_eq!(chat.reads(), 0);
    let sent = last(&mut world, &back, &everywhere(Mode::Drive));
    assert_eq!(sent, ("[", To::System));
    // Nobody looks for what is where it always was.
    let looked = chat.reads();
    let sent = last(&mut world, &["cmd", "c"], &everywhere(Mode::Drive));
    assert_eq!((sent, chat.reads()), (("c", To::System), looked));
}

/// Somebody keeps thousands of bookmarks in a menu.
#[test]
fn a_menu_without_end_is_not_read_to_its_end() {
    let mut world = world();
    world.sent.moves(&["cmd", "/"], &["cmd", "'"]);
    let read = Arc::new(AtomicUsize::new(0));
    let slow = || {
        let read = read.clone();
        at_keys(("B", 0)).meanwhile(move || {
            read.fetch_add(1, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(50));
        })
    };
    let menu = FakeElement::new("AXMenu").around(&std::iter::repeat_with(slow).take(100).collect::<Vec<_>>());
    let app = FakeElement::new("AXApplication").with("AXMenuBar", Attribute::Element(menu));
    world.desk.describe(NOTES, app);
    let press = Action::Press(vec!["cmd", "/"]);
    world.act(press, &everywhere(Mode::Drive)).unwrap();
    assert_eq!(world.keys().pop().unwrap().0, "/");
    let read = read.load(Ordering::Relaxed);
    assert!((1..=30).contains(&read), "{read} of 100");
}

/// Keys by their names, with spaces between them.
fn names(keys: &'static str) -> Vec<Key> {
    keys.split(' ').collect()
}

#[test]
fn keys_for_the_mac_itself_go_to_no_app_and_not_out_of_one() {
    let mut world = world();
    for mode in [Mode::Background, Mode::Drive] {
        for keys in [["volumeup"].as_slice(), &["cmd", "shift", "3"]] {
            let press = || Action::Press(keys.to_vec());
            assert!(world.act(press(), &everywhere(mode)).is_ok());
            let sent: Vec<_> = keys.iter().map(|key| (*key, To::System)).collect();
            assert_eq!(world.keys(), sent, "{mode:?}");
            assert_eq!(world.act(press(), &only_notes(mode)), Err("bad_command"), "{mode:?}");
            assert!(world.keys().is_empty(), "{mode:?}");
        }
    }
    assert!(
        world
            .act(Action::Hold("brightnessup"), &everywhere(Mode::Background))
            .is_ok()
    );
    assert_eq!(world.runner.held(), ["brightnessup"]);
    world.runner.let_go();
    let up = (Input::KeyUp("brightnessup"), To::System);
    assert_eq!(world.sent.sent().last(), Some(&up));
}

#[test]
fn a_key_for_the_sound_takes_no_other_key_along() {
    let mut world = world();
    let behind = everywhere(Mode::Background);
    let closes = Action::Press(vec!["cmd", "w", "volumeup"]);
    assert_eq!(world.act(closes, &behind), Err("bad_command"));
    assert!(world.keys().is_empty());
    let a_little = Action::Press(vec!["shift", "option", "volumeup"]);
    assert!(world.act(a_little, &behind).is_ok());
    let keys = world.keys();
    assert!(
        keys.len() == 3 && keys.iter().all(|(_, to)| *to == To::System),
        "{keys:?}"
    );
    assert!(world.act(Action::Press(vec!["shift"]), &behind).is_ok());
    assert_eq!(world.keys(), [("shift", To::Process(NOTES))]);
}

#[test]
fn nothing_is_typed_while_the_app_is_not_in_front() {
    let mut world = world();
    let drive = only_notes(Mode::Drive);
    assert!(world.act(Action::Hold("shift"), &drive).is_ok());
    world.desk.bring_forward(CHAT);
    world.sent.sent();
    assert_eq!(world.act(text("hi"), &drive), Err("target_not_front"));
    assert_eq!(world.sent.sent(), [(Input::KeyUp("shift"), To::Process(NOTES))]);
    assert!(
        world.act(click(INSIDE), &drive).is_ok(),
        "a click is what brings it there"
    );
}

#[test]
fn a_click_may_still_be_bringing_it_forward() {
    let mut world = world();
    world.desk.bring_forward(CHAT);
    let desk = world.desk.clone();
    let click = std::thread::spawn(move || {
        std::thread::sleep(LOOK);
        desk.bring_forward(NOTES);
    });
    assert!(world.act(text("hi"), &only_notes(Mode::Drive)).is_ok());
    click.join().unwrap();
}

/// In one piece they are something pasted to the program there, and nothing is sent.
#[test]
fn a_return_in_a_terminal_goes_when_the_text_is_there() {
    const TERMINAL: i32 = 700;
    let mut world = world();
    world.desk.open_app(TERMINAL, "Terminal", "com.apple.Terminal");
    let field = FakeElement::new("AXTextArea").with("AXValue", Attribute::Text("$ ".into()));
    let field = field.writing().late(3);
    let root = FakeElement::new("AXApplication").of(TERMINAL);
    let root = root.with("AXFocusedUIElement", Attribute::Element(field.clone()));
    world.desk.describe(TERMINAL, root);

    field.set("AXValue", Attribute::Text("$ make".into()));
    world
        .act(Action::Type("make\n".into()), &everywhere(Mode::Drive))
        .unwrap();
    let sent: Vec<_> = world.sent.sent().into_iter().map(|(input, _)| input).collect();
    let make = [
        Input::Text("make".into()),
        Input::KeyDown("return"),
        Input::KeyUp("return"),
    ];
    // The last time to see what the Return sends.
    assert_eq!((sent, field.reads()), (make.to_vec(), 5));

    // Something else has the keys.
    world
        .act(Action::Type("make test".into()), &everywhere(Mode::Drive))
        .unwrap();
    let refused = world.act(Action::Press(vec!["return"]), &everywhere(Mode::Drive));
    assert_eq!(refused.unwrap_err(), "no_echo");
    assert_eq!(world.keys(), []);
}

/// It goes by itself when that is done. Whoever says "send it" meanwhile is told so.
#[test]
fn nothing_is_pressed_for_a_text_that_waits_while_the_program_there_compacts() {
    const TERMINAL: i32 = 700;
    let line = "─".repeat(40);
    let claude = |waits: &str, boxed: &str| {
        format!(
            "❯ and the tests\n{waits}✽ Compacting conversation… (4s)\n{line}\n❯ {boxed}\n{line}\n  ⏸ manual mode on"
        )
    };
    let (waits, hint) = (
        "  ⎿  Queued · ctrl+x ctrl+s to send now\n",
        "Press up to edit queued messages",
    );
    for (shows, keys, done) in [
        (claude(waits, hint), vec!["control", "x"], Err("compacting")),
        (claude(waits, hint), vec!["control", "s"], Err("compacting")),
        (claude(waits, hint), vec!["return"], Err("compacting")),
        (claude(waits, ""), vec!["return"], Err("compacting")),
        // One more goes into the queue.
        (claude(waits, "and the lint"), vec!["return"], Ok(true)),
        (claude("", "and the lint"), vec!["return"], Ok(true)),
        (claude(waits, hint), vec!["escape"], Ok(false)),
    ] {
        let mut world = world();
        world.desk.open_app(TERMINAL, "Terminal", "com.apple.Terminal");
        let field = FakeElement::new("AXTextArea").with("AXValue", Attribute::Text(shows.clone()));
        let root = FakeElement::new("AXApplication").of(TERMINAL);
        let root = root.with("AXFocusedUIElement", Attribute::Element(field));
        world.desk.describe(TERMINAL, root);
        let goes_out = done.is_ok();
        let came = world.act(Action::Press(keys.clone()), &everywhere(Mode::Drive));
        assert_eq!(came.map(|done| done.unread), done, "{keys:?} {shows}");
        assert_eq!(world.sent.sent().is_empty(), !goes_out, "{keys:?} {shows}");
    }
}

/// It may keep it for later, and the next line does not wait for that.
#[test]
fn a_return_says_when_a_program_in_a_terminal_has_yet_to_read_it() {
    const TERMINAL: i32 = 700;
    let line = "─".repeat(40);
    let claude = format!("⏺ Hello!\n{line}\n❯ hi\n{line}\n  ⏸ manual mode on");
    for (shows, order, unread) in [
        (claude.as_str(), "press return", true),
        (claude.as_str(), "press tab", false),
        ("$ hi", "press return", false),
    ] {
        let mut world = world();
        world.desk.open_app(TERMINAL, "Terminal", "com.apple.Terminal");
        let field = FakeElement::new("AXTextArea").holding(shows);
        let root = FakeElement::new("AXApplication").of(TERMINAL);
        let root = root.with("AXFocusedUIElement", Attribute::Element(field));
        world.desk.describe(TERMINAL, root);
        let key = order.strip_prefix("press ").unwrap();
        let done = world.act(Action::Press(vec![key]), &everywhere(Mode::Drive));
        assert_eq!(done.unwrap().unread, unread, "{shows} {order}");
        assert_eq!(world.runner.sent().is_some(), unread);
    }
}

const RETURN: fn() -> Order = || Order::Act(Action::Press(vec!["return"]));

/// `then`: what comes of it, once so many `events` are out.
fn sends(
    world: &mut World,
    order: Order,
    scope: &Scope,
    (events, then): (usize, impl FnMut() + Send + 'static),
) -> Result<(), &'static str> {
    world.sent.after(events, then);
    let sent = world.runner.run_to_send(&order, scope, &world.brake.ticket());
    code(sent).map(drop)
}

/// Its window closes when there is no `value`.
fn says(field: &Arc<FakeElement>, value: impl Into<Option<&'static str>>) -> (usize, impl FnMut() + Send + 'static) {
    let (field, value) = (field.clone(), value.into());
    (1, move || match value {
        Some(value) => {
            field.set("AXValue", Attribute::Text(value.into()));
        }
        None => field.forget(),
    })
}

#[test]
fn what_is_sent_leaves_its_field() {
    let type_it = || Order::Act(text("Hi\n"));
    let press_send = || Order::Act(click(INSIDE));
    for (order, before, then, done) in [
        (RETURN(), "I'm late", Some("\n"), Ok(())),
        (press_send(), "I'm late", Some("Message"), Ok(())),
        (press_send(), "I'm late", None, Ok(())),
        (type_it(), "", Some(""), Ok(())),
        // There it begins a new line.
        (RETURN(), "I'm late", Some("I'm late\n"), Err("still_there")),
        // And it mends the last word.
        (
            RETURN(),
            "The train is late again, so I'm laet",
            Some("The train is late again, so I'm late\n"),
            Err("still_there"),
        ),
        (type_it(), "", Some("Hi\n"), Err("still_there")),
        // The button is off.
        (press_send(), "I'm late", Some("I'm late"), Err("still_there")),
    ] {
        let (mut world, field) = (world(), field().holding(before));
        world.show(std::slice::from_ref(&field));
        let everywhere = everywhere(Mode::Drive);
        world.act(Action::Hold("shift"), &everywhere).unwrap();
        let sent = sends(&mut world, order, &everywhere, says(&field, then));
        assert_eq!(sent, done, "{before:?}, then {then:?}");
        assert_eq!(
            world.runner.held().is_empty(),
            done.is_err(),
            "an error leaves nothing down"
        );
    }
}

/// Not even what was typed in it, or that this is gone.
#[test]
fn a_field_may_take_a_moment_to_say_it() {
    let (mut world, field, everywhere) = (world(), field().late(3), everywhere(Mode::Drive));
    world.show(std::slice::from_ref(&field));
    says(&field, "Hi").1();
    let stays = sends(&mut world, RETURN(), &everywhere, (1, || {}));
    assert_eq!(stays, Err("still_there"));
    let goes = sends(&mut world, RETURN(), &everywhere, says(&field, ""));
    assert_eq!(goes, Ok(()));
}

#[test]
fn it_is_the_field_of_the_app_that_the_line_is_for() {
    for (order, scope) in [
        (RETURN(), only_notes(Mode::Drive)),
        (RETURN(), only_notes(Mode::Background)),
        // It goes on from the click before it.
        (RETURN(), everywhere(Mode::Background)),
        (using(use_of(&button(), Deed::Press)), only_notes(Mode::Background)),
    ] {
        let mut world = world();
        let (button, field) = (button(), field().holding("Hi"));
        world.show(&[button.clone(), field]);
        world.act(click(INSIDE), &scope).unwrap();
        world.desk.say_who_types(Ok(Some(CHAT)));
        if scope.mode == Mode::Background {
            world.desk.bring_forward(CHAT);
        }
        let sent = sends(&mut world, order, &scope, (1, || {}));
        assert_eq!(sent, Err("still_there"), "{scope:?}");
    }
}

#[test]
fn a_field_that_does_not_say_what_it_holds_counts_as_sent() {
    let secret = || Attribute::Text("AXSecureTextField".into());
    let empty = "\u{feff}\n";
    for (field, mode) in [
        (field().silent_on("AXValue", Unanswered::NoReply), Mode::Drive),
        (field().holding("Hi").with("AXSubrole", secret()), Mode::Drive),
        (field().holding(empty), Mode::Drive),
        (button().holding("Hi"), Mode::Drive),
        // Nothing goes out.
        (self::field().holding("Hi"), Mode::DryRun),
    ] {
        let mut world = world();
        world.show(&[field]);
        let sent = sends(&mut world, RETURN(), &everywhere(mode), (1, || {}));
        assert_eq!(sent, Ok(()));
    }
}

/// The field in it may go on saying what it held.
#[test]
fn what_is_sent_can_leave_with_its_window() {
    const MAILS: u32 = 1;
    const MAIL: u32 = 3;
    for (closes, done) in [(MAIL, Ok(())), (MAILS, Err("still_there"))] {
        let mut world = world();
        world.show(&[field().holding("I'm late")]);
        world.desk.open_window(MAIL, NOTES, WINDOW);
        let desk = world.desk.clone();
        let then = (1, move || desk.close_window(closes));
        let sent = sends(&mut world, RETURN(), &everywhere(Mode::Drive), then);
        assert_eq!(sent, done, "window {closes} closes");
    }
}

#[test]
fn a_stop_ends_the_look_at_a_field() {
    let mut world = world();
    world.show(&[field().holding("Hi")]);
    let brake = world.brake.clone();
    let last = (2, move || brake.pull());
    let sent = sends(&mut world, RETURN(), &everywhere(Mode::Drive), last);
    assert_eq!(sent, Ok(()), "and not that it is still there");
}

#[test]
fn typing_stops_when_the_app_leaves_the_front() {
    let mut world = world();
    let desk = world.desk.clone();
    world.sent.after(2, move || desk.bring_forward(CHAT));
    let long = Order::Act(text(&"a".repeat(90)));
    let refused = world.run(long, &only_notes(Mode::Drive)).unwrap_err();
    assert!(refused.error.starts_with("target_changed: "), "{refused:?}");
    assert!(refused.at.is_some(), "some of it is there");
    assert_eq!(world.sent.sent().len(), 2);
}

#[test]
fn what_was_held_when_the_app_left_goes_up_in_it() {
    let mut world = world();
    let desk = world.desk.clone();
    world.sent.after(1, move || desk.bring_forward(CHAT));
    let keys = Action::Press(vec!["cmd", "c"]);
    assert_eq!(world.act(keys, &only_notes(Mode::Drive)), Err("target_changed"));
    let sent = [Input::KeyDown("cmd"), Input::KeyUp("cmd")];
    assert_eq!(world.sent.sent(), sent.map(|input| (input, To::Process(NOTES))));
}

fn item() -> Arc<FakeElement> {
    let item = FakeElement::new("AXMenuItem").of(NOTES).titled("France");
    item.placed(Rect::new(140.0, 140.0, 100.0, 20.0)).doing(&["AXPress"])
}

/// A menu of Notes is open.
fn world_with_menu() -> World {
    let world = world();
    world
        .desk
        .float_window(MENU, NOTES, Rect::new(140.0, 140.0, 100.0, 80.0));
    world
}

/// The app does what was picked only then.
#[test]
fn what_comes_after_a_pick_waits_until_the_menu_has_closed() {
    for pick in [
        using(use_of(&item(), Deed::Press)),
        Order::Act(click(INSIDE)),
        Order::Act(Action::Press(vec!["return"])),
    ] {
        let mut world = world_with_menu();
        let desk = world.desk.clone();
        let closing = std::thread::spawn(move || {
            std::thread::sleep(3 * LOOK);
            let closed = Instant::now();
            desk.close_window(MENU);
            closed
        });
        let done = world.run(pick, &only_notes(Mode::Drive)).unwrap();
        assert!(done.at >= closing.join().unwrap(), "no picture from before shows it");
    }
}

#[test]
fn a_menu_that_opens_another_one_is_ready() {
    let mut world = world_with_menu();
    let desk = world.desk.clone();
    world.sent.after(1, move || {
        desk.float_window(8, NOTES, Rect::new(240.0, 140.0, 100.0, 80.0))
    });
    let start = Instant::now();
    assert!(world.act(click(INSIDE), &only_notes(Mode::Drive)).unwrap().at > start);
}

#[test]
fn a_stop_ends_the_wait_for_a_menu() {
    let mut world = world_with_menu();
    let brake = world.brake.clone();
    let start = Instant::now();
    let stopping = std::thread::spawn(move || {
        std::thread::sleep(3 * LOOK);
        brake.pull();
    });
    let done = world.act(click(INSIDE), &only_notes(Mode::Drive));
    assert!(done.is_ok(), "it was pressed");
    assert!(start.elapsed() < Duration::from_millis(900));
    stopping.join().unwrap();
}

#[test]
fn only_a_pick_in_a_menu_waits() {
    let (menu, none) = (world_with_menu(), world());
    let press = |keys: &[Key]| Order::Act(Action::Press(keys.to_vec()));
    let picks = |world: &World, order: Order, mode| world.runner.menu_of(&order, &only_notes(mode)).is_some();
    for mode in [Mode::Drive, Mode::Background] {
        assert!(picks(&menu, using(use_of(&item(), Deed::Press)), mode));
        assert!(picks(&menu, Order::Act(click(INSIDE)), mode));
        assert!(picks(&menu, press(&["space"]), mode));
        for order in [
            using(use_of(&button(), Deed::Press)),
            Order::Act(click(Point::new(400.0, 300.0))),
            Order::Act(text("Fra")),
            press(&["down"]),
            press(&["cmd", "return"]),
        ] {
            assert!(!picks(&menu, order, mode));
        }
        assert!(!picks(&none, press(&["return"]), mode));
    }
    assert!(!picks(&menu, Order::Act(click(INSIDE)), Mode::DryRun));
}

/// That need not be the one in front.
#[test]
fn return_picks_in_a_menu_of_the_app_it_goes_to() {
    let mut world = world_with_menu();
    let pick = Order::Act(Action::Press(vec!["return"]));
    let waits = |world: &World, scope: &Scope| world.runner.menu_of(&pick, scope).is_some();
    world.desk.bring_forward(CHAT);
    assert!(waits(&world, &only_notes(Mode::Background)));
    for mode in [Mode::Background, Mode::Drive] {
        assert!(!waits(&world, &everywhere(mode)), "it goes to Chat");
    }
    let beside = Point::new(400.0, 300.0);
    world.act(click(beside), &everywhere(Mode::Background)).unwrap();
    assert!(
        waits(&world, &everywhere(Mode::Background)),
        "the last line went to Notes"
    );
}

#[test]
fn an_app_that_was_quit_or_started_again_gets_nothing() {
    let mut world = world();
    let mut drive = only_notes(Mode::Drive);
    let app = drive.app.as_mut().unwrap();
    app.shared = Some(Process { pid: NOTES, started: 0 });
    assert_eq!(world.act(text("hi"), &drive), Err("no_target_app"));
    world.desk.quit(NOTES);
    assert_eq!(world.act(text("hi"), &only_notes(Mode::Drive)), Err("no_target_app"));
    assert!(world.sent.sent().is_empty());
}

#[test]
fn what_the_mac_does_not_take_leaves_nothing_down() {
    let mut world = world();
    world.sent.take_only(1);
    let refused = world.act(Action::Press(vec!["cmd", "c"]), &everywhere(Mode::Drive));
    assert_eq!(refused, Err("no room"));
    assert!(world.runner.held().is_empty());
}

#[test]
fn a_pulled_brake_stops_between_two_events() {
    let mut world = world();
    let (drive, brake) = (everywhere(Mode::Drive), world.brake.clone());
    world.sent.after(4, move || brake.pull());
    let (from, to) = (INSIDE, OUTSIDE);
    assert_eq!(world.act(Action::Drag { from, to }, &drive), Err("interrupted"));
    let sent = world.sent.sent();
    let (button, count) = (Button::Left, 1);
    assert_eq!(sent.len(), 6);
    assert_eq!(
        sent[5].0,
        Input::Up {
            button,
            at: from,
            count
        },
        "back where it went down"
    );
}

/// As a terminal that draws what is in the tab: it would find all of the drag at once.
#[test]
fn a_drag_waits_for_an_app_that_is_busy() {
    let mut world = world();
    let app = || FakeElement::new("AXApplication").of(NOTES);
    world
        .desk
        .describe(NOTES, app().silent_on("AXRole", Unanswered::NoReply));
    let (sent, free) = (world.sent.clone(), app());
    let meanwhile = later(&world, move |desk| {
        let (button, count) = (Button::Left, 1);
        let grab = [
            Input::Move(INSIDE),
            Input::Down {
                button,
                at: INSIDE,
                count,
            },
        ];
        assert_eq!(sent.sent(), grab.map(|input| (input, To::System)), "no step yet");
        desk.describe(NOTES, free);
    });
    let (from, to) = (INSIDE, Point::new(400.0, 300.0));
    assert!(world.act(Action::Drag { from, to }, &everywhere(Mode::Drive)).is_ok());
    meanwhile.join().unwrap();
    let sent = world.sent.sent();
    assert_eq!(sent.len(), 10 + 1);
    assert_eq!(sent[9].0, Input::Drag(Button::Left, to));
}

#[test]
fn an_order_from_before_a_stop_does_nothing() {
    let mut world = world();
    world.mac.knows("notes", Place::App("/Applications/Notes.app".into()));
    let button = button();
    let before = world.brake.ticket();
    world.brake.pull();
    for order in [
        Order::Act(click(INSIDE)),
        Order::Open("Notes".into()),
        Order::Tab(Tab::Named("Notes".into())),
        Order::Cancel { any: true },
        Order::Copy(PNG.into()),
        using(use_of(&button, Deed::Press)),
    ] {
        let refused = world.runner.run(&order, &only_notes(Mode::Drive), &before);
        assert_eq!(code(refused), Err("interrupted"));
    }
    assert!(world.sent.sent().is_empty() && button.done().is_empty());
    assert!(world.mac.opened().is_empty() && world.mac.copied().is_empty());
}

/// Esc twice while the app thinks about that answer. What had been done by
/// then, once it came so far.
fn stops_at(answer: usize, element: &Arc<FakeElement>, brake: Brake) -> Arc<OnceLock<Vec<String>>> {
    let (asked, done) = (AtomicUsize::new(1), Arc::new(OnceLock::new()));
    let (me, by_then) = (Arc::downgrade(element), done.clone());
    let _ = element.clone().meanwhile(move || {
        if asked.fetch_add(1, Ordering::Relaxed) == answer {
            by_then.set(me.upgrade().unwrap().done()).unwrap();
            brake.pull();
        }
    });
    done
}

#[test]
fn after_a_stop_an_app_is_told_to_do_nothing() {
    type Make = fn() -> Arc<FakeElement>;
    type Lines<'a> = &'a dyn Fn(&Arc<FakeElement>) -> Vec<Order>;
    let (behind, notes) = (everywhere(Mode::Background), only_notes(Mode::Background));
    let named = |element: &Arc<FakeElement>, deed| vec![using(use_of(element, deed))];
    let press = |keys: &[Key]| Order::Act(Action::Press(keys.to_vec()));
    let form = || field().doing(&["AXConfirm"]);
    let cases: [(Make, Lines, &Scope); 8] = [
        (button, &|button| named(button, Deed::Press), &notes),
        (button, &|_| vec![Order::Act(click(INSIDE))], &behind),
        (field, &|field| named(field, Deed::Focus), &notes),
        (field, &|field| named(field, Deed::Type("hi".into())), &notes),
        (field, &|_| vec![Order::Act(text("hi"))], &behind),
        (field, &|_| vec![press(&["cmd", "a"])], &behind),
        (field, &|_| vec![press(&["cmd", "a"]), Order::Act(text("hi"))], &behind),
        (form, &|_| vec![press(&["return"])], &behind),
    ];
    for (case, (element, lines, scope)) in cases.into_iter().enumerate() {
        for answer in 1.. {
            let (mut world, element) = (world(), element());
            world.show(std::slice::from_ref(&element));
            let mut lines = lines(&element);
            let last = lines.pop().unwrap();
            for line in lines {
                assert!(world.run(line, scope).is_ok());
            }
            let by_then = stops_at(answer, &element, world.brake.clone());
            let ran = world.run(last, scope);
            let Some(by_then) = by_then.get() else {
                assert!(ran.is_ok() && answer > 1, "case {case}: {ran:?}");
                break;
            };
            assert_eq!(&element.done(), by_then, "case {case}, answer {answer}");
            assert!(world.sent.sent().is_empty(), "case {case}, answer {answer}");
        }
    }
}

#[test]
fn behind_the_others_an_app_is_asked_first() {
    let mut world = world();
    let behind = everywhere(Mode::Background);
    let button = button();
    world.show(std::slice::from_ref(&button));
    assert!(world.act(click(INSIDE), &behind).is_ok());
    assert_eq!(button.done(), ["AXPress"]);
    assert!(world.sent.sent().is_empty());
    for (button_, count) in [(Button::Right, 1), (Button::Left, 2)] {
        let at = INSIDE;
        let click = Action::Click {
            at,
            button: button_,
            count,
        };
        assert!(world.act(click, &behind).is_ok());
        let sent = world.sent.sent();
        assert!(!sent.is_empty() && sent.iter().all(|(_, to)| *to == To::Process(NOTES)));
    }
    assert!(world.act(Action::Hold("shift"), &behind).is_ok());
    assert!(world.act(click(INSIDE), &behind).is_ok());
    assert_eq!(button.done().len(), 1, "with shift it is another kind of click");
    let notes = only_notes(Mode::Background);
    assert!(world.run(using(use_of(&button, Deed::Press)), &notes).is_ok());
    assert_eq!(button.done().len(), 1, "also when the line names the button");
}

/// It is in the picture, over the apps. Its X takes it away.
#[test]
fn a_press_on_an_answer_is_for_none_of_the_apps() {
    let behind = everywhere(Mode::Background);
    let press = |button, count| {
        let at = INSIDE;
        Action::Click { at, button, count }
    };
    let drag = Action::Drag {
        from: INSIDE,
        to: Point::new(400.0, 300.0),
    };
    for press in [
        press(Button::Left, 1),
        press(Button::Left, 2),
        press(Button::Right, 1),
        drag,
    ] {
        let mut world = world();
        let button = button();
        world.show(std::slice::from_ref(&button));
        world.act(text("hi"), &behind).unwrap();
        world.sent.sent();
        world.show_answer();
        let start = Instant::now();
        let closing = later(&world, |desk| desk.close_window(ANSWER));
        let done = world
            .act(press.clone(), &behind)
            .unwrap_or_else(|why| panic!("{press:?}: {why}"));
        assert!(done.at >= start + 3 * LOOK, "no picture from before shows it");
        closing.join().unwrap();
        let sent = world.sent.sent();
        assert!(sent.iter().any(|(event, _)| matches!(event, Input::Up { .. })));
        assert!(sent.iter().all(|(_, to)| *to == To::Process(own())), "{sent:?}");
        assert!(button.done().is_empty());
        world.act(text("hi"), &behind).unwrap();
        assert_eq!(world.sent.sent(), [(Input::Text("hi".into()), To::Process(NOTES))]);
    }
}

#[test]
fn a_press_that_an_answer_does_not_take_is_not_done() {
    let behind = everywhere(Mode::Background);
    let mut world = world();
    world.show_answer();
    let refused = world.run(Order::Act(click(INSIDE)), &behind).unwrap_err();
    assert!(refused.error.starts_with("off_target_window: "), "{refused:?}");
    assert_eq!(
        (refused.note.as_deref(), refused.at),
        (Some("Blocked by Freefall"), None)
    );
    world.act(Action::Move(INSIDE), &behind).unwrap();
    assert_eq!(
        world.act(Action::HoldMouse(Button::Left), &behind),
        Err("off_target_window")
    );
    let sent = world.sent.sent();
    assert!(sent.iter().all(|(_, to)| *to == To::Process(own())), "{sent:?}");
}

#[test]
fn an_answer_scrolls_and_stays() {
    let mut world = world();
    world.show_answer();
    let scroll = Action::Scroll {
        at: INSIDE,
        by: (0.0, 120.0),
        reach: None,
    };
    assert!(world.act(scroll, &everywhere(Mode::Background)).is_ok());
    let sent = world.sent.sent();
    assert!(!sent.is_empty() && sent.iter().all(|(_, to)| *to == To::Process(own())));
}

#[test]
fn a_stop_ends_the_wait_for_an_answer_to_go() {
    let mut world = world();
    world.show_answer();
    let brake = world.brake.clone();
    let stopping = later(&world, move |_| brake.pull());
    let done = world.act(click(INSIDE), &everywhere(Mode::Background));
    assert_eq!(done, Err("interrupted"));
    stopping.join().unwrap();
}

/// Its settings, and an answer while there is one app only: the agent aims at
/// what it sees there.
#[test]
fn what_no_picture_shows_of_freefall_is_in_nobodys_way() {
    let mut world = world();
    let button = button();
    world.show(std::slice::from_ref(&button));
    world.desk.open_window(8, own(), WINDOW);
    world.act(click(INSIDE), &everywhere(Mode::Background)).unwrap();
    assert_eq!(button.done().len(), 1);
    world.show_answer();
    world.act(click(INSIDE), &only_notes(Mode::Background)).unwrap();
    assert_eq!(button.done().len(), 2);
    assert!(world.sent.sent().is_empty());
}

#[test]
fn behind_the_others_no_shortcut_of_the_mac_is_sent() {
    let mut world = world();
    // The last one waits for the user's hand.
    for keys in [
        vec!["cmd", "space"],
        vec!["cmd", "shift", "q"],
        vec!["cmd", "shift", "4"],
    ] {
        assert_eq!(
            world.act(Action::Press(keys), &everywhere(Mode::Background)),
            Err("bad_command")
        );
    }
    assert!(world.sent.sent().is_empty());
}

#[test]
fn behind_the_others_text_goes_into_the_field_with_the_caret() {
    let mut world = world();
    let behind = everywhere(Mode::Background);
    let field = field();
    world.show(std::slice::from_ref(&field));
    assert!(world.act(click(INSIDE), &behind).is_ok());
    assert!(world.act(text("hi"), &behind).is_ok());
    let handle: Handle = field.clone();
    assert_eq!(handle.value().as_deref(), Some("hi"));
    assert!(world.act(Action::Press(vec!["cmd", "a"]), &behind).is_ok());
    assert!(world.act(text("bye"), &behind).is_ok());
    assert_eq!(handle.value().as_deref(), Some("bye"));
    assert!(world.sent.sent().is_empty());
    assert!(world.act(Action::Press(vec!["cmd", "a"]), &behind).is_ok());
    let _ = field.clone().holding("of the user");
    assert_eq!(
        world.act(text("!"), &behind),
        Err("stale_target"),
        "not what was selected"
    );
    assert!(world.act(Action::Press(vec!["cmd", "a"]), &behind).is_ok());
    assert!(world.act(Action::Press(vec!["tab"]), &behind).is_ok());
    let _ = field.clone().holding("of the user again");
    assert!(world.act(text("!"), &behind).is_ok(), "it was for the next line only");
    assert!(world.act(Action::Press(vec!["cmd", "a"]), &behind).is_ok());
    world.runner.let_go();
    let _ = field.holding("of the user, once more");
    assert!(world.act(text("!"), &behind).is_ok(), "a stop drops it too");
}

/// It says yes to what is set and shows only what runs in it, which changes all
/// the time. Freefall said that it had typed, and nothing was there.
#[test]
fn a_terminal_that_draws_by_itself_gets_the_keys() {
    let mut world = world();
    let screen = |second: usize| format!("⠋ Working {second}s\n❯ ");
    let field = FakeElement::new("AXTextArea").of(NOTES).holding(&screen(0));
    let field = field.placed(Rect::new(140.0, 140.0, 100.0, 20.0));
    let field = field.taking(&["AXFocused"]).deaf_to(&["AXValue"]);
    let (me, looks) = (Arc::downgrade(&field), AtomicUsize::new(1));
    let field = field.meanwhile(move || {
        let look = looks.fetch_add(1, Ordering::Relaxed);
        if let Some(field) = me.upgrade() {
            field.holding(&screen(look));
        }
    });
    world.show(std::slice::from_ref(&field));
    let keys = [(Input::Text("hi".into()), To::Process(NOTES))];
    world.act(text("hi"), &everywhere(Mode::Background)).unwrap();
    assert_eq!(world.sent.sent(), keys);
    let order = using(use_of(&field, Deed::Type("hi".into())));
    world.run(order, &only_notes(Mode::Background)).unwrap();
    assert_eq!(world.sent.sent(), keys, "also when the line names it");
}

/// The box of a message in a web page, and that page.
fn message(holds: &str) -> [Arc<FakeElement>; 2] {
    let area = Rect::new(140.0, 140.0, 100.0, 20.0);
    let words = FakeElement::new("AXStaticText").holding(holds);
    let message = FakeElement::new("AXTextArea").of(NOTES).holding(holds).placed(area);
    let message = message.writing().around(&[words]);
    let page = FakeElement::new("AXWebArea").of(NOTES).placed(area);
    [message.clone(), page.around(&[message])]
}

/// It would show a text that is set, and its page would not hear of it.
#[test]
fn a_rich_text_box_of_a_page_gets_the_keys() {
    let mut world = world();
    let keys = |text: &str| [(Input::Text(text.into()), To::Process(NOTES))];
    let [field, page] = message("Dear");
    world.show(std::slice::from_ref(&page));
    let named = || using(use_of(&field, Deed::Type("Ana".into())));
    let focus = Attribute::Element(field.clone());
    let app = FakeElement::new("AXApplication").of(NOTES).around(&[page]);
    world.desk.describe(NOTES, app.with("AXFocusedUIElement", focus));
    let notes = only_notes(Mode::Background);
    world.act(text("Ana"), &notes).unwrap();
    assert_eq!(world.sent.sent(), keys("Ana"));
    world.run(named(), &notes).unwrap();
    assert_eq!(world.sent.sent(), keys("Ana"));
    assert_eq!(field.done(), ["AXFocused = true"], "no text is set");
    // All of it is selected first, and the keys go over that.
    for order in [Order::Act(text("Ana")), named()] {
        world.act(Action::Press(vec!["cmd", "a"]), &notes).unwrap();
        world.run(order, &notes).unwrap();
        assert_eq!(world.sent.sent(), keys("Ana"));
    }
    let all = "AXSelectedTextRange = 4 from 0";
    assert_eq!(field.done(), ["AXFocused = true", all, all]);
}

/// They would go into whatever has the caret there.
#[test]
fn keys_for_a_field_go_to_no_other_window_of_its_app() {
    let mut world = world();
    let notes = only_notes(Mode::Background);
    let window = |title: &str| FakeElement::new("AXWindow").of(NOTES).titled(title);
    let (here, there) = (window("Here"), window("There"));
    let is_in = |window: &Arc<FakeElement>| Attribute::Element(window.clone());
    let wanted = FakeElement::new("AXTextArea").of(NOTES).taking(&["AXFocused"]);
    let wanted = wanted
        .placed(Rect::new(140.0, 140.0, 100.0, 20.0))
        .with("AXWindow", is_in(&here));
    let other = canvas().with("AXWindow", is_in(&there));
    world.show(&[wanted.clone(), other.clone()]);
    let named = || using(use_of(&wanted, Deed::Type("hi".into())));
    assert_eq!(code(world.run(named(), &notes)), Err("not_in_background"));
    world.act(click(INSIDE), &notes).unwrap();
    assert_eq!(world.act(text("hi"), &notes), Err("not_in_background"));
    assert!(world.sent.sent().is_empty());
    let _ = other.with("AXWindow", is_in(&here));
    world.run(named(), &notes).unwrap();
    assert_eq!(world.sent.sent(), [(Input::Text("hi".into()), To::Process(NOTES))]);
}

/// Whoever shows what was typed looks at it, and asks macOS about the app in
/// front.
#[test]
fn a_text_says_when_it_may_have_gone_into_a_password_field() {
    let password = |field: Arc<FakeElement>| field.with("AXSubrole", Attribute::Text("AXSecureTextField".into()));
    let deaf = |field: Arc<FakeElement>| field.taking(&[]);
    for (case, field, in_front, behind) in [
        ("a field", field(), false, false),
        ("a password", password(field()), true, true),
        ("one that takes only keys", password(deaf(field())), true, true),
        ("nobody knows", canvas(), false, true),
    ] {
        let mut world = world();
        world.show(std::slice::from_ref(&field));
        let mut types = |mode, order| world.run(order, &only_notes(mode)).unwrap().secret;
        let element = || using(use_of(&field, Deed::Type("hunter2".into())));
        let caret = || Order::Act(text("hunter2"));
        for mode in [Mode::DryRun, Mode::Drive, Mode::Background] {
            assert_eq!(types(mode, element()), in_front, "{case} {mode:?}");
        }
        assert_eq!(types(Mode::Background, caret()), in_front, "{case}");
        world.desk.bring_forward(CHAT);
        let mut types = |order| world.run(order, &only_notes(Mode::Background)).unwrap().secret;
        assert_eq!([types(element()), types(caret())], [behind; 2], "{case} behind");
    }
    let mut world = world();
    world.show(&[field()]);
    world.desk.bring_forward(CHAT);
    let notes = only_notes(Mode::Background);
    world.act(Action::Hold("shift"), &notes).unwrap();
    assert!(world.act(text("a"), &notes).unwrap().secret, "nobody looks then");
}

#[test]
fn a_field_of_one_app_takes_no_text_for_another() {
    let mut world = world();
    let behind = everywhere(Mode::Background);
    let field = field();
    world.show(std::slice::from_ref(&field));
    assert!(world.act(click(INSIDE), &behind).is_ok());
    world.desk.open_window(2, CHAT, Rect::new(0.0, 0.0, 90.0, 90.0));
    assert!(world.act(Action::Move(OUTSIDE), &behind).is_ok());
    world.sent.sent();
    assert!(world.act(text("hi"), &behind).is_ok());
    assert_eq!(world.sent.sent(), [(Input::Text("hi".into()), To::Process(CHAT))]);
    let field: Handle = field;
    assert_eq!(field.value().as_deref(), Some(""));
}

/// A page that draws itself. An app whose caret is there names no field that
/// has it.
fn canvas() -> Arc<FakeElement> {
    let canvas = FakeElement::new("AXGroup").of(NOTES);
    canvas.placed(Rect::new(300.0, 200.0, 150.0, 150.0))
}

#[test]
fn text_goes_into_the_field_clicked_last_until_the_caret_may_be_elsewhere() {
    let at = Point::new(400.0, 300.0);
    let press = |keys: &[Key]| Order::Act(Action::Press(keys.to_vec()));
    let button = button().placed(Rect::new(300.0, 100.0, 50.0, 50.0));
    let lines = [
        (Order::Act(Action::Move(at)), true),
        (
            Order::Act(Action::Scroll {
                at,
                by: (0.0, 120.0),
                reach: None,
            }),
            true,
        ),
        (Order::Act(text("Dear Ana")), true),
        (Order::Copy(PNG.into()), true),
        (Order::Act(click(at)), false),
        (Order::Act(Action::Drag { from: at, to: INSIDE }), false),
        (Order::Act(text("Ana\t")), false),
        (press(&["tab"]), false),
        (using(use_of(&button, Deed::Press)), false),
        (Order::Open("Notes".into()), false),
    ];
    for (case, (line, stays)) in lines.into_iter().enumerate() {
        let mut world = world();
        world.mac.knows("notes", Place::App("/Applications/Notes.app".into()));
        world.mac.opens_in(NOTES, "Notes");
        let field = field();
        world.show(&[field.clone(), canvas()]);
        let notes = only_notes(Mode::Background);
        assert!(world.act(click(INSIDE), &notes).is_ok());
        assert!(world.run(line, &notes).is_ok(), "case {case}");
        let types = |(input, _): &(Input, To)| matches!(input, Input::Text(_));
        assert!(
            !world.sent.sent().iter().any(types),
            "case {case}: it goes there itself"
        );
        assert!(world.act(text("hi"), &notes).is_ok());
        let field: Handle = field;
        assert_eq!(field.value().unwrap().ends_with("hi"), stays, "case {case}");
        let keys = [(Input::Text("hi".into()), To::Process(NOTES))];
        assert_eq!(world.sent.sent() == keys, !stays, "case {case}");
    }
}

#[test]
fn what_does_not_go_on_from_before_is_for_the_app_in_front() {
    let mut world = world();
    let behind = everywhere(Mode::Background);
    let field = field();
    world.show(&[field.clone(), canvas()]);
    assert!(world.act(click(INSIDE), &behind).is_ok());
    world.runner.let_go();
    assert!(world.act(text("Dear "), &behind).is_ok());
    world.runner.forget();
    assert!(world.act(text("Ana"), &behind).is_ok());
    let field: Handle = field;
    assert_eq!(field.value().as_deref(), Some("Dear "), "a rest forgets nothing");
    assert_eq!(world.sent.sent(), [(Input::Text("Ana".into()), To::Process(NOTES))]);
    world.desk.bring_forward(CHAT);
    world.runner.forget();
    assert!(world.act(Action::Press(vec!["cmd", "z"]), &behind).is_ok());
    assert_eq!(world.keys(), [("cmd", To::Process(CHAT)), ("z", To::Process(CHAT))]);
}

#[test]
fn return_and_escape_are_what_the_app_calls_them() {
    let mut world = world();
    let behind = everywhere(Mode::Background);
    let field = field().doing(&["AXConfirm"]);
    world.show(std::slice::from_ref(&field));
    assert!(world.act(Action::Press(vec!["return"]), &behind).is_ok());
    assert_eq!(field.done(), ["AXConfirm"]);
    assert!(world.keys().is_empty());
    assert!(world.act(Action::Press(vec!["escape"]), &behind).is_ok());
    assert_eq!(world.keys(), [("escape", To::Process(NOTES))]);
}

#[test]
fn keys_go_where_the_last_line_went() {
    let mut world = world();
    let behind = everywhere(Mode::Background);
    let tab = || Action::Press(vec!["tab"]);
    world.desk.bring_forward(CHAT);
    assert!(world.act(tab(), &behind).is_ok());
    assert_eq!(
        world.keys(),
        [("tab", To::Process(CHAT))],
        "at first in the one in front"
    );
    assert!(world.act(Action::Move(INSIDE), &behind).is_ok());
    world.sent.sent();
    assert!(world.act(tab(), &behind).is_ok());
    assert_eq!(world.keys(), [("tab", To::Process(NOTES))]);
    world.desk.quit(NOTES);
    assert!(world.act(tab(), &behind).is_ok());
    assert_eq!(world.keys(), [("tab", To::Process(CHAT))]);
    world.desk.quit(CHAT);
    assert_eq!(world.act(tab(), &behind), Err("no_target_app"));
}

#[test]
fn what_is_held_in_one_app_never_reaches_another() {
    let mut world = world();
    let behind = everywhere(Mode::Background);
    world.desk.open_window(2, CHAT, Rect::new(0.0, 0.0, 90.0, 90.0));
    assert!(world.act(Action::Move(INSIDE), &behind).is_ok());
    assert!(world.act(Action::Hold("shift"), &behind).is_ok());
    world.sent.sent();
    assert_eq!(world.act(click(OUTSIDE), &behind), Err("target_changed"));
    assert_eq!(world.sent.sent(), [(Input::KeyUp("shift"), To::Process(NOTES))]);
}

#[test]
fn an_element_is_used_by_asking_its_app() {
    let mut world = world();
    let (button, field) = (button(), field());
    world.show(&[button.clone(), field.clone()]);
    for mode in [Mode::Drive, Mode::Background] {
        let notes = only_notes(mode);
        assert!(world.run(using(use_of(&button, Deed::Press)), &notes).is_ok());
        assert!(
            world
                .run(using(use_of(&field, Deed::Type("hi".into()))), &notes)
                .is_ok()
        );
        assert!(world.run(using(use_of(&field, Deed::Press)), &notes).is_ok());
    }
    assert_eq!(button.done(), ["AXPress", "AXPress"]);
    let field: Handle = field;
    assert_eq!(field.value().as_deref(), Some("hihi"));
    assert!(world.sent.sent().is_empty());
}

/// The caret takes a moment to get there, and is in another field until
/// then.
#[test]
fn text_for_an_element_goes_into_no_other() {
    let mut world = world();
    let (wanted, other) = (field(), field());
    world.show(&[wanted.clone(), other.clone()]);
    let order = using(use_of(&wanted, Deed::Type("hi".into())));
    assert!(world.run(order, &only_notes(Mode::Background)).is_ok());
    let (wanted, other): (Handle, Handle) = (wanted, other);
    assert_eq!([wanted.value().unwrap(), other.value().unwrap()], ["hi", ""]);
}

/// The app lets nobody give it the focus. The click was a moment ago, and the
/// caret may still be where it was.
#[test]
fn text_for_a_field_that_had_to_be_clicked_goes_into_no_other() {
    for mode in [Mode::Drive, Mode::Background] {
        let mut world = world();
        let wanted = FakeElement::new("AXTextField").of(NOTES).holding("");
        let wanted = wanted.placed(Rect::new(140.0, 140.0, 100.0, 20.0)).taking(&["AXValue"]);
        let password = field().placed(Rect::new(140.0, 200.0, 100.0, 20.0));
        let password = password.with("AXSubrole", Attribute::Text("AXSecureTextField".into()));
        let mut keys = |shown: &[Arc<FakeElement>]| {
            world.show(shown);
            let order = using(use_of(&wanted, Deed::Type("hi".into())));
            assert!(world.run(order, &only_notes(mode)).is_ok());
            let sent = world.sent.sent();
            assert!(matches!(sent[0], (Input::Move(_), _)), "the click");
            sent.into_iter().find(|(input, _)| matches!(input, Input::Text(_)))
        };
        let there = keys(&[wanted.clone(), password.clone()]);
        assert_eq!(there, Some((Input::Text("hi".into()), To::Process(NOTES))), "{mode:?}");
        assert!(password.done().is_empty() && wanted.done().is_empty(), "{mode:?}");
        assert_eq!(keys(&[password, wanted.clone()]), None, "{mode:?}: it has the caret");
        assert_eq!(wanted.done(), ["AXValue = \"hi\""], "{mode:?}");
    }
}

#[test]
fn an_element_that_is_not_as_it_was_is_left_alone() {
    let mut world = world();
    let notes = only_notes(Mode::Background);
    let button = button();
    let order = using(use_of(&button, Deed::Press));
    let _ = button.clone().titled("Delete");
    assert_eq!(code(world.run(order, &notes)), Err("stale_target"));
    let _ = button.clone().with("AXEnabled", Attribute::Flag(false));
    assert_eq!(
        code(world.run(using(use_of(&button, Deed::Press)), &notes)),
        Err("element_disabled")
    );
    let other = button.clone().of(CHAT);
    assert_eq!(
        code(world.run(using(use_of(&other, Deed::Press)), &notes)),
        Err("off_target_element")
    );
    let order = using(use_of(&other, Deed::Press));
    assert_eq!(code(world.run(order, &everywhere(Mode::Drive))), Err("no_target_app"));
    assert!(button.done().is_empty() && world.sent.sent().is_empty());
}

#[test]
fn one_that_does_not_answer_is_clicked_in_its_middle() {
    let mut world = world();
    let notes = only_notes(Mode::Drive);
    let plain = FakeElement::new("AXGroup").of(NOTES);
    let plain = plain.placed(Rect::new(140.0, 140.0, 100.0, 20.0));
    let mut it = use_of(&plain, Deed::Press);
    assert!(world.run(using(it.clone()), &notes).is_ok());
    assert_eq!(
        world.sent.sent()[0],
        (Input::Move(Point::new(190.0, 150.0)), To::System)
    );
    it.seen = Rect::new(0.0, 0.0, 100.0, 100.0);
    assert_eq!(code(world.run(using(it.clone()), &notes)), Err("no_frame_mapping"));
    it.only_ax = true;
    assert_eq!(code(world.run(using(it), &notes)), Err("ax_focus_failed"));
    assert!(world.sent.sent().is_empty());
}

#[test]
fn a_field_that_takes_only_keys_gets_them_when_its_app_is_in_front() {
    let mut world = world();
    let notes = only_notes(Mode::Drive);
    let field = FakeElement::new("AXTextArea").of(NOTES).taking(&["AXFocused"]);
    let field = field.placed(Rect::new(140.0, 140.0, 100.0, 20.0));
    let it = use_of(&field, Deed::Type("hi".into()));
    assert!(world.run(using(it.clone()), &notes).is_ok());
    assert_eq!(world.sent.sent(), [(Input::Text("hi".into()), To::Process(NOTES))]);
    world.desk.bring_forward(CHAT);
    let desk = world.desk.clone();
    world.sent.after(3, move || desk.bring_forward(NOTES));
    assert!(world.run(using(it.clone()), &notes).is_ok());
    assert_eq!(world.sent.sent().len(), 4, "a click, and then the text");
    world.desk.bring_forward(CHAT);
    assert_eq!(code(world.run(using(it.clone()), &notes)), Err("off_target_element"));
    assert_eq!(world.sent.sent().len(), 3);
    let only_ax = true;
    assert_eq!(
        code(world.run(using(Use { only_ax, ..it.clone() }), &notes)),
        Err("ax_focus_failed")
    );
    assert!(world.sent.sent().is_empty());
    assert!(world.run(using(it), &only_notes(Mode::Background)).is_ok());
    assert_eq!(
        world.sent.sent(),
        [(Input::Text("hi".into()), To::Process(NOTES))],
        "it stays behind"
    );
}

#[test]
fn an_app_opens_as_the_mode_says() {
    let mut world = world();
    world.mac.knows("chat", Place::App("/Applications/Chat.app".into()));
    world
        .mac
        .knows("downloads", Place::Folder("/Users/me/Downloads".into()));
    assert!(world.open("Chat", &everywhere(Mode::DryRun)).is_ok());
    assert!(world.mac.opened().is_empty());
    assert_eq!(world.open("Chat", &everywhere(Mode::Drive)), Err("open_failed"));
    world.show_chat();
    world.mac.opens_in(CHAT, "Chat");
    assert_eq!(
        world.open("Chat", &everywhere(Mode::Drive)).unwrap().opened.as_deref(),
        Some("Chat")
    );
    assert_eq!(world.open("downloads", &everywhere(Mode::Drive)).unwrap().opened, None);
    assert!(world.open("Chat", &everywhere(Mode::Background)).is_ok());
    let front: Vec<bool> = world.mac.opened().into_iter().map(|(_, front)| front).collect();
    assert_eq!(front, [true, true, true, false]);
    assert_eq!(world.open("Nothing", &everywhere(Mode::Drive)), Err("open_not_found"));
    assert!(world.sent.sent().is_empty());
}

#[test]
fn what_opens_in_background_says_that_it_is_not_in_front() {
    for (mode, front, stays_behind) in [
        (Mode::Background, NOTES, true),
        (Mode::Background, CHAT, false),
        (Mode::Drive, CHAT, false),
        (Mode::DryRun, NOTES, false),
    ] {
        let mut world = world();
        world.show_chat();
        world.chat_opens();
        world.desk.bring_forward(front);
        let done = world.open("Chat", &everywhere(mode)).unwrap();
        assert_eq!(done.stayed_behind, stays_behind, "{mode:?}");
    }
}

#[test]
fn a_name_that_nobody_has_is_answered_with_those_that_are_like_it() {
    let mut world = world();
    for name in ["paint 2026", "easy \"paint\""] {
        world.mac.knows(name, Place::App("/Applications/Paint.app".into()));
    }
    for (scope, error) in [
        (
            everywhere(Mode::Drive),
            r#"open_not_found: but this computer has "easy \"paint\"", "paint 2026""#,
        ),
        // Who may use one app hears of no other.
        (only_notes(Mode::Drive), "open_not_found"),
    ] {
        let refused = world.run(Order::Open("Paint".into()), &scope).unwrap_err();
        assert_eq!(refused.error, error);
    }
    assert!(world.mac.opened().is_empty());
}

/// What happens on the desk a moment later. When it had.
fn later(world: &World, then: impl FnOnce(&FakeDesk) + Send + 'static) -> std::thread::JoinHandle<Instant> {
    let desk = world.desk.clone();
    std::thread::spawn(move || {
        std::thread::sleep(3 * LOOK);
        then(&desk);
        Instant::now()
    })
}

#[test]
fn an_app_has_opened_when_it_has_a_window_and_the_keys() {
    let shows = |desk: &FakeDesk| desk.open_window(CHATS, CHAT, WINDOW);
    let comes_forward = |desk: &FakeDesk| desk.bring_forward(CHAT);
    type Step = fn(&FakeDesk);
    let cases: [(Mode, Step, Step); 3] = [
        (Mode::Drive, comes_forward, shows),
        (Mode::Drive, shows, comes_forward),
        (Mode::Background, |_| {}, shows),
    ];
    for (mode, before, then) in cases {
        let mut world = world();
        world.chat_opens();
        before(&world.desk);
        let answered = Arc::new(OnceLock::new());
        let answers = answered.clone();
        world.mac.then(move || answers.set(Instant::now()).unwrap());
        let came = later(&world, then);
        let done = world.open("Chat", &everywhere(mode)).unwrap();
        assert!(world.desk.windows().iter().any(|window| window.id == CHATS));
        let is_in_front = world.desk.front().unwrap().pid == CHAT;
        assert_eq!(is_in_front, mode == Mode::Drive, "one behind the others stays there");
        assert!(
            done.at > *answered.get().unwrap(),
            "a picture from before does not show it"
        );
        assert!(done.at < came.join().unwrap(), "one from after does");
    }
}

#[test]
fn an_app_that_can_be_used_has_opened_at_once() {
    let mut world = world();
    world.chat_opens();
    world.show_chat();
    let start = Instant::now();
    for mode in [Mode::Drive, Mode::Background] {
        assert!(world.open("Chat", &everywhere(mode)).is_ok());
    }
    assert!(start.elapsed() < SHOWS_WITHIN);
}

#[test]
fn an_app_that_shows_no_window_is_not_waited_for_for_long() {
    let mut world = world();
    world.chat_opens();
    world.desk.bring_forward(CHAT);
    // Nobody sees or uses one of these.
    world.desk.open_window(8, CHAT, Rect::new(0.0, 0.0, 1.0, 1.0));
    world.desk.float_window(9, CHAT, WINDOW);
    let alpha = 0.0;
    let unseen = world.desk.windows().into_iter().find(|window| window.pid == NOTES);
    let unseen = unseen.map(|window| Window {
        id: 10,
        pid: CHAT,
        alpha,
        ..window
    });
    world.desk.show(unseen.unwrap());
    let start = Instant::now();
    let done = world.open("Chat", &everywhere(Mode::Drive)).unwrap();
    assert!(start.elapsed() >= SHOWS_WITHIN);
    assert_eq!(done.opened.as_deref(), Some("Chat"));
    assert!(done.at < start + SHOWS_WITHIN, "whatever came of it is newer");
}

/// The first window takes longer than another one. What starts without a place
/// in the Dock has none.
#[test]
fn an_app_that_starts_has_longer_to_show_one() {
    const NEW: i32 = 700;
    for in_dock in [true, false] {
        let mut world = world();
        let name = String::from("Player");
        let pid = NEW;
        world.mac.knows("player", Place::App("/Applications/Player.app".into()));
        world.mac.opens(Opened { pid, name, in_dock });
        let desk = world.desk.clone();
        world
            .mac
            .then(move || desk.open_app(NEW, "Player", "org.example.player"));
        let desk = world.desk.clone();
        let shows = std::thread::spawn(move || {
            std::thread::sleep(SHOWS_WITHIN + 10 * LOOK);
            desk.open_window(3, NEW, WINDOW);
        });
        assert!(world.open("Player", &everywhere(Mode::Drive)).is_ok());
        let has_a_window = world.desk.windows().iter().any(|window| window.pid == NEW);
        assert_eq!(has_a_window, in_dock);
        shows.join().unwrap();
    }
}

#[test]
fn an_app_that_ends_as_it_starts_is_not_waited_for() {
    let mut world = world();
    world.chat_opens();
    let ends = later(&world, |desk| desk.quit(CHAT));
    let start = Instant::now();
    assert!(world.open("Chat", &everywhere(Mode::Drive)).is_ok());
    assert!(start.elapsed() < SHOWS_WITHIN);
    ends.join().unwrap();
}

const SETTINGS: i32 = 800;

impl World {
    /// System Settings is in front, and has two pages.
    fn settings_open(&self) {
        for (name, title) in [("sound settings", "Sound"), ("bluetooth settings", "Bluetooth")] {
            self.mac.knows(name, Place::Page(page(title, title)));
        }
        self.mac.opens_in(SETTINGS, "System Settings");
        self.desk
            .open_app(SETTINGS, "System Settings", "com.apple.systempreferences");
        self.desk.open_window(11, SETTINGS, WINDOW);
        self.desk.bring_forward(SETTINGS);
    }
}

/// The settings at that page.
fn settings_at(desk: &FakeDesk, page: &str) {
    let window = FakeElement::new("AXWindow").titled(page);
    let app = FakeElement::new("AXApplication").of(SETTINGS);
    desk.describe(SETTINGS, app.with("AXWindows", Attribute::Elements(vec![window])));
}

#[test]
fn a_page_of_the_settings_has_opened_when_the_window_shows_it() {
    for mode in [Mode::Drive, Mode::Background] {
        let mut world = world();
        world.settings_open();
        settings_at(&world.desk, "Bluetooth");
        let start = Instant::now();
        let turns = later(&world, |desk| settings_at(desk, "Sound"));
        let done = world.open("Sound settings", &everywhere(mode)).unwrap();
        assert!(done.at > start && done.at < turns.join().unwrap());
        let is_drive = mode == Mode::Drive;
        assert_eq!(done.opened.as_deref(), is_drive.then_some("System Settings"));
        let opened = Opening::Place(Place::Page(page("Sound", "Sound")));
        assert_eq!(world.mac.opened(), [(opened, is_drive)]);
        // It is there already.
        let start = Instant::now();
        assert!(world.open("Sound settings", &everywhere(mode)).is_ok());
        assert!(start.elapsed() < SHOWS_WITHIN);
    }
}

#[test]
fn a_page_that_this_mac_does_not_show_is_not_found() {
    let mut world = world();
    world.settings_open();
    settings_at(&world.desk, "Bluetooth");
    let refused = world.run(Order::Open("Sound settings".into()), &everywhere(Mode::Drive));
    let refused = refused.unwrap_err();
    assert_eq!(refused.error, "open_not_found");
    assert!(refused.at.is_some(), "the settings came to the front");
    // After a stop nobody knows whether it would have come.
    let brake = world.brake.clone();
    let stopping = later(&world, move |_| brake.pull());
    assert!(world.open("Sound settings", &everywhere(Mode::Drive)).is_ok());
    stopping.join().unwrap();
}

/// Such as the page for the account, when it is called as the user.
#[test]
fn a_title_that_is_no_page_does_not_say_that_the_page_is_missing() {
    let mut world = world();
    world.settings_open();
    settings_at(&world.desk, "Ana");
    let start = Instant::now();
    assert!(world.open("Sound settings", &everywhere(Mode::Drive)).is_ok());
    assert!(start.elapsed() >= SHOWS_WITHIN, "it may still come");
}

#[test]
fn a_page_opens_in_the_settings_and_in_no_other_app() {
    let mut world = world();
    world.settings_open();
    settings_at(&world.desk, "Sound");
    assert_eq!(
        world.open("Sound settings", &only_notes(Mode::Drive)),
        Err("off_target_app")
    );
    let mut only_settings = only_notes(Mode::Drive);
    only_settings.app.as_mut().unwrap().name = "System Settings".into();
    assert!(world.open("Sound settings", &only_settings).is_ok());
}

/// While the Mac starts it, and while it has no window yet.
#[test]
fn a_stop_ends_the_wait_for_an_app() {
    for (is_silent, expected) in [(true, Err("interrupted")), (false, Ok(()))] {
        let mut world = world();
        world.chat_opens();
        if is_silent {
            world.mac.say_nothing();
        }
        let brake = world.brake.clone();
        let stopping = later(&world, move |_| brake.pull());
        let start = Instant::now();
        let done = world.run(Order::Open("Chat".into()), &everywhere(Mode::Drive));
        assert!(start.elapsed() < SHOWS_WITHIN);
        let since = done.as_ref().map_or_else(|refused| refused.at, |done| Some(done.at));
        assert!(since.is_some(), "it may well open");
        assert_eq!(code(done).map(drop), expected);
        stopping.join().unwrap();
    }
}

#[test]
fn the_next_keys_go_to_what_opened_behind_the_others() {
    let mut world = world();
    let behind = everywhere(Mode::Background);
    world
        .mac
        .knows("downloads", Place::Folder("/Users/me/Downloads".into()));
    world.show_chat();
    world.mac.opens_in(CHAT, "Chat");
    assert!(world.open("https://example.com", &behind).is_ok());
    world.mac.opens_in(700, "Finder");
    assert!(world.open("downloads", &behind).is_ok(), "nobody types into a folder");
    assert!(world.act(Action::Press(vec!["tab"]), &behind).is_ok());
    assert_eq!(world.keys(), [("tab", To::Process(CHAT))]);
}

#[test]
fn with_one_app_only_that_app_opens_and_links_in_it() {
    let mut world = world();
    let notes = only_notes(Mode::Drive);
    world.mac.opens_in(NOTES, "Notes");
    for (name, path) in [("chat", "/Applications/Chat.app"), ("notes", "/Applications/Notes.app")] {
        world.mac.knows(name, Place::App(path.into()));
    }
    world
        .mac
        .knows("downloads", Place::Folder("/Users/me/Downloads".into()));
    assert_eq!(world.open("Chat", &notes), Err("off_target_app"));
    assert_eq!(world.open("downloads", &notes), Err("off_target_app"));
    assert_eq!(
        world.open("https://example.com", &notes),
        Err("off_target_app"),
        "it is no browser"
    );
    world.mac.browses_with("/Applications/Notes.app");
    assert_eq!(world.open("mailto:a@example.com", &notes), Err("off_target_app"));
    assert!(world.mac.opened().is_empty());
    assert!(world.open("Notes", &notes).is_ok());
    assert!(world.open("https://example.com", &notes).is_ok());
    let (url, with) = ("https://example.com".into(), Some("/Applications/Notes.app".into()));
    assert_eq!(world.mac.opened()[1].0, Opening::Link { url, with });
}

#[test]
fn a_link_to_anything_but_a_page_or_a_draft_never_opens() {
    let mut world = world();
    for mode in [Mode::Drive, Mode::Background, Mode::DryRun] {
        for link in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ssh://user@example.org",
            "shortcuts://run",
        ] {
            assert_eq!(
                world.open(link, &everywhere(mode)),
                Err("open_scheme_refused"),
                "{link}"
            );
        }
        for link in [
            "https://user@example.com",
            "mailto:a@example.com?attach=b",
            "https://example.com/%00",
        ] {
            assert_eq!(world.open(link, &everywhere(mode)), Err("open_invalid_url"), "{link}");
        }
    }
    assert!(world.mac.opened().is_empty());
}

#[test]
fn a_picture_goes_to_the_clipboard() {
    let mut world = world();
    let drive = everywhere(Mode::Drive);
    assert!(world.run(Order::Copy(PNG.into()), &drive).is_ok());
    assert_eq!(world.mac.copied(), [PNG]);
    let mut huge = PNG.to_vec();
    huge.resize(LARGEST_PICTURE + 1, 0);
    for bytes in [vec![], b"GIF89a".to_vec(), huge] {
        assert_eq!(code(world.run(Order::Copy(bytes), &drive)), Err("bad_command"));
    }
    assert!(world.mac.copied().is_empty());
}
