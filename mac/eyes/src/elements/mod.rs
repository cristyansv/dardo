//! What accessibility lists in a picture: a numbered table of an app for the
//! agent to act on, a search, and what has the keys. The apps are asked and may
//! hang: call these from a thread that can wait.

mod context;
mod icons;
mod on_top;
mod open;
mod takes_text;
mod under;
mod walk;

use std::thread;
use std::time::Duration;

use freefall_protocol::brain::{AxElement, AxFocus};
use freefall_system::{App, Desk, Facts, Handle, Mapping, Rect};

use self::context::{NAME, cut, dialog_text, is_dialog, name, own_name};
use self::icons::icons;
use self::on_top::on_top;
use self::takes_text::takes_text;
pub use self::under::under;
use self::walk::{reported_role, walk, walk_through};
use crate::budget::{Budget, after};
use crate::secrets::{Scope, fields_of};

/// The brain takes no longer one.
const LONGEST_BUNDLE: usize = 255;
const ROWS: usize = 150;
/// A search has no numbers, so it can be longer.
const FOUND: usize = 300;
/// Elements looked at, and for how long: a table that comes later is one of
/// another picture.
const ELEMENTS: usize = 4000;
const TIME: Duration = Duration::from_secs(2);
/// The brain waits for a search as long as for a table, and looks at nothing
/// when it comes too late.
const SEARCH: Duration = Duration::from_secs(1);
/// How far up from the element with the keys its name and its dialog are.
const PARENTS: usize = 12;

pub struct Table {
    /// What opened over the app first, and what can be used before what can
    /// only be read.
    pub rows: Vec<Row>,
    /// There is more than fits.
    pub cut: bool,
}

pub struct Row {
    pub info: AxElement,
    pub element: Handle,
    /// To see, before acting on it, that it is still the same.
    pub facts: Facts,
}

/// The bundle id of an app. `None`: it has none, or one that no app would have.
pub fn bundle_of(desk: &dyn Desk, app: i32) -> Option<String> {
    let is_it = |other: &App| other.pid == app;
    let found = desk
        .front()
        .filter(is_it)
        .or_else(|| desk.apps().into_iter().find(is_it));
    found?.bundle.filter(|bundle| bundle.chars().count() <= LONGEST_BUNDLE)
}

/// At most 150 elements of an app, numbered from 1.
pub fn table(desk: &dyn Desk, app: i32, picture: Mapping) -> Table {
    let is_late = after(TIME);
    let budget = Budget::new(ELEMENTS, &is_late);
    // Three times as many, so that the best of them can go first.
    let (mut rows, cut) = walk(&desk.elements(app), picture, 3 * ROWS, budget);
    // What Return does in a field depends on the app.
    let bundle = bundle_of(desk, app);
    for row in rows.iter_mut().filter(|row| row.facts.takes_text()) {
        row.info.app = bundle.clone();
    }
    Table {
        cut: cut || rows.len() > ROWS,
        rows: numbered(rows, ROWS),
    }
}

/// Not numbered: at most 300 elements of an app. With the whole screen in view
/// what is open over that app comes first, whoever it belongs to, and the icons
/// of the menu bar last.
pub fn search(desk: &dyn Desk, scope: Scope, picture: Mapping) -> Vec<AxElement> {
    let is_late = after(SEARCH);
    let budget = || Budget::new(ELEMENTS, &is_late);
    let infos = |(rows, _): (Vec<Row>, bool)| rows.into_iter().map(|row| row.info).collect::<Vec<_>>();
    let of_app = |app| infos(walk(&desk.elements(app), picture, FOUND, budget()));
    let front = match scope {
        Scope::App(app) => return of_app(app),
        Scope::Screen { front } => front,
    };
    let own = std::process::id() as i32;
    let windows = desk.windows();
    // The others answer while the app in front does.
    thread::scope(|threads| {
        let over = threads.spawn(|| {
            let but: Vec<_> = front.into_iter().chain([own]).collect();
            let open = on_top(desk, &windows, &but, picture);
            infos(walk_through(open, vec![], picture, FOUND, budget()))
        });
        let icons = threads.spawn(|| icons(desk, &windows, own, picture));
        let app = front.filter(|front| *front != own).map(of_app);
        let [over, icons] = [over, icons].map(|asked| asked.join().unwrap_or_default());
        [over, app.unwrap_or_default(), icons].concat()
    })
}

