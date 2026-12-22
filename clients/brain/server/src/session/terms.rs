//! What the app asked for when it connected, and what it may have.

use std::cell::Cell;
use std::collections::HashSet;

use freefall_kernel::{Config, Platform};
use freefall_protocol::Mode;
use freefall_protocol::brain::{Capture, Display, SessionCreate};
use freefall_pycompat::text::is_printable;

const MAX_APP_NAME: usize = 256;

pub struct Terms {
    /// This app started the brain, so it sets the user's settings. Another
    /// one can only make them stricter.
    pub owner: bool,
    pub platform: Platform,
    /// The only app that input goes to.
    pub target_app: Option<String>,
    /// The frames show that app's windows and nothing else.
    pub private: bool,
    pub confirmations: bool,
    /// The user's notes about an app may go to the model.
    pub app_notes: bool,
    pub displays: Vec<Display>,
    capabilities: HashSet<String>,
    modes: Vec<Mode>,
    drive_allowed: bool,
    mode: Cell<Mode>,
    consent: Cell<bool>,
}

impl Terms {
    pub fn agree(asked: SessionCreate, owner: bool, config: &Config) -> Result<Terms, String> {
        let target_app = asked.target_app.filter(|app| !app.trim().is_empty());
        if let Some(app) = &target_app
            && (app.chars().count() > MAX_APP_NAME || !is_printable(app))
        {
            return Err("invalid target_app".into());
        }
        let shows_app = match asked.capture {
            Some(capture) => capture == Capture::App,
            // An app from before this setting showed only its target.
            None => true,
        };
        let terms = Terms {
            owner,
            platform: asked.platform.unwrap_or_else(Platform::host),
            private: shows_app && target_app.is_some(),
            target_app,
            confirmations: match asked.confirmations {
                Some(false) if owner => false,
                Some(true) => true,
                _ => config.confirmations,
            },
            app_notes: config.app_notes && asked.app_notes != Some(false),
            displays: asked.displays.unwrap_or_default(),
            capabilities: asked.capabilities.into_iter().flatten().collect(),
            modes: asked.modes,
            drive_allowed: owner || config.drive_allowed,
            mode: Cell::new(Mode::DryRun),
            consent: Cell::new(false),
        };
        terms.consent(asked.drive_consent == Some(true));
        terms.switch(asked.mode)?;
        Ok(terms)
    }

    /// The app can do this: `draw`, `ax.query`...
    pub fn can(&self, what: &str) -> bool {
        self.capabilities.contains(what)
    }

    /// With each frame the app sends what accessibility lists of its target.
    pub fn lists_elements(&self) -> bool {
        self.target_app.is_some() && self.can("ax.elements")
    }

    /// The one of a frame that names none.
    pub fn first_display(&self) -> u32 {
        self.displays.first().map_or(0, |display| display.id)
    }

    pub fn mode(&self) -> Mode {
        self.mode.get()
    }

    pub fn switch(&self, mode: Mode) -> Result<(), String> {
        self.check(mode)?;
        self.mode.set(mode);
        Ok(())
    }

    pub fn check(&self, mode: Mode) -> Result<(), String> {
        if mode != Mode::DryRun && !self.modes.contains(&mode) {
            return Err("mode unavailable on this client".into());
        }
        if mode == Mode::Drive && !self.consent.get() {
            return Err("drive requires explicit app consent".into());
        }
        Ok(())
    }

    /// The user gives the agent the mouse and the keyboard, or takes them
    /// back.
    pub fn consent(&self, given: bool) {
        self.consent.set(given && self.drive_allowed);
    }

    /// Whether a model that replays a script, without looking at the screen,
    /// may act: only where no app the user works in can get its clicks.
    pub fn takes_scripts(&self, mode: Mode) -> bool {
        mode.posts_nothing() || (mode == Mode::Background && self.target_app.is_some())
    }

