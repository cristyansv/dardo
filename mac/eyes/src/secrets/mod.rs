//! Password fields: where they are in a picture, and when nobody can tell.
//!
//! The field with the keys is asked for with every picture, and any doubt
//! about it holds the picture. An answer that comes late is about another
//! moment than the picture, so it needs one from before that says the same.
//! The other fields are looked for now and then: they show only dots, and an
//! app can have too many elements to be sure.

mod ask;
mod focus;
mod front;
mod mac;
mod page;
mod probe;
mod scan;
mod trees;

use std::time::{Duration, Instant};

use freefall_system::{Handle, Rect};

pub(crate) use ask::WEB_AREA;
pub(crate) use focus::Focus;
pub use focus::Scope;
pub use mac::typing;
pub(crate) use mac::{Accessibility, undo_a_crash};
pub(crate) use page::Page;

use crate::budget::Budget;
use crate::hold::Hold;

/// How old the fields of an app and the check of a page may get before they
/// are looked at again.
const AGAIN: Duration = Duration::from_millis(500);
/// How long the check of a page holds.
const GOOD: Duration = Duration::from_secs(1);
const FORGET: Duration = Duration::from_secs(10);
/// How old a picture may be when the answer about the keys comes, for that
/// answer alone to let it go.
const FRESH: Duration = Duration::from_millis(150);
/// How far apart two answers may be to speak for the time between them. A still
/// screen is looked at once a second, and what gets other keys changes it.
const APART: Duration = Duration::from_secs(2);

/// Who has the keys, and who looks for what takes longer than a picture can
/// wait.
pub(crate) trait Looker {
    /// And how long it took: [`Hold::FocusUnknown`] when an app does not say so
    /// in time.
    fn focus(&mut self, scope: Scope) -> (Focus, Duration);
    /// What it finds comes back later, to [`Secrets::learn`].
    fn send(&mut self, errand: Errand);
}

#[derive(Clone)]
pub(crate) enum Errand {
    /// Look for all password fields of that app.
    Scan(i32),
    /// Look for one in this page.
    Check(Handle),
}

/// What came of an [`Errand`].
#[derive(Clone)]
pub(crate) enum Found {
    Fields(i32, Vec<Rect>),
    InPage(Handle, Page),
}

/// Every password field of an app, for whoever draws over it.
pub(crate) fn fields_of(app: &Handle, is_late: &dyn Fn() -> bool) -> Vec<Rect> {
    scan::scan(app, Budget::new(2 * scan::ELEMENTS, is_late))
}

#[derive(Default)]
pub(crate) struct Secrets {
    keys: Option<Keys>,
    scan: Option<LastScan>,
    is_scanning: bool,
    pages: Vec<KnownPage>,
}

/// What the last answers about the keys agree on.
struct Keys {
    password: Option<Rect>,
    since: Instant,
    last: Instant,
}

struct LastScan {
    app: i32,
    fields: Vec<Rect>,
    at: Instant,
}

struct KnownPage {
    page: Handle,
    is_checking: bool,
    last: Option<(Page, Instant)>,
}

impl Secrets {
    /// The fields to hide in a picture of `scope` that was `taken` then.
    pub fn verdict(
        &mut self,
        scope: Scope,
        taken: Instant,
        now: Instant,
        looker: &mut impl Looker,
    ) -> Result<Vec<Rect>, Hold> {
        let (focus, took) = looker.focus(scope);
        let (focused, hold) = match focus {
            Focus::Harmless => (None, None),
            Focus::Password(field) => (Some(field), None),
            Focus::Page(page) => (None, self.hold_of(page, now, looker)),
            // It says nothing about any moment.
            Focus::Unsure(Hold::FocusUnknown) => return Err(Hold::FocusUnknown),
            Focus::Unsure(hold) => return self.doubt(hold),
            Focus::HiddenPage(_) => return self.doubt(Hold::PageHidden),
        };
        let others = scope.app().map(|app| self.fields_of(app, now, looker));
        if let Some(hold) = hold {
            return self.doubt(hold);
        }
        let came = now + took;
        let since = self.agree(focused, came);
        if since > taken && came.duration_since(taken) > FRESH {
            return Err(Hold::FocusUnknown);
        }
        Ok(focused.into_iter().chain(others.into_iter().flatten()).collect())
    }