/// What Return or Space would press, the dialog around it, and whether a text
/// goes into it. Never what is written in it.
pub fn focus(app: &Handle) -> Option<AxFocus> {
    let mut outwards = app.focused()?.outwards();
    let (focused, facts) = outwards.next()?;
    let around = outwards.take(PARENTS);
    let around: Vec<_> = around.take_while(|(_, facts)| facts.role != "AXApplication").collect();
    let mut title = name(&facts).to_string();
    let mut context = String::new();
    for (element, facts) in &around {
        if title.is_empty() && facts.role != "AXWindow" {
            title = cut(own_name(facts), NAME).to_string();
        }
        if context.is_empty() && is_dialog(facts) {
            context = dialog_text(element, facts);
        }
    }
    Some(AxFocus {
        role: reported_role(&facts).to_string(),
        title,
        context: (!context.is_empty()).then_some(context),
        takes_text: takes_text(&focused, &facts, &around),
        after_cmd: None,
    })
}

/// Where the password fields of an app are: nothing is drawn over them.
pub fn secure_fields(app: &Handle) -> Vec<Rect> {
    fields_of(app, &after(TIME))
}

fn numbered(mut rows: Vec<Row>, most: usize) -> Vec<Row> {
    let use_of = |row: &Row| {
        let facts = &row.facts;
        let is_usable = facts.takes_text() || facts.is_control() || matches!(facts.role.as_str(), "AXCell" | "AXRow");
        match (is_usable, facts.enabled) {
            (true, true) => 0,
            (true, false) => 1,
            (false, _) => 2,
        }
    };
    // Things on one line are rarely at the very same height.
    rows.sort_by_key(|row| (row.info.layer.is_none(), use_of(row), row.info.y / 8, row.info.x));
    rows.truncate(most);
    for (n, row) in (1..).zip(&mut rows) {
        row.info.n = Some(n);
        row.info.enabled = (!row.facts.enabled).then_some(false);
    }
    rows
}

#[cfg(test)]
mod tests {
    use std::slice;
    use std::sync::Arc;

    use freefall_system::testing::{FakeDesk, FakeElement};
    use freefall_system::{Attribute, Display, Window};

    use super::*;

    const EDITOR: i32 = 10;
    const CENTER: i32 = 20;
    const CHAT: i32 = 21;

    /// 1440 x 900 points in 720 x 450 pixels, starting at (100, 50).
    const DISPLAY: Display = Display {
        id: 1,
        area: Rect::new(100.0, 50.0, 1440.0, 900.0),
        scale: 1.0,
    };

    fn picture() -> Mapping {
        DISPLAY.picture_of(DISPLAY.area, 720)
    }

    /// 60 x 20 points, at a place in the picture's pixels.
    fn at(element: Arc<FakeElement>, x: f64, y: f64) -> Arc<FakeElement> {
        element.placed(Rect::new(100.0 + 2.0 * x, 50.0 + 2.0 * y, 60.0, 20.0))
    }

    fn button(title: &str, x: f64, y: f64) -> Arc<FakeElement> {
        at(FakeElement::new("AXButton").titled(title), x, y)
    }

    fn text(says: &str, y: f64) -> Arc<FakeElement> {
        at(FakeElement::new("AXStaticText").holding(says), 10.0, y)
    }

    fn with(element: Arc<FakeElement>, name: &str, value: &str) -> Arc<FakeElement> {
        element.with(name, Attribute::Text(value.into()))
    }

    /// Something that opened over the app.
    fn opened(role: &str, children: &[Arc<FakeElement>]) -> Arc<FakeElement> {
        at(FakeElement::new(role), 0.0, 0.0).around(children)
    }

    fn window(children: &[Arc<FakeElement>]) -> Arc<FakeElement> {
        at(FakeElement::new("AXWindow").titled("Inbox"), 0.0, 0.0).around(children)
    }

    fn app(windows: &[Arc<FakeElement>]) -> Arc<FakeElement> {
        let listed = windows.iter().map(|window| window.clone() as Handle).collect();
        let app = FakeElement::new("AXApplication").around(windows);
        app.with("AXWindows", Attribute::Elements(listed))
    }

    fn names(table: &Table) -> Vec<String> {
        let name = |row: &Row| row.info.title.clone().or(row.info.value.clone()).unwrap_or_default();
        table.rows.iter().map(name).collect()
    }

