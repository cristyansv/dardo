//! What gets the keys: a password field, something else, or nobody can tell.
//! One wrong "something else" shows a password, so every silence on the way
//! holds the picture while some program takes one.

use freefall_system::{Answer, Handle, Rect, Unanswered};

use super::ask::{WEB_AREA, area, ask, element, elements, kind};
use crate::hold::Hold;

/// Pages in pages: an ad in a frame of a page, and so on.
const FRAMES: usize = 4;
/// From the text in a password field up to the field.
const PARENTS: usize = 3;

/// Whose keys count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Those of any app. `front` has the menu bar.
    Screen { front: Option<i32> },
    /// Those of the only app that matters.
    App(i32),
}

impl Scope {
    pub(crate) fn app(self) -> Option<i32> {
        match self {
            Scope::Screen { front } => front,
            Scope::App(app) => Some(app),
        }
    }
}

/// What the system knows of the keys. The apps it hands out answer at once or
/// not at all: a picture waits for them.
pub(crate) trait Keys: Send {
    /// The app that gets them.
    fn app(&self) -> Answer<Handle>;
    fn app_of(&self, pid: i32) -> Handle;
    /// Nothing over that front app could have taken them.
    fn are_with(&self, front: i32) -> bool;
    /// Some program is taking a password or another secret right now.
    fn are_secret(&self) -> bool;
}

#[derive(Clone)]
pub(crate) enum Focus {
    /// Nothing, or nothing secret.
    Harmless,
    Password(Rect),
    /// Somewhere in this web page, which does not say where.
    Page(Handle),
    /// In a page of which the app with that pid shows nothing.
    HiddenPage(i32),
    Unsure(Hold),
}

impl From<Unanswered> for Hold {
    fn from(why: Unanswered) -> Hold {
        match why {
            Unanswered::NotAllowed => Hold::NoAccess,
            Unanswered::NoReply | Unanswered::Failed => Hold::FocusUnknown,
        }
    }
}

pub(crate) fn find(scope: Scope, keys: &dyn Keys) -> Focus {
    look(scope, keys).unwrap_or_else(|why| unsaid(why.into(), keys.are_secret()))
}

/// Nobody says what has the keys, and some apps never do: the window of AirDrop
/// is one of its own, and as long as it was there nothing could be seen or done.
/// But who takes a password keeps other programs from reading the keys, and the
/// Mac knows that of all of them.
pub(crate) fn unsaid(why: Hold, are_secret: bool) -> Focus {
    match why {
        Hold::FocusUnknown if !are_secret => Focus::Harmless,
        why => Focus::Unsure(why),
    }
}

/// The app that gets what is typed, as far as anybody can tell.
pub(crate) fn typing(scope: Scope, keys: &dyn Keys) -> Option<i32> {
    let (app, _) = who(scope, keys).ok()?;
    app.map(|app| app.pid())
}

/// The app with the keys, and whether that is certain.
fn who(scope: Scope, keys: &dyn Keys) -> Result<(Option<Handle>, bool), Unanswered> {
    let front = match scope {
        Scope::App(pid) => return Ok((Some(keys.app_of(pid)), true)),
        Scope::Screen { front } => front,
    };
    match (keys.app(), front) {
        // On some Macs the system never says, while every app answers for
        // itself.
        (Err(Unanswered::NoReply), Some(front)) if keys.are_with(front) => Ok((Some(keys.app_of(front)), false)),
        (app, _) => Ok((app?, true)),
    }
}

fn look(scope: Scope, keys: &dyn Keys) -> Result<Focus, Unanswered> {
    let (app, is_certain) = who(scope, keys)?;
    let Some(app) = app else {
        return Ok(Focus::Harmless);
    };
    let [focused] = ask(&app, ["AXFocusedUIElement"]);
    let focus = match element(focused)? {
        Some(focused) => in_element(Field::read(focused)?, app.pid())?,
        None if is_certain => Focus::Harmless,
        None => return Err(Unanswered::Failed),
    };
    let found_nothing = matches!(focus, Focus::Harmless | Focus::Page(_));
    if !is_certain && found_nothing && keys.are_secret() {
        // The secret is being typed in another app.
        return Err(Unanswered::Failed);
    }
    Ok(focus)
}

struct Field {
    element: Handle,
    is_page: bool,
    is_secret: bool,
    area: Answer<Rect>,
}