    /// Keys go to the target's process whatever a click hits. Otherwise they
    /// follow the app in front, which a click can change.
    pub fn clicks_keep_app(&self) -> bool {
        self.target_app.is_some() && (self.mode() == Mode::Background || self.private)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn agree(asked: Value, owner: bool, config: &Config) -> Result<Terms, String> {
        let mut all = json!({"mode": "dry-run", "modes": ["dry-run", "background", "drive"]});
        all.as_object_mut().unwrap().extend(asked.as_object().unwrap().clone());
        Terms::agree(serde_json::from_value(all).unwrap(), owner, config)
    }

    fn terms(asked: Value) -> Terms {
        agree(asked, true, &Config::default()).unwrap()
    }

    #[test]
    fn drive_needs_consent_that_counts() {
        let drive = json!({"mode": "drive", "drive_consent": true});
        let allowed = Config {
            drive_allowed: true,
            ..Config::default()
        };
        assert_eq!(terms(drive.clone()).mode(), Mode::Drive);
        assert!(agree(json!({"mode": "drive"}), true, &allowed).is_err());
        assert!(agree(drive.clone(), false, &Config::default()).is_err());
        let terms = agree(drive, false, &allowed).unwrap();
        terms.consent(false);
        assert!(terms.switch(Mode::Drive).is_err());
        assert!(terms.switch(Mode::DryRun).is_ok());
    }

    #[test]
    fn a_mode_the_app_does_not_have_is_refused_but_a_dry_run_never() {
        assert!(agree(json!({"mode": "guide"}), true, &Config::default()).is_err());
        assert!(agree(json!({"modes": []}), true, &Config::default()).is_ok());
    }

    #[test]
    fn only_the_owner_loosens_the_settings() {
        let config = Config::default();
        let off = json!({"confirmations": false});
        assert!(!agree(off.clone(), true, &config).unwrap().confirmations);
        assert!(agree(off, false, &config).unwrap().confirmations);
        let unasked = Config {
            confirmations: false,
            app_notes: false,
            ..config
        };
        assert!(!agree(json!({}), false, &unasked).unwrap().confirmations);
        let strict = agree(json!({"confirmations": true, "app_notes": true}), false, &unasked).unwrap();
        assert!(strict.confirmations && !strict.app_notes);
        assert!(!terms(json!({"app_notes": false})).app_notes);
    }

    #[test]
    fn a_target_makes_the_session_private_unless_it_shows_the_screen() {
        for (asked, private) in [
            (json!({}), false),
            (json!({"target_app": "  "}), false),
            (json!({"capture": "app"}), false),
            (json!({"target_app": "Notes"}), true),
            (json!({"target_app": "Notes", "capture": "screen"}), false),
            (json!({"target_app": "Notes", "capture": "app"}), true),
        ] {
            assert_eq!(terms(asked.clone()).private, private, "{asked}");
        }
        for bad in ["a\nb".to_owned(), "x".repeat(257)] {
            assert!(agree(json!({"target_app": bad}), true, &Config::default()).is_err());
        }
    }

    #[test]
    fn a_script_never_reaches_an_app_in_use() {
        let (free, bound) = (terms(json!({})), terms(json!({"target_app": "Fixture"})));
        for (mode, bare, with_target) in [
            (Mode::DryRun, true, true),
            (Mode::Guide, true, true),
            (Mode::Background, false, true),
            (Mode::Drive, false, false),
        ] {
            assert_eq!(
                (free.takes_scripts(mode), bound.takes_scripts(mode)),
                (bare, with_target)
            );
        }
    }

    #[test]
    fn keys_stay_with_a_target_in_background_and_in_private() {
        let screen = terms(json!({"target_app": "Notes", "capture": "screen", "drive_consent": true}));
        for (mode, keep) in [(Mode::Background, true), (Mode::Drive, false)] {
            screen.switch(mode).unwrap();
            assert_eq!(screen.clicks_keep_app(), keep);
        }
        assert!(terms(json!({"target_app": "Notes"})).clicks_keep_app());
        let free = terms(json!({"mode": "background"}));
        assert!(!free.clicks_keep_app());
    }

    #[test]
    fn knows_what_the_app_can_do_and_its_first_display() {
        let display = |id| json!({"id": id, "width_pt": 100, "height_pt": 50, "scale": 2, "origin": [0, 0]});
        let terms = terms(json!({"capabilities": ["draw"], "displays": [display(7), display(8)]}));
        assert!(terms.can("draw") && !terms.can("ax.query"));
        assert_eq!(terms.first_display(), 7);
    }

    #[test]
    fn an_app_lists_the_elements_of_its_target_only() {
        for (target, can, lists) in [
            ("Notes", "ax.elements", true),
            ("Notes", "ax.query", false),
            ("", "ax.elements", false),
        ] {
            let terms = terms(json!({"target_app": target, "capabilities": [can]}));
            assert_eq!(terms.lists_elements(), lists, "{target} {can}");
        }
    }
}