    /// All of an editor's.
    fn read(app: &Arc<FakeElement>) -> Table {
        let desk = FakeDesk::new();
        desk.open_app(EDITOR, "Editor", "org.example.editor");
        desk.describe(EDITOR, app.clone());
        table(&desk, EDITOR, picture())
    }

    #[test]
    fn an_app_goes_by_a_bundle_that_the_brain_takes() {
        let desk = FakeDesk::new();
        desk.open_app(CHAT, "Chat", &"x".repeat(LONGEST_BUNDLE + 1));
        desk.open_app(CENTER, "Center", &"x".repeat(LONGEST_BUNDLE));
        desk.open_app(EDITOR, "Editor", "org.example.editor");
        assert_eq!(
            bundle_of(&desk, EDITOR).as_deref(),
            Some("org.example.editor"),
            "in front"
        );
        assert!(bundle_of(&desk, CENTER).is_some(), "behind it");
        assert_eq!(bundle_of(&desk, CHAT), None);
        assert_eq!(bundle_of(&desk, 99), None, "nobody");
    }

    /// A search in this app alone.
    fn find_in(app: Arc<FakeElement>) -> Vec<AxElement> {
        let desk = FakeDesk::new();
        desk.describe(EDITOR, app);
        search(&desk, Scope::App(EDITOR), picture())
    }

    #[test]
    fn what_can_be_used_comes_first_in_reading_order() {
        let off = button("disabled", 0.0, 0.0).with("AXEnabled", Attribute::Flag(false));
        let field = at(FakeElement::new("AXTextField").titled("field"), 0.0, 40.0);
        let (right, left) = (button("right", 50.0, 97.0), button("left", 10.0, 100.0));
        let cell = |role, y| at(FakeElement::new(role).titled(role), 0.0, y);
        let cells = [cell("AXRow", 200.0), cell("AXCell", 210.0), cell("AXImage", 0.0)];
        let list = FakeElement::new("AXTable").around(&cells);
        let table = read(&app(&[window(&[text("text", 0.0), right, left, off, field, list])]));
        let expected = [
            "field", "left", "right", "AXRow", "AXCell", "disabled", "AXImage", "text",
        ];
        assert_eq!(names(&table), expected);
        let numbers: Vec<_> = table.rows.iter().map(|row| row.info.n.unwrap()).collect();
        assert_eq!(numbers, [1, 2, 3, 4, 5, 6, 7, 8]);
        let disabled: Vec<_> = table.rows.iter().map(|row| row.info.enabled == Some(false)).collect();
        assert_eq!(disabled, [false, false, false, false, false, true, false, false]);
        assert!(!table.cut);
    }

    #[test]
    fn a_row_says_where_it_is_in_the_picture_and_what_it_is() {
        let field = at(FakeElement::new("AXTextField"), 40.0, 30.0).holding("milk");
        let field = with(field, "AXPlaceholderValue", "What to buy");
        let field = with(with(field, "AXIdentifier", "new"), "AXHelp", "Press Return to add it");
        let field = with(field, "AXDescription", "New item");
        let table = read(&app(&[window(slice::from_ref(&field))]));
        let [row] = &table.rows[..] else { panic!("one row") };
        let some = |text: &str| Some(text.to_string());
        let expected = AxElement {
            n: Some(1),
            role: "AXTextField".into(),
            label: some("New item"),
            placeholder: some("What to buy"),
            id: some("new"),
            value: some("milk"),
            help: some("Press Return to add it"),
            app: some("org.example.editor"),
            x: 40,
            y: 30,
            w: 30,
            h: 10,
            ..AxElement::default()
        };
        assert_eq!(row.info, expected);
        assert!(row.element.is(&*field));
        assert_eq!(row.element.facts().unwrap(), row.facts);
    }

    #[test]
    fn long_texts_are_cut() {
        let long = "é".repeat(500);
        let field = with(button("Send", 0.0, 0.0).holding(&long), "AXHelp", &long);
        let info = read(&app(&[window(&[field])])).rows.remove(0).info;
        assert_eq!(info.value.unwrap().chars().count(), 120);
        assert_eq!(info.help.unwrap().chars().count(), 120);
    }

