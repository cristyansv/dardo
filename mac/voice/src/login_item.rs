//! Whether this app opens when the user logs in. macOS keeps that, and the
//! user can change it in System Settings too. Asking it takes a moment: not
//! for the engine's thread.

use objc2::rc::Retained;
use objc2_foundation::NSError;
use objc2_service_management::{SMAppService, SMAppServiceStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Off,
    On,
    /// Once the user approves it in System Settings > General > Login Items.
    NeedsApproval,
    /// Only an app in its bundle can.
    Unavailable,
}

pub fn state() -> State {
    MainApp.state()
}

/// Also while it waits for the user to approve it.
pub fn is_on() -> bool {
    turned_on(&MainApp)
}

pub fn set(on: bool) -> Result<(), String> {
    turn(&MainApp, on)
}

/// What macOS keeps of an app.
trait Item {
    fn state(&self) -> State;
    fn register(&self) -> Result<(), String>;
    fn unregister(&self) -> Result<(), String>;
}

struct MainApp;

impl Item for MainApp {
    fn state(&self) -> State {
        // SAFETY: it only reads.
        match unsafe { SMAppService::mainAppService().status() } {
            SMAppServiceStatus::Enabled => State::On,
            SMAppServiceStatus::RequiresApproval => State::NeedsApproval,
            SMAppServiceStatus::NotFound => State::Unavailable,
            _ => State::Off,
        }
    }

    fn register(&self) -> Result<(), String> {
        // SAFETY: nothing to hold: it is this app, and may be told anywhere.
        unsafe { SMAppService::mainAppService().registerAndReturnError() }.map_err(|why| reason(&why))
    }

    fn unregister(&self) -> Result<(), String> {
        // SAFETY: as above.
        unsafe { SMAppService::mainAppService().unregisterAndReturnError() }.map_err(|why| reason(&why))
    }
}

fn reason(why: &Retained<NSError>) -> String {
    why.localizedDescription().to_string()
}

fn turned_on(item: &impl Item) -> bool {
    matches!(item.state(), State::On | State::NeedsApproval)
}

fn turn(item: &impl Item, on: bool) -> Result<(), String> {
    match (turned_on(item), on) {
        (false, true) => item
            .register()
            .map_err(|why| format!("could not turn on opening at login: {why}")),
        (true, false) => item
            .unregister()
            .map_err(|why| format!("could not turn off opening at login: {why}")),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    struct Fake {
        state: Cell<State>,
        /// Where a new one goes, or why it does not.
        next: Result<State, &'static str>,
        done: RefCell<Vec<&'static str>>,
    }

    impl Fake {
        fn new(state: State, next: Result<State, &'static str>) -> Fake {
            Fake {
                state: Cell::new(state),
                next,
                done: RefCell::default(),
            }
        }
    }

    impl Item for Fake {
        fn state(&self) -> State {
            self.state.get()
        }

        fn register(&self) -> Result<(), String> {
            self.done.borrow_mut().push("register");
            self.state.set(self.next?);
            Ok(())
        }

        fn unregister(&self) -> Result<(), String> {
            self.done.borrow_mut().push("unregister");
            self.next?;
            self.state.set(State::Off);
            Ok(())
        }
    }

    #[test]
    fn it_is_turned_on_and_off_once() {
        for next in [State::On, State::NeedsApproval] {
            let item = Fake::new(State::Off, Ok(next));
            assert_eq!(
                turn(&item, false),
                Ok(()),
                "nothing is asked of macOS until the user wants it"
            );
            assert!(item.done.borrow().is_empty() && !turned_on(&item));
            assert_eq!((turn(&item, true), turn(&item, true)), (Ok(()), Ok(())));
            assert!(turned_on(&item));
            assert_eq!((turn(&item, false), turn(&item, false)), (Ok(()), Ok(())));
            assert!(!turned_on(&item));
            assert_eq!(item.done.take(), ["register", "unregister"]);
        }
    }

    #[test]
    fn a_program_without_a_bundle_cannot() {
        assert_eq!((state(), is_on()), (State::Unavailable, false));
    }

    #[test]
    fn a_refusal_says_why() {
        let refused = Err("not permitted");
        let on = turn(&Fake::new(State::Unavailable, refused), true);
        assert_eq!(on, Err("could not turn on opening at login: not permitted".into()));
        let off = turn(&Fake::new(State::On, refused), false);
        assert_eq!(off, Err("could not turn off opening at login: not permitted".into()));
    }
}