impl Field {
    fn read(element: Handle) -> Result<Field, Unanswered> {
        let [role, subrole, position, size] = ask(&element, ["AXRole", "AXSubrole", "AXPosition", "AXSize"]);
        let kind = kind(role, subrole)?;
        Ok(Field {
            element,
            is_page: kind.role == WEB_AREA,
            is_secret: kind.is_secret(),
            area: area(position, size),
        })
    }

    fn focus(self) -> Focus {
        match self.area {
            _ if !self.is_secret => Focus::Harmless,
            Ok(Some(area)) => Focus::Password(area),
            Err(Unanswered::NotAllowed) => Focus::Unsure(Hold::NoAccess),
            Ok(None) | Err(_) => Focus::Unsure(Hold::NoBounds),
        }
    }

    /// The caret may be in a part of a password field, such as its text.
    fn or_the_password_around_it(self) -> Result<Field, Unanswered> {
        let mut inside = self.element.clone();
        for _ in 0..PARENTS {
            let [parent] = ask(&inside, ["AXParent"]);
            let Some(parent) = element(parent)? else {
                break;
            };
            let parent = Field::read(parent)?;
            if parent.is_page {
                break;
            }
            if parent.is_secret {
                return Ok(parent);
            }
            inside = parent.element;
        }
        Ok(self)
    }
}

/// Of a browser the focused element may be the whole page. The page knows
/// more: its own focused element, or the one at the caret. A page in a frame
/// is asked in turn.
fn in_element(focused: Field, app: i32) -> Result<Focus, Unanswered> {
    if !focused.is_page {
        return Ok(focused.focus());
    }
    let mut page = focused.element;
    for _ in 0..FRAMES {
        let [children, focused] = ask(&page, ["AXChildren", "AXFocusedUIElement"]);
        if elements(children)?.is_none_or(|children| children.is_empty()) {
            return Ok(Focus::HiddenPage(app));
        }
        let within = |found: Option<Handle>| match found {
            Some(found) if !found.is(&*page) => Field::read(found).map(Some),
            _ => Ok(None),
        };
        let mut frame = None;
        match within(element(focused)?)? {
            Some(field) if field.is_page => frame = Some(field.element),
            Some(field) => return Ok(field.or_the_password_around_it()?.focus()),
            None => {}
        }
        match within(page.at_caret()?)? {
            Some(field) if !field.is_page => return Ok(field.or_the_password_around_it()?.focus()),
            _ => {}
        }
        match frame {
            Some(frame) => page = frame,
            None => return Ok(Focus::Page(page)),
        }
    }
    Err(Unanswered::Failed)
}

#[cfg(test)]
pub(crate) mod testing {
    use std::collections::HashMap;
    use std::sync::Arc;

    use freefall_system::testing::FakeElement;

    use super::*;

    /// The keys are with app 42 unless a test says otherwise.
    pub(crate) struct FakeKeys {
        pub app: Answer<Handle>,
        pub apps: HashMap<i32, Handle>,
        /// The app whose window is over all others.
        pub on_top: Option<i32>,
        pub secret: bool,
    }

    impl FakeKeys {
        pub fn with(app: &Arc<FakeElement>) -> FakeKeys {
            let app: Handle = app.clone();
            FakeKeys {
                app: Ok(Some(app.clone())),
                apps: HashMap::from([(app.pid(), app)]),
                on_top: None,
                secret: false,
            }
        }
    }

    impl Keys for FakeKeys {
        fn app(&self) -> Answer<Handle> {
            self.app.clone()
        }

        fn app_of(&self, pid: i32) -> Handle {
            self.apps[&pid].clone()
        }

        fn are_with(&self, front: i32) -> bool {
            self.on_top == Some(front)
        }

        fn are_secret(&self) -> bool {
            self.secret
        }
    }
}

#[cfg(test)]
mod tests {
    use std::slice;
    use std::sync::Arc;

    use freefall_system::Attribute;
    use freefall_system::testing::FakeElement;

    use super::testing::FakeKeys;
    use super::*;

    const APP: i32 = 42;
    const PLACE: Rect = Rect::new(5.0, 6.0, 70.0, 20.0);
    const SCREEN: Scope = Scope::Screen { front: Some(APP) };

    fn app(focused: &Arc<FakeElement>) -> Arc<FakeElement> {
        focusing(FakeElement::new("AXApplication").of(APP), focused)
    }