    #[test]
    fn only_what_starts_in_the_picture_is_listed_and_cut_off_where_it_ends() {
        let placed = |title: &str, area| FakeElement::new("AXButton").titled(title).placed(area);
        let table = read(&app(&[window(&[
            placed("wide", Rect::new(1500.0, 900.0, 500.0, 500.0)),
            placed("left of it", Rect::new(90.0, 100.0, 60.0, 20.0)),
            placed("below", Rect::new(200.0, 951.0, 60.0, 20.0)),
            placed("thin", Rect::new(200.0, 100.0, 60.0, 1.0)),
            placed("tiny", Rect::new(200.0, 100.0, 1.2, 1.2)),
            placed("nowhere", Rect::new(f64::NAN, 100.0, 60.0, 20.0)),
            FakeElement::new("AXButton").titled("without a place"),
        ])]));
        let places: Vec<_> = table.rows.iter().map(|row| &row.info).collect();
        assert_eq!(names(&table), ["tiny", "wide"]);
        let [tiny, wide] = places[..] else { panic!("two rows") };
        assert_eq!([wide.x, wide.y, wide.w, wide.h], [700, 425, 19, 24]);
        assert_eq!([tiny.x, tiny.y, tiny.w, tiny.h], [50, 25, 1, 1]);
    }

    #[test]
    fn a_password_field_is_not_listed_nor_what_is_in_it() {
        let letters = text("hunter2", 10.0);
        let password = at(FakeElement::new("AXTextField").holding("hunter2"), 0.0, 0.0);
        let password = with(password, "AXSubrole", "AXSecureTextField").around(slice::from_ref(&letters));
        let table = read(&app(&[window(&[password.clone(), button("Sign in", 0.0, 40.0)])]));
        assert_eq!(names(&table), ["Sign in"]);
        assert_eq!(
            (password.reads(), letters.reads()),
            (2, 0),
            "what it is, and never its value"
        );
    }

    #[test]
    fn a_search_field_is_told_by_its_subrole_and_never_by_its_label() {
        for (role, subrole, told) in [
            ("AXTextField", "AXSearchField", "AXSearchField"),
            ("AXTextField", "", "AXTextField"),
            ("AXTextArea", "AXSearchField", "AXTextArea"),
            ("AXButton", "AXSearchField", "AXButton"),
        ] {
            let field = with(at(FakeElement::new(role), 0.0, 0.0), "AXSubrole", subrole);
            let app = app(&[window(&[with(field, "AXDescription", "Search")])]);
            assert_eq!(read(&app).rows[0].info.role, told);
        }
    }

    #[test]
    fn a_control_without_a_name_goes_by_what_is_around_it() {
        let nameless = |x| at(FakeElement::new("AXButton"), x, 0.0);
        let group =
            |title: &str, children: &[Arc<FakeElement>]| FakeElement::new("AXGroup").titled(title).around(children);
        let inner = group("Message actions", &[group("", &[nameless(20.0)])]);
        let helped = with(nameless(30.0), "AXHelp", "Delete");
        let bar = group("Toolbar", &[nameless(10.0), inner, helped, button("Send", 40.0, 0.0)]);
        let photos = group("Photos", &[at(FakeElement::new("AXImage"), 50.0, 0.0)]);
        let table = read(&app(&[window(&[nameless(0.0), bar, photos])]));
        let told: Vec<_> = table
            .rows
            .iter()
            .map(|row| (row.info.x, row.info.ancestor.as_deref(), row.info.help.as_deref()))
            .collect();
        let expected = [
            (10, Some("Toolbar"), None),
            (20, Some("Message actions"), None),
            (30, None, Some("Delete")),
            (40, None, None),
        ];
        assert_eq!(told, expected, "never by the title of the window");
    }

    #[test]
    fn what_is_in_a_text_field_is_part_of_it() {
        let field = at(FakeElement::new("AXTextArea").titled("note"), 0.0, 0.0);
        let table = read(&app(&[window(&[field.around(&[text("milk", 0.0)])])]));
        assert_eq!(names(&table), ["note"]);
    }

