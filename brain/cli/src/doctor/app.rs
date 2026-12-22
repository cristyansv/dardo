//! What Freefall.app wrote down about itself.
//!
//! macOS gives a terminal permissions of its own. After an install by somebody
//! else, such as an AI agent, they are often on the terminal while the app has
//! none and "does not take input". So the fixes here are for the app.

use std::path::{Path, PathBuf};
use std::time::Duration;

use freefall_data::{AppCheck, Lack, SOME_APPS_ONLY};

#[derive(Debug)]
pub struct App {
    /// Where it is installed.
    place: Option<PathBuf>,
    /// Its last look at itself, and how long ago that was. It takes one when
    /// it starts and with each request.
    check: Option<(AppCheck, Duration)>,
}

impl App {
    pub fn look(home: &Path) -> App {
        let folders = [PathBuf::from("/Applications"), home.join("Applications")];
        App {
            place: installed(&folders.map(|folder| folder.join("Freefall.app"))),
            check: AppCheck::load(home),
        }
    }

    pub fn is_here(&self) -> bool {
        self.place.is_some() || self.check.is_some()
    }

    /// The model the user picked in it, when it said so.
    pub fn model(&self) -> Option<&str> {
        self.check.as_ref().map(|(check, _)| &check.model[..])
    }

    pub fn lines(&self) -> Vec<String> {
        let Some((check, age)) = &self.check else {
            return vec![match &self.place {
                Some(app) => format!("Freefall.app at {}: no check recorded yet.", app.display()),
                None => "Freefall.app: not found in /Applications or ~/Applications.".into(),
            }];
        };
        let row = |what, state: &str| format!("  {what:<17} {state}");
        let title = format!(
            "Freefall.app's own permissions (recorded by the app {}, {}):",
            ago(*age),
            check.app.display()
        );
        let granted = Lack::ALL.map(|lack| {
            let state = match lack {
                _ if check.lacks.contains(&lack) => "MISSING",
                Lack::Accessibility if check.some_apps_only => "ONLY SOME APPS",
                _ => "ok",
            };
            row(lack.name(), state)
        });
        let problem = check.shortcut_problem.as_ref();
        let shortcut = problem.map_or("ok".into(), |problem| format!("NOT WORKING: {problem}"));
        [title]
            .into_iter()
            .chain(granted)
            .chain([row("Talk shortcut", &shortcut)])
            .collect()
    }

    pub fn fixes(&self) -> Vec<String> {
        let Some((check, _)) = &self.check else {
            let open = "Open Freefall.app once (open -a Freefall) so it records its own permissions, then run freefall \
                        doctor again.";
            return self.place.iter().map(|_| open.into()).collect();
        };
        let lacks = check.lacks.iter().map(|lack| lack.fix().to_owned());
        let some_apps = check.some_apps_only.then(|| SOME_APPS_ONLY.to_owned());
        let shortcut = check.shortcut_problem.iter().map(|problem| {
            format!("Freefall.app's talk shortcut does not work: {problem} Pick another in Freefall > Settings.")
        });
        let key = check.missing_key.iter().map(|key| {
            let model = &check.model;
            format!(
                "Freefall.app uses {model}, which needs {key}, and has none. Name another model in \
                 ~/.config/freefall/config.toml."
            )
        });
        lacks.chain(some_apps).chain(shortcut).chain(key).collect()
    }
}

fn installed(places: &[PathBuf]) -> Option<PathBuf> {
    places.iter().find(|place| place.is_dir()).cloned()
}