    fn focusing(element: Arc<FakeElement>, focused: &Arc<FakeElement>) -> Arc<FakeElement> {
        element.with("AXFocusedUIElement", Attribute::Element(focused.clone()))
    }

    fn caret(page: Arc<FakeElement>, at: &Arc<FakeElement>) -> Arc<FakeElement> {
        page.with("AXUIElementForTextMarker", Attribute::Element(at.clone()))
    }

    fn password() -> Arc<FakeElement> {
        let subrole = Attribute::Text("AXSecureTextField".into());
        plain().with("AXSubrole", subrole)
    }

    fn plain() -> Arc<FakeElement> {
        FakeElement::new("AXTextField").placed(PLACE)
    }

    /// With something in it, so that it is not taken for a hidden one.
    fn page() -> Arc<FakeElement> {
        FakeElement::new(WEB_AREA).around(&[FakeElement::new("AXGroup")])
    }

    fn show(focus: Focus) -> String {
        match focus {
            Focus::Harmless => "harmless".into(),
            Focus::Password(PLACE) => "the password field".into(),
            Focus::Password(area) => format!("a password field at {area:?}"),
            Focus::Page(page) => format!("the page {}", page.text("AXTitle").unwrap_or_default()),
            Focus::HiddenPage(app) => format!("a hidden page of {app}"),
            Focus::Unsure(hold) => format!("{hold:?}"),
        }
    }

    fn in_app(app: &Arc<FakeElement>) -> String {
        show(find(Scope::App(APP), &FakeKeys::with(app)))
    }

    /// While some program takes a password.
    fn with_a_secret(app: &Arc<FakeElement>) -> String {
        let keys = FakeKeys {
            secret: true,
            ..FakeKeys::with(app)
        };
        show(find(Scope::App(APP), &keys))
    }

    #[test]
    fn a_password_field_with_the_keys_is_found() {
        assert_eq!(in_app(&app(&password())), "the password field");
        let by_role = FakeElement::new("AXSecureTextField").placed(PLACE);
        assert_eq!(in_app(&app(&by_role)), "the password field");
        assert_eq!(in_app(&app(&plain())), "harmless");
        assert_eq!(in_app(&app(&FakeElement::new("AXButton"))), "harmless");
        assert_eq!(
            in_app(&FakeElement::new("AXApplication").of(APP)),
            "harmless",
            "nothing has them"
        );
    }

    #[test]
    fn the_whole_screen_asks_the_app_with_the_keys_whatever_is_in_front() {
        let panel = app(&password());
        let screen = |front| show(find(Scope::Screen { front }, &FakeKeys::with(&panel)));
        assert_eq!(screen(None), "the password field");
        assert_eq!(screen(Some(7)), "the password field");
    }

    #[test]
    fn a_field_is_asked_once_for_all_it_is() {
        let field = plain();
        let app = app(&field);
        in_app(&app);
        assert_eq!((app.reads(), field.reads()), (1, 1));
    }

    #[test]
    fn any_silence_about_the_field_holds_while_a_secret_is_typed() {
        for (silence, held, otherwise) in [
            (Unanswered::NoReply, "FocusUnknown", "harmless"),
            (Unanswered::Failed, "FocusUnknown", "harmless"),
            (Unanswered::NotAllowed, "NoAccess", "NoAccess"),
        ] {
            let mut silent: Vec<_> = ["AXRole", "AXSubrole"]
                .map(|name| app(&plain().silent_on(name, silence)))
                .into();
            // As the window of AirDrop, for as long as it is there.
            let nameless = FakeElement::new("AXApplication").of(APP);
            silent.push(nameless.silent_on("AXFocusedUIElement", silence));
            for app in silent {
                assert_eq!((&*with_a_secret(&app), &*in_app(&app)), (held, otherwise));
            }
        }
        let role_is_no_word = plain().with("AXRole", Attribute::Number(3.0));
        assert_eq!(with_a_secret(&app(&role_is_no_word)), "FocusUnknown");
    }