    #[test]
    fn an_open_popover_is_listed_before_the_window_behind_it() {
        let passcode = with(
            at(FakeElement::new("AXTextField"), 0.0, 170.0),
            "AXSubrole",
            "AXSecureTextField",
        );
        let popover = opened(
            "AXPopover",
            &[
                text("More actions", 140.0),
                button("Archive", 10.0, 150.0),
                button("Keep", 10.0, 165.0),
                passcode,
            ],
        );
        let toolbar = FakeElement::new("AXGroup").around(&[button("Archive", 10.0, 50.0), button("Send", 20.0, 50.0)]);
        let table = read(&app(&[window(&[toolbar, popover])]));
        assert_eq!(names(&table), ["Archive", "Keep", "More actions", "Archive", "Send"]);
        let layers: Vec<_> = table.rows.iter().map(|row| row.info.layer.as_deref()).collect();
        assert_eq!(layers, [Some("popover"), Some("popover"), Some("popover"), None, None]);
    }

    #[test]
    fn what_opened_is_found_wherever_it_hangs() {
        let item = |title: &str| at(FakeElement::new("AXMenuItem").titled(title), 0.0, 90.0);
        let menu = |title: &str| opened("AXMenu", &[item(title)]);
        let on_the_app = menu("Paste");
        let selected = |on, title: &str| {
            let bar_item = FakeElement::new("AXMenuBarItem").with("AXSelected", Attribute::Flag(on));
            bar_item.around(&[menu(title)])
        };
        let bar = FakeElement::new("AXMenuBar").around(&[selected(false, "Not open"), selected(true, "Save as")]);
        let sheet = opened("AXSheet", &[button("Erase", 0.0, 90.0)]);
        // Deep in a page, as those of web apps are.
        let entry = item("Rename");
        let deep = opened("AXMenu", &[FakeElement::new("AXGroup").around(slice::from_ref(&entry))]);
        let deep = FakeElement::new("AXGroup").around(&[FakeElement::new("AXGroup").around(&[deep])]);
        let nowhere = Rect::new(100.0, 50.0, 0.0, 0.0);
        let closed = FakeElement::new("AXMenu").placed(nowhere).around(&[item("Closed")]);
        let window = window(&[button("Send", 0.0, 0.0), sheet, deep]);
        let app = app(slice::from_ref(&window)).around(&[window, on_the_app, closed]);
        let app = app
            .with("AXMenuBar", Attribute::Element(bar))
            .with("AXFocusedUIElement", Attribute::Element(entry));
        let table = read(&app);
        let mut open = names(&table);
        assert_eq!(open.pop().as_deref(), Some("Send"));
        open.sort();
        assert_eq!(open, ["Erase", "Paste", "Rename", "Save as"], "each once");
    }

    #[test]
    fn everything_in_a_dialog_says_what_the_dialog_asks() {
        let dialog = |children: &[Arc<FakeElement>]| {
            with(window(children), "AXSubrole", "AXDialog").titled("Delete “Report 12”?")
        };
        let popover = opened("AXPopover", &[button("Sure", 0.0, 60.0)]);
        let window = window(&[button("Send", 0.0, 0.0)]);
        let warning = text("This cannot\nbe undone.", 10.0);
        let buttons = FakeElement::new("AXGroup").titled("Buttons");
        let buttons = buttons.around(&[button("OK", 0.0, 50.0)]);
        let table = read(&app(&[dialog(&[warning, buttons, popover]), window]));
        assert_eq!(names(&table).len(), 4, "each once");
        let question = |title: &str| {
            let row = table.rows.iter().find(|row| row.info.title.as_deref() == Some(title));
            row.unwrap().info.dialog.clone()
        };
        let asked = "Delete “Report 12”? This cannot be undone.".to_string();
        assert_eq!(question("OK"), Some(asked.clone()));
        assert_eq!(question("Sure"), Some(asked), "also what opened over it");
        assert_eq!(question("Send"), None);
    }

    #[test]
    fn a_full_table_keeps_what_opened_and_says_that_there_is_more() {
        let rows: Vec<_> = (0..200)
            .map(|n| button(&format!("row {n}"), 0.0, f64::from(n)))
            .collect();
        let disabled = button("Paste", 0.0, 400.0).with("AXEnabled", Attribute::Flag(false));
        let menu = opened("AXMenu", &[button("Rename", 0.0, 430.0), disabled]);
        let mut children = vec![FakeElement::new("AXGroup").around(&rows)];
        children.push(menu);
        let app = app(&[window(&children)]);
        let table = read(&app);
        assert_eq!((table.rows.len(), table.cut), (ROWS, true));
        assert_eq!(names(&table)[..3], ["Rename", "Paste", "row 0"]);

        let found = find_in(app);
        assert_eq!(found.len(), 202);
        assert!(found.iter().all(|info| info.n.is_none() && info.enabled.is_none()));
        assert_eq!(found[0].title.as_deref(), Some("Rename"));
    }