    /// Since when every answer about the keys was this one.
    fn agree(&mut self, password: Option<Rect>, came: Instant) -> Instant {
        let same = |keys: &Keys| keys.password == password && came.duration_since(keys.last) < APART;
        let since = self.keys.take().filter(same).map_or(came, |keys| keys.since);
        self.keys = Some(Keys {
            password,
            since,
            last: came,
        });
        since
    }

    /// A password may have the keys now, so no answer from before counts.
    fn doubt<T>(&mut self, hold: Hold) -> Result<T, Hold> {
        self.keys = None;
        Err(hold)
    }

    /// Whether pictures that this page held can leave now.
    pub fn learn(&mut self, found: Found, now: Instant) -> bool {
        match found {
            Found::Fields(app, fields) => {
                self.is_scanning = false;
                self.scan = Some(LastScan { app, fields, at: now });
                false
            }
            Found::InPage(page, found) => {
                if let Some(known) = self.pages.iter_mut().find(|known| known.page.is(&*page)) {
                    known.is_checking = false;
                    known.last = Some((found, now));
                }
                found == Page::Clean
            }
        }
    }

    /// As of the last scan. Another one never holds up a picture.
    fn fields_of(&mut self, app: i32, now: Instant, looker: &mut impl Looker) -> Vec<Rect> {
        let known = self.scan.as_ref().filter(|scan| scan.app == app);
        let is_old = known.is_none_or(|scan| now.duration_since(scan.at) >= AGAIN);
        let fields = known.map(|scan| scan.fields.clone()).unwrap_or_default();
        if is_old && !self.is_scanning {
            self.is_scanning = true;
            looker.send(Errand::Scan(app));
        }
        fields
    }

    /// The keys go somewhere in this page. It does no harm only while a check
    /// says that it has no password field at all.
    fn hold_of(&mut self, page: Handle, now: Instant, looker: &mut impl Looker) -> Option<Hold> {
        let age = |last: Option<(Page, Instant)>| last.map(|(_, at)| now.duration_since(at));
        self.pages
            .retain(|known| known.is_checking || age(known.last).is_some_and(|age| age < FORGET));
        let known = self.pages.iter().position(|known| known.page.is(&*page));
        let at = known.unwrap_or_else(|| {
            self.pages.push(KnownPage {
                page: page.clone(),
                is_checking: false,
                last: None,
            });
            self.pages.len() - 1
        });
        let known = &mut self.pages[at];
        if !known.is_checking && age(known.last).is_none_or(|age| age >= AGAIN) {
            known.is_checking = true;
            looker.send(Errand::Check(page));
        }
        match known.last.filter(|(_, at)| now.duration_since(*at) < GOOD) {
            Some((Page::Clean, _)) => None,
            Some((Page::TooLarge, _)) => Some(Hold::PageTooLarge),
            Some((Page::HasPassword | Page::Unknown, _)) | None => Some(Hold::PageUnknown),
        }
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use std::mem;

    use super::*;

    /// Knows what a test told it, and keeps the errands it was given.
    pub(crate) struct FakeLooker {
        pub focus: Focus,
        pub took: Duration,
        pub scopes: Vec<Scope>,
        /// What happens while it looks.
        pub meanwhile: Box<dyn Fn()>,
        errands: Vec<Errand>,
    }

    impl Default for FakeLooker {
        fn default() -> FakeLooker {
            FakeLooker {
                focus: Focus::Harmless,
                took: Duration::ZERO,
                scopes: Vec::new(),
                meanwhile: Box::new(|| {}),
                errands: Vec::new(),
            }
        }
    }

    impl FakeLooker {
        /// Since the last time.
        pub fn given_out(&mut self) -> Vec<String> {
            let name = |errand| match errand {
                Errand::Scan(app) => format!("scan {app}"),
                Errand::Check(page) => format!("check {}", page.text("AXTitle").unwrap()),
            };
            mem::take(&mut self.errands).into_iter().map(name).collect()
        }
    }

    impl Looker for FakeLooker {
        fn focus(&mut self, scope: Scope) -> (Focus, Duration) {
            self.scopes.push(scope);
            (self.meanwhile)();
            (self.focus.clone(), self.took)
        }

        fn send(&mut self, errand: Errand) {
            self.errands.push(errand);
        }
    }
}

#[cfg(test)]
mod tests {
    use freefall_system::testing::FakeElement;