    #[test]
    fn a_password_field_that_is_nowhere_holds() {
        let unknown = [
            password().silent_on("AXPosition", Unanswered::NoReply),
            password().silent_on("AXSize", Unanswered::Failed),
            FakeElement::new("AXSecureTextField"),
            password().placed(Rect::new(1.0, 1.0, f64::NAN, 10.0)),
            password().placed(Rect::new(f64::NAN, 1.0, 10.0, 10.0)),
            password().placed(Rect::new(1.0, f64::INFINITY, 10.0, 10.0)),
            password().placed(Rect::new(1.0, 1.0, 0.0, 10.0)),
            password().placed(Rect::new(1.0, 1.0, 10.0, -3.0)),
        ];
        for field in unknown {
            assert_eq!(in_app(&app(&field)), "NoBounds");
        }
        let field = password().silent_on("AXPosition", Unanswered::NotAllowed);
        assert_eq!(in_app(&app(&field)), "NoAccess");
        let field = plain().silent_on("AXPosition", Unanswered::NoReply);
        assert_eq!(in_app(&app(&field)), "harmless", "where it is does not matter");
    }

    /// As on the Macs where the system never says who has the keys.
    fn without_an_answer(app: &Arc<FakeElement>) -> FakeKeys {
        FakeKeys {
            app: Err(Unanswered::NoReply),
            on_top: Some(APP),
            ..FakeKeys::with(app)
        }
    }

    #[test]
    fn the_front_app_is_asked_when_the_system_does_not_say() {
        for (field, found) in [(password(), "the password field"), (plain(), "harmless")] {
            assert_eq!(show(find(SCREEN, &without_an_answer(&app(&field)))), found);
        }
        let page = focusing(page(), &password());
        assert_eq!(
            show(find(SCREEN, &without_an_answer(&app(&page)))),
            "the password field"
        );
    }

    #[test]
    fn the_app_that_types_is_the_one_with_the_keys() {
        let app = app(&plain());
        let search: Handle = FakeElement::new("AXApplication").of(7);
        let keys = |typing| FakeKeys {
            app: typing,
            ..without_an_answer(&app)
        };
        assert_eq!(typing(SCREEN, &keys(Err(Unanswered::NoReply))), Some(APP));
        assert_eq!(typing(SCREEN, &keys(Ok(Some(search.clone())))), Some(7));
        assert_eq!(typing(SCREEN, &keys(Ok(None))), None);
        assert_eq!(typing(Scope::App(APP), &keys(Ok(Some(search.clone())))), Some(APP));
    }

    #[test]
    fn the_front_app_is_not_enough_when_another_may_have_the_keys() {
        let app = app(&plain());
        for on_top in [Some(7), None] {
            let keys = |secret| FakeKeys {
                on_top,
                secret,
                ..without_an_answer(&app)
            };
            assert_eq!(show(find(SCREEN, &keys(true))), "FocusUnknown");
            assert_eq!(
                show(find(SCREEN, &keys(false))),
                "harmless",
                "nobody asks for a password"
            );
            assert_eq!(typing(SCREEN, &keys(false)), None);
        }
        let secret = |app: &Arc<FakeElement>| FakeKeys {
            secret: true,
            ..without_an_answer(app)
        };
        let nothing_in_front = Scope::Screen { front: None };
        assert_eq!(show(find(nothing_in_front, &secret(&app))), "FocusUnknown");
        assert_eq!(app.reads(), 0);

        let names_nothing = FakeElement::new("AXApplication").of(APP);
        assert_eq!(show(find(SCREEN, &secret(&names_nothing))), "FocusUnknown");
        let hangs = names_nothing.silent_on("AXFocusedUIElement", Unanswered::NoReply);
        assert_eq!(show(find(SCREEN, &secret(&hangs))), "FocusUnknown");
    }

    #[test]
    fn only_that_silence_of_the_system_asks_the_front_app() {
        let app = app(&plain());
        for (answer, found) in [
            (Err(Unanswered::Failed), "FocusUnknown"),
            (Err(Unanswered::NotAllowed), "NoAccess"),
            (Ok(None), "harmless"),
        ] {
            let keys = FakeKeys {
                app: answer,
                secret: true,
                ..without_an_answer(&app)
            };
            assert_eq!(show(find(SCREEN, &keys)), found);
        }
        assert_eq!(app.reads(), 0);
        let shared = Scope::App(APP);
        assert_eq!(
            show(find(shared, &without_an_answer(&app))),
            "harmless",
            "it is asked itself"
        );
    }