    #[test]
    fn what_has_the_keys_is_found_first_however_deep_it_is() {
        let rows: Vec<_> = (0..400).map(|n| button(&format!("row {n}"), 0.0, 0.0)).collect();
        let field = button("Rename", 0.0, 0.0);
        let group = |inner| FakeElement::new("AXGroup").around(&[inner]);
        let menu = group(opened("AXMenu", &[group(group(field.clone()))]));
        let window = window(&[FakeElement::new("AXGroup").around(&rows), group(menu)]);
        let app = app(&[window]).with("AXFocusedUIElement", Attribute::Element(field));
        assert_eq!(find_in(app)[0].title.as_deref(), Some("Rename"));
    }

    #[test]
    fn a_walk_ends_when_its_budget_does() {
        let app: Handle = app(&[window(&[button("one", 0.0, 0.0), button("two", 0.0, 0.0)])]);
        let of = |elements| {
            let (rows, cut) = walk(&app, picture(), 9, Budget::new(elements, &|| false));
            (rows.len(), cut)
        };
        assert_eq!([of(2), of(3)], [(1, true), (2, false)]);
    }

    #[test]
    fn a_huge_app_is_looked_at_from_the_front_and_not_to_its_end() {
        let window = |name: &str| {
            let rows: Vec<_> = (0..400).map(|n| button(&format!("{name} {n}"), 0.0, 0.0)).collect();
            window(&[FakeElement::new("AXGroup").around(&rows)])
        };
        let app = app(&[window("front"), window("behind")]);
        let found = find_in(app.clone());
        assert_eq!(found.len(), FOUND);
        assert!(
            found
                .iter()
                .all(|info| info.title.as_deref().unwrap().starts_with("front"))
        );
        assert!(read(&app).cut);
    }

    #[test]
    fn of_a_long_list_only_the_rows_that_show_are_looked_at() {
        let rows: Vec<_> = (0..400)
            .map(|n| FakeElement::new("AXRow").around(&[text(&format!("note {n}"), f64::from(n))]))
            .collect();
        let shown = rows[100..103].iter().map(|row| row.clone() as Handle).collect();
        let header = FakeElement::new("AXGroup").around(&[button("Sort by name", 0.0, 90.0)]);
        let list = |rows| {
            let list = FakeElement::new("AXTable").around(rows);
            list.with("AXHeader", Attribute::Element(header.clone()))
        };
        let table = read(&app(&[window(&[
            list(&rows).with("AXVisibleRows", Attribute::Elements(shown))
        ])]));
        assert_eq!(names(&table), ["Sort by name", "note 100", "note 101", "note 102"]);
        assert_eq!(rows.iter().filter(|row| row.reads() > 0).count(), 3);
        let table = read(&app(&[window(&[list(&rows[..2])])]));
        assert_eq!(
            names(&table),
            ["note 0", "note 1"],
            "a list that does not say what shows"
        );
    }

    /// The editor is in front, with a button in a window that fills the screen.
    fn desk() -> FakeDesk {
        let desk = FakeDesk::new();
        desk.have_displays(&[DISPLAY]);
        desk.open_app(CENTER, "Control Center", "com.apple.controlcenter");
        desk.open_app(CHAT, "Chat", "org.example.chat");
        desk.open_app(EDITOR, "Editor", "org.example.editor");
        desk.open_window(1, CHAT, DISPLAY.area);
        desk.open_window(2, EDITOR, DISPLAY.area);
        desk.describe(CHAT, app(&[window(&[button("Send", 5.0, 100.0)])]).of(CHAT));
        desk.describe(EDITOR, app(&[window(&[button("Save", 5.0, 100.0)])]).of(EDITOR));
        desk
    }

    /// Its middle is at (400, 250), and a part of it goes beyond the screen.
    const PANEL: Rect = Rect::new(200.0, 100.0, 400.0, 300.0);

    fn on_screen(desk: &FakeDesk) -> Vec<AxElement> {
        search(desk, Scope::Screen { front: Some(EDITOR) }, picture())
    }

    /// Their names and layers.
    fn told(found: &[AxElement]) -> Vec<(&str, &str)> {
        let told = found.iter().map(|info| {
            let name = info.title.as_deref().or(info.value.as_deref());
            (name.unwrap_or_default(), info.layer.as_deref().unwrap_or_default())
        });
        told.collect()
    }