    use super::testing::FakeLooker;
    use super::*;

    const APP: i32 = 42;
    const FOCUSED: Rect = Rect::new(10.0, 20.0, 100.0, 22.0);
    const OTHER: Rect = Rect::new(50.0, 90.0, 80.0, 20.0);

    /// Pictures at moments a test chooses.
    struct Pictures {
        secrets: Secrets,
        start: Instant,
        looker: FakeLooker,
    }

    impl Pictures {
        fn new() -> Pictures {
            Pictures {
                secrets: Secrets::default(),
                start: Instant::now(),
                looker: FakeLooker::default(),
            }
        }

        fn at(&self, seconds: f64) -> Instant {
            self.start + Duration::from_secs_f64(seconds)
        }

        fn take(&mut self, seconds: f64, focus: Focus, app: i32) -> Result<Vec<Rect>, Hold> {
            self.take_old(seconds, seconds, focus, app)
        }

        fn take_old(&mut self, taken: f64, now: f64, focus: Focus, app: i32) -> Result<Vec<Rect>, Hold> {
            let (taken, now) = (self.at(taken), self.at(now));
            self.looker.focus = focus;
            self.secrets.verdict(Scope::App(app), taken, now, &mut self.looker)
        }

        fn scanned(&mut self, seconds: f64, app: i32, fields: &[Rect]) {
            let found = Found::Fields(app, fields.to_vec());
            self.secrets.learn(found, self.at(seconds));
        }

        fn checked(&mut self, seconds: f64, page: &Handle, found: Page) {
            self.secrets.learn(Found::InPage(page.clone(), found), self.at(seconds));
        }

        fn given_out(&mut self) -> Vec<String> {
            self.looker.given_out()
        }
    }

    fn page(title: &str) -> Handle {
        FakeElement::new("AXWebArea").titled(title)
    }

    #[test]
    fn the_focused_field_is_hidden_at_once_and_the_others_after_a_scan() {
        let mut pictures = Pictures::new();
        assert_eq!(pictures.take(0.0, Focus::Password(FOCUSED), APP), Ok(vec![FOCUSED]));
        assert_eq!(pictures.take(0.1, Focus::Password(FOCUSED), APP), Ok(vec![FOCUSED]));
        assert_eq!(pictures.given_out(), ["scan 42"], "one at a time");
        pictures.scanned(0.2, APP, &[OTHER]);
        assert_eq!(
            pictures.take(0.3, Focus::Password(FOCUSED), APP),
            Ok(vec![FOCUSED, OTHER])
        );
        assert_eq!(pictures.take(0.4, Focus::Harmless, APP), Ok(vec![OTHER]));
        assert!(pictures.given_out().is_empty());
        assert_eq!(
            pictures.take(0.7, Focus::Harmless, APP),
            Ok(vec![OTHER]),
            "the old ones, until the new scan is done"
        );
        assert_eq!(pictures.given_out(), ["scan 42"]);
    }

    #[test]
    fn the_fields_of_one_app_are_never_those_of_another() {
        let mut pictures = Pictures::new();
        pictures.scanned(0.0, APP, &[OTHER]);
        assert_eq!(pictures.take(0.1, Focus::Harmless, 7), Ok(vec![]));
        assert_eq!(pictures.given_out(), ["scan 7"], "however new the other scan is");
    }