    #[test]
    fn while_a_secret_is_typed_somewhere_the_front_app_must_show_where() {
        let secret = |field: &Arc<FakeElement>| FakeKeys {
            secret: true,
            ..without_an_answer(&app(field))
        };
        assert_eq!(show(find(SCREEN, &secret(&plain()))), "FocusUnknown");
        assert_eq!(show(find(SCREEN, &secret(&page()))), "FocusUnknown");
        assert_eq!(show(find(SCREEN, &secret(&password()))), "the password field");
        let answered = FakeKeys {
            secret: true,
            ..FakeKeys::with(&app(&plain()))
        };
        assert_eq!(
            show(find(SCREEN, &answered)),
            "harmless",
            "the system said who has the keys"
        );
    }

    #[test]
    fn a_page_says_which_of_its_fields_it_is() {
        assert_eq!(in_app(&app(&focusing(page(), &password()))), "the password field");
        assert_eq!(in_app(&app(&focusing(page(), &plain()))), "harmless");
        let outer = focusing(page(), &focusing(page(), &password()));
        assert_eq!(in_app(&app(&outer)), "the password field", "in a frame");
    }

    #[test]
    fn the_caret_says_it_when_the_page_only_names_itself() {
        let of = |page: Arc<FakeElement>| in_app(&app(&focusing(page.clone(), &page)));
        assert_eq!(of(caret(page(), &password())), "the password field");
        assert_eq!(of(caret(page(), &plain())), "harmless");

        let text = FakeElement::new("AXStaticText");
        let in_groups = |groups| {
            let group = |inner: Arc<FakeElement>, _| FakeElement::new("AXGroup").around(&[inner]);
            password().around(&[(0..groups).fold(text.clone(), group)])
        };
        for (groups, found) in [(0, "the password field"), (2, "the password field"), (3, "harmless")] {
            let _field = in_groups(groups);
            assert_eq!(of(caret(page(), &text)), found, "in {groups} groups in it");
            assert_eq!(
                in_app(&app(&focusing(page(), &text))),
                found,
                "the focus of the page, too"
            );
        }

        let text = FakeElement::new("AXStaticText");
        let _outer = password().around(&[page().around(&[plain().around(slice::from_ref(&text))])]);
        assert_eq!(of(caret(page(), &text)), "harmless", "looking up stops at the page");
    }

    #[test]
    fn a_page_that_does_not_say_where_is_told_apart_from_one_that_shows_nothing() {
        let named = || page().titled("inner");
        let itself = named();
        for silent in [
            named(),
            focusing(itself.clone(), &itself),
            caret(itself.clone(), &itself),
        ] {
            assert_eq!(in_app(&app(&silent)), "the page inner");
        }
        assert_eq!(in_app(&app(&focusing(page(), &named()))), "the page inner");

        let empty = FakeElement::new(WEB_AREA);
        assert_eq!(in_app(&app(&empty)), "a hidden page of 42");
        assert_eq!(in_app(&app(&focusing(page(), &empty))), "a hidden page of 42");
        let none = FakeElement::new(WEB_AREA).around(&[]);
        assert_eq!(in_app(&app(&focusing(none, &password()))), "a hidden page of 42");
    }

    #[test]
    fn any_silence_in_a_page_holds() {
        let no_reply = Unanswered::NoReply;
        let text = || FakeElement::new("AXStaticText");
        let in_group = text();
        let _group = FakeElement::new("AXGroup")
            .silent_on("AXSubrole", no_reply)
            .around(slice::from_ref(&in_group));
        for (what, page) in [
            ("its focus", page().silent_on("AXFocusedUIElement", no_reply)),
            ("its caret", page().silent_on("AXUIElementForTextMarker", no_reply)),
            (
                "its caret makes no sense",
                page().silent_on("AXUIElementForTextMarker", Unanswered::Failed),
            ),
            ("what is in it", page().silent_on("AXChildren", no_reply)),
            ("its field", focusing(page(), &password().silent_on("AXRole", no_reply))),
            (
                "above the caret",
                caret(page(), &text().silent_on("AXParent", no_reply)),
            ),
            ("what is above the caret", caret(page(), &in_group)),
        ] {
            assert_eq!(with_a_secret(&app(&page)), "FocusUnknown", "{what}");
        }
        let page = page().silent_on("AXFocusedUIElement", Unanswered::NotAllowed);
        assert_eq!(in_app(&app(&page)), "NoAccess");
    }

    #[test]
    fn pages_in_pages_without_end_hold() {
        let nested = |frames| (0..frames).fold(password(), |inner, _| focusing(page(), &inner));
        assert_eq!(in_app(&app(&nested(4))), "the password field");
        assert_eq!(with_a_secret(&app(&nested(5))), "FocusUnknown");
    }
}