fn ago(age: Duration) -> String {
    let seconds = age.as_secs();
    let in_units_of = |unit: u64| (seconds + unit / 2) / unit;
    match seconds {
        0..90 => "just now".into(),
        90..5_400 => format!("{} min ago", in_units_of(60)),
        5_400..129_600 => format!("{} h ago", in_units_of(3_600)),
        _ => format!("{} days ago", in_units_of(86_400)),
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;

    /// The app, which wrote this 3 minutes ago.
    pub fn app(change: impl FnOnce(&mut AppCheck)) -> App {
        let mut check = AppCheck {
            app: "/Applications/Freefall.app".into(),
            lacks: [].into(),
            some_apps_only: false,
            shortcut_problem: None,
            model: "openai:gpt-6-luna".into(),
            missing_key: None,
        };
        change(&mut check);
        App {
            place: None,
            check: Some((check, Duration::from_secs(180))),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::testing::app;
    use super::*;

    #[test]
    fn an_app_that_may_do_all_needs_no_fix() {
        let app = app(|_| {});
        assert_eq!(
            app.lines(),
            [
                "Freefall.app's own permissions (recorded by the app 3 min ago, /Applications/Freefall.app):",
                "  Screen Recording  ok",
                "  Accessibility     ok",
                "  Microphone        ok",
                "  Talk shortcut     ok",
            ]
        );
        assert_eq!(app.fixes(), [""; 0]);
        assert!(app.is_here());
        assert_eq!(app.model(), Some("openai:gpt-6-luna"));
    }

    #[test]
    fn what_is_missing_has_a_fix() {
        let app = app(|check| {
            check.lacks = [Lack::Microphone, Lack::Screen].into();
            check.shortcut_problem = Some("⌥Space is already used by another app.".into());
            check.missing_key = Some("OPENAI_API_KEY".into());
        });
        assert_eq!(
            app.lines()[1..],
            [
                "  Screen Recording  MISSING",
                "  Accessibility     ok",
                "  Microphone        MISSING",
                "  Talk shortcut     NOT WORKING: ⌥Space is already used by another app.",
            ]
        );
        assert_eq!(
            app.fixes(),
            [
                Lack::Screen.fix(),
                Lack::Microphone.fix(),
                "Freefall.app's talk shortcut does not work: ⌥Space is already used by another app. Pick another in \
                 Freefall > Settings.",
                "Freefall.app uses openai:gpt-6-luna, which needs OPENAI_API_KEY, and has none. Name another model in \
                 ~/.config/freefall/config.toml.",
            ]
        );
    }

    #[test]
    fn an_app_that_may_use_only_some_apps_is_not_ok() {
        let app = app(|check| check.some_apps_only = true);
        assert_eq!(app.lines()[2], "  Accessibility     ONLY SOME APPS");
        assert_eq!(app.fixes(), [SOME_APPS_ONLY]);
    }

    #[test]
    fn an_app_that_never_looked_at_itself_has_to_be_opened_once() {
        let home = tempfile::tempdir().unwrap();
        let place = home.path().join("Applications/Freefall.app");
        let places = [home.path().join("nowhere"), place.clone()];
        assert_eq!(installed(&places), None);
        fs::create_dir_all(&place).unwrap();
        assert_eq!(installed(&places), Some(place.clone()));

        let app = App {
            place: Some(place.clone()),
            check: None,
        };
        assert_eq!(
            app.lines(),
            [format!("Freefall.app at {}: no check recorded yet.", place.display())]
        );
        assert_eq!(
            app.fixes(),
            [
                "Open Freefall.app once (open -a Freefall) so it records its own permissions, then run freefall doctor \
              again."
            ]
        );
        let nowhere = App {
            place: None,
            check: None,
        };
        assert_eq!(
            nowhere.lines(),
            ["Freefall.app: not found in /Applications or ~/Applications."]
        );
        assert_eq!(nowhere.fixes(), [""; 0]);
        assert!(!nowhere.is_here());
    }

    #[test]
    fn an_age_is_in_the_unit_that_fits() {
        for (seconds, words) in [
            (89, "just now"),
            (90, "2 min ago"),
            (5_399, "90 min ago"),
            (5_400, "2 h ago"),
            (129_600, "2 days ago"),
        ] {
            assert_eq!(ago(Duration::from_secs(seconds)), words);
        }
    }
}