    #[test]
    fn a_password_prompt_is_hidden_even_when_no_app_is_in_front() {
        let (mut secrets, mut looker) = (Secrets::default(), FakeLooker::default());
        looker.focus = Focus::Password(FOCUSED);
        let (nobody, now) = (Scope::Screen { front: None }, Instant::now());
        assert_eq!(secrets.verdict(nobody, now, now, &mut looker), Ok(vec![FOCUSED]));
        assert!(looker.given_out().is_empty());
    }

    #[test]
    fn every_doubt_about_the_keys_holds_and_nothing_else_is_asked() {
        let mut pictures = Pictures::new();
        for hold in [Hold::FocusUnknown, Hold::NoBounds, Hold::NoAccess] {
            assert_eq!(pictures.take(0.0, Focus::Unsure(hold), APP), Err(hold));
        }
        assert_eq!(pictures.take(0.0, Focus::HiddenPage(APP), APP), Err(Hold::PageHidden));
        assert!(pictures.given_out().is_empty());
    }

    /// On a busy Mac an app needs half a second to say what has the keys, and
    /// what had them when the picture was taken is not in its answer.
    #[test]
    fn a_late_answer_counts_when_the_one_from_before_was_the_same() {
        const LATE: Result<Vec<Rect>, Hold> = Err(Hold::FocusUnknown);
        let mut pictures = Pictures::new();
        pictures.looker.took = Duration::from_millis(400);
        assert_eq!(
            pictures.take(0.0, Focus::Harmless, APP),
            LATE,
            "nobody knows what had them"
        );
        assert_eq!(
            pictures.take_old(0.3, 0.5, Focus::Harmless, APP),
            LATE,
            "it is from before"
        );
        assert_eq!(pictures.take(1.0, Focus::Harmless, APP), Ok(vec![]));
        // An app that did not answer at all takes nothing back.
        assert_eq!(pictures.take(1.5, Focus::Unsure(Hold::FocusUnknown), APP), LATE);
        assert_eq!(pictures.take(2.0, Focus::Harmless, APP), Ok(vec![]));

        assert_eq!(pictures.take(2.5, Focus::Password(FOCUSED), APP), LATE);
        assert_eq!(pictures.take(3.0, Focus::Password(FOCUSED), APP), Ok(vec![FOCUSED]));
        assert_eq!(pictures.take(3.5, Focus::Password(OTHER), APP), LATE, "it moved");
        assert_eq!(pictures.take(4.0, Focus::Harmless, APP), LATE, "it had them until now");
        assert_eq!(pictures.take(4.5, Focus::Harmless, APP), Ok(vec![]));
        assert_eq!(
            pictures.take(5.0, Focus::Unsure(Hold::NoBounds), APP),
            Err(Hold::NoBounds)
        );
        assert_eq!(pictures.take(5.5, Focus::Harmless, APP), LATE, "a password had them");
        assert_eq!(
            pictures.take(8.0, Focus::Harmless, APP),
            LATE,
            "nobody asked for too long"
        );
    }

    #[test]
    fn a_picture_that_waited_for_long_needs_an_answer_from_before_it() {
        let mut pictures = Pictures::new();
        assert_eq!(pictures.take_old(0.0, 0.1, Focus::Harmless, APP), Ok(vec![]));
        assert_eq!(
            pictures.take_old(0.2, 0.5, Focus::Password(FOCUSED), APP),
            Err(Hold::FocusUnknown)
        );
        assert_eq!(
            pictures.take_old(0.6, 0.9, Focus::Password(FOCUSED), APP),
            Ok(vec![FOCUSED])
        );
    }