    #[test]
    fn what_is_open_over_the_app_comes_first_and_the_icons_last() {
        let desk = desk();
        let icon = at(FakeElement::new("AXMenuBarItem").titled("Clock"), 680.0, 0.0);
        let bar = FakeElement::new("AXMenuBar").of(CENTER).around(&[icon]);
        desk.show_menu_bar(3, Rect::new(100.0, 50.0, 1440.0, 24.0));
        desk.show(Window {
            id: 5,
            pid: CENTER,
            owner: "Control Center".into(),
            layer: 25,
            area: Rect::new(1460.0, 50.0, 60.0, 24.0),
            alpha: 1.0,
        });
        let center = FakeElement::new("AXApplication")
            .of(CENTER)
            .with("AXExtrasMenuBar", Attribute::Element(bar));
        desk.describe(CENTER, center.clone());
        assert_eq!(told(&on_screen(&desk)), [("Save", ""), ("Clock", "")]);

        let wifi = at(FakeElement::new("AXCheckBox").titled("Wi-Fi"), 60.0, 40.0);
        let panel = FakeElement::new("AXWindow")
            .placed(PANEL)
            .around(&[text("On", 45.0), wifi]);
        let panel = with(panel, "AXSubrole", "AXSystemDialog");
        desk.describe(CENTER, center.with("AXWindows", Attribute::Elements(vec![panel])));
        desk.float_window(4, CENTER, PANEL);
        let found = on_screen(&desk);
        let expected = [("On", "popover"), ("Wi-Fi", "popover"), ("Save", ""), ("Clock", "")];
        assert_eq!(told(&found), expected);
        assert!(found.iter().all(|info| info.dialog.is_none()), "it asks nothing");
        let of_app = search(&desk, Scope::App(EDITOR), picture());
        assert_eq!(told(&of_app), [("Save", "")], "the only app that matters");
    }

    #[test]
    fn the_menu_of_an_icon_is_found_where_it_shows() {
        let item = |title: &str, y: f64| {
            FakeElement::new("AXMenuItem")
                .titled(title)
                .placed(Rect::new(200.0, y, 400.0, 100.0))
        };
        let submenu = |area| {
            FakeElement::new("AXMenu")
                .placed(area)
                .around(&[button("New", 0.0, 0.0)])
        };
        let closed = submenu(Rect::new(0.0, 900.0, 0.0, 0.0));
        let menu = FakeElement::new("AXMenu").placed(PANEL);
        let menu = menu.around(&[
            item("Chats", 100.0).around(slice::from_ref(&closed)),
            item("Mute", 200.0),
            item("Quit Chat", 300.0),
        ]);
        // No list of the app has it.
        let icon = FakeElement::new("AXMenuBarItem").around(&[menu]);
        let desk = desk();
        let chat = FakeElement::new("AXApplication").of(CHAT).around(&[icon]);
        desk.describe(CHAT, chat);
        desk.float_window(3, CHAT, PANEL);
        let expected = [("Chats", "menu"), ("Mute", "menu"), ("Quit Chat", "menu"), ("Save", "")];
        assert_eq!(told(&on_screen(&desk)), expected);
        assert_eq!(closed.reads(), 1, "what it could open is not looked at");
    }

    #[test]
    fn only_the_windows_on_top_are_asked_about() {
        let desk = desk();
        // Of one app: a widget far behind, and an empty window over everything.
        let widget = with(at(FakeElement::new("AXWindow"), 0.0, 0.0), "AXTitle", "Weather");
        let widget = widget.around(&[text("24 degrees", 5.0)]);
        desk.describe(CENTER, app(&[widget]).of(CENTER));
        desk.show(Window {
            id: 3,
            pid: CENTER,
            owner: "Notification Center".into(),
            layer: 21,
            area: DISPLAY.area,
            alpha: 1.0,
        });
        let own = std::process::id() as i32;
        let ours = app(&[window(&[button("Stop", 0.0, 0.0)])]).of(own);
        desk.describe(own, ours.clone());
        desk.float_window(4, own, DISPLAY.area);
        // The app in front lists what it has open itself.
        desk.float_window(5, EDITOR, DISPLAY.area);
        assert_eq!(told(&on_screen(&desk)), [("Save", "")]);
        let we = Scope::Screen { front: Some(own) };
        assert_eq!(told(&search(&desk, we, picture())), []);
        assert_eq!(ours.reads(), 0, "it would wait for itself");
    }