    #[test]
    fn a_page_without_a_password_field_is_like_any_other_place() {
        let (mut pictures, page) = (Pictures::new(), page("mail"));
        pictures.looker.took = Duration::from_millis(400);
        let _ = pictures.take(0.0, Focus::Harmless, APP);
        assert_eq!(pictures.take(0.5, Focus::Harmless, APP), Ok(vec![]));
        let keys = || Focus::Page(page.clone());
        assert_eq!(pictures.take(1.0, keys(), APP), Err(Hold::PageUnknown));
        assert_eq!(
            pictures.take(1.5, Focus::Harmless, APP),
            Err(Hold::FocusUnknown),
            "a password field in it may have had them"
        );
        pictures.checked(1.9, &page, Page::Clean);
        assert_eq!(pictures.take(2.0, keys(), APP), Ok(vec![]));
        assert_eq!(pictures.take(2.5, Focus::Harmless, APP), Ok(vec![]));
    }

    #[test]
    fn a_page_holds_until_a_check_finds_no_password_field_in_it() {
        let (mut pictures, page) = (Pictures::new(), page("mail"));
        let keys = || Focus::Page(page.clone());
        assert_eq!(pictures.take(0.0, keys(), APP), Err(Hold::PageUnknown));
        assert_eq!(pictures.given_out(), ["check mail", "scan 42"]);
        assert_eq!(pictures.take(0.1, keys(), APP), Err(Hold::PageUnknown));
        assert!(pictures.given_out().is_empty(), "one check at a time");

        pictures.scanned(0.2, APP, &[OTHER]);
        pictures.checked(0.2, &page, Page::Clean);
        assert_eq!(pictures.take(0.3, keys(), APP), Ok(vec![OTHER]));
        assert!(pictures.given_out().is_empty());
        assert_eq!(
            pictures.take(0.7, keys(), APP),
            Ok(vec![OTHER]),
            "it is checked again meanwhile"
        );
        assert_eq!(pictures.given_out(), ["check mail", "scan 42"]);
        assert_eq!(pictures.take(1.1, keys(), APP), Ok(vec![OTHER]));
        assert_eq!(
            pictures.take(1.2, keys(), APP),
            Err(Hold::PageUnknown),
            "that check took too long"
        );
        pictures.checked(1.3, &page, Page::HasPassword);
        assert_eq!(pictures.take(1.4, keys(), APP), Err(Hold::PageUnknown));
    }

    #[test]
    fn every_other_result_of_a_check_holds() {
        let (mut pictures, page) = (Pictures::new(), page("mail"));
        for (found, hold) in [
            (Page::HasPassword, Hold::PageUnknown),
            (Page::Unknown, Hold::PageUnknown),
            (Page::TooLarge, Hold::PageTooLarge),
        ] {
            let _ = pictures.take(0.0, Focus::Page(page.clone()), APP);
            pictures.checked(0.0, &page, found);
            assert_eq!(pictures.take(0.1, Focus::Page(page.clone()), APP), Err(hold));
        }
    }

    #[test]
    fn the_check_of_one_page_says_nothing_of_another() {
        let (mut pictures, mail, bank) = (Pictures::new(), page("mail"), page("bank"));
        let _ = pictures.take(0.0, Focus::Page(mail.clone()), APP);
        pictures.checked(0.1, &mail, Page::Clean);
        assert_eq!(
            pictures.take(0.2, Focus::Page(bank.clone()), APP),
            Err(Hold::PageUnknown)
        );
        assert_eq!(pictures.given_out(), ["check mail", "scan 42", "check bank"]);
        assert_eq!(pictures.take(0.3, Focus::Page(mail.clone()), APP), Ok(vec![]));
        pictures.checked(0.3, &bank, Page::Clean);
        pictures.checked(0.3, &page("closed"), Page::Clean);
        assert_eq!(pictures.secrets.pages.len(), 2);
        let _ = pictures.take(11.0, Focus::Page(mail), APP);
        assert_eq!(
            pictures.secrets.pages.len(),
            1,
            "the other one has not been seen for long"
        );
    }
}