    #[test]
    fn a_question_of_another_app_says_what_it_asks_and_no_password() {
        let desk = desk();
        let password = at(FakeElement::new("AXTextField").holding("hunter2"), 60.0, 60.0);
        let password = with(password, "AXSubrole", "AXSecureTextField");
        let ok = button("OK", 60.0, 80.0);
        let asks = FakeElement::new("AXWindow").placed(PANEL);
        let asks = with(asks, "AXSubrole", "AXSystemDialog").around(&[
            text("Chat wants to make changes.", 45.0),
            password.clone(),
            ok,
        ]);
        desk.describe(CHAT, app(&[asks]).of(CHAT));
        desk.float_window(3, CHAT, PANEL);
        let found = on_screen(&desk);
        let expected = [
            ("Chat wants to make changes.", "dialog"),
            ("OK", "dialog"),
            ("Save", ""),
        ];
        assert_eq!(told(&found), expected);
        assert_eq!(found[1].dialog.as_deref(), Some("Chat wants to make changes."));
        assert!(!format!("{found:?}").contains("hunter2"));
    }

    #[test]
    fn the_focus_goes_by_a_name_and_the_dialog_around_it() {
        let told = |focused: &Arc<FakeElement>| {
            let app = FakeElement::new("AXApplication").titled("Mail");
            let app: Handle = app.with("AXFocusedUIElement", Attribute::Element(focused.clone()));
            let AxFocus {
                role, title, context, ..
            } = focus(&app).unwrap();
            (role, title, context)
        };
        let nameless = FakeElement::new("AXButton").holding("never told");
        let group = FakeElement::new("AXGroup").titled("Message actions");
        let window = window(&[group.around(slice::from_ref(&nameless))]);
        let _app = FakeElement::new("AXApplication").titled("Mail").around(&[window]);
        assert_eq!(told(&nameless), ("AXButton".into(), "Message actions".into(), None));

        let ok = FakeElement::new("AXButton").titled("OK");
        let sheet = FakeElement::new("AXSheet").around(&[text("Erase it?", 0.0), ok.clone()]);
        let _window = with(super::tests::window(&[sheet]), "AXSubrole", "AXDialog");
        assert_eq!(told(&ok), ("AXButton".into(), "OK".into(), Some("Erase it?".into())));

        let alone = FakeElement::new("AXTextArea");
        let window = super::tests::window(slice::from_ref(&alone));
        let _app = FakeElement::new("AXApplication").titled("Mail").around(&[window]);
        let nameless = ("AXTextArea".into(), String::new(), None);
        assert_eq!(told(&alone), nameless, "not by its window nor its app");

        let password = with(
            FakeElement::new("AXTextField").holding("hunter2"),
            "AXSubrole",
            "AXSecureTextField",
        );
        assert_eq!(told(&password).0, "AXSecureTextField");
        let nothing: Handle = FakeElement::new("AXApplication");
        assert_eq!(focus(&nothing), None);
    }

    #[test]
    fn the_focus_says_whether_a_text_typed_now_goes_anywhere() {
        let told = |focused: &Arc<FakeElement>| {
            let app = FakeElement::new("AXApplication");
            let app: Handle = app.with("AXFocusedUIElement", Attribute::Element(focused.clone()));
            focus(&app).unwrap().takes_text
        };
        let page = || with(FakeElement::new("AXWebArea"), "ChromeAXNodeId", "1");
        let page = || page().around(&[text("News", 0.0)]);
        assert_eq!(told(&FakeElement::new("AXTextField")), Some(true));
        assert_eq!(told(&page()), Some(false));
        let ad = page();
        let _around = page().around(&[FakeElement::new("AXGroup").around(slice::from_ref(&ad))]);
        assert_eq!(told(&ad), None, "it lies in another page");
    }

    #[test]
    fn password_fields_are_known_to_whoever_draws() {
        let password = with(FakeElement::new("AXTextField"), "AXSubrole", "AXSecureTextField");
        let app: Handle = app(&[window(&[button("Sign in", 0.0, 0.0), at(password, 10.0, 10.0)])]);
        assert_eq!(secure_fields(&app), [Rect::new(120.0, 70.0, 60.0, 20.0)]);
    }
}
