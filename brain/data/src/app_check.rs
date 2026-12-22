//! What the Mac app finds when it looks at itself. macOS gives a terminal
//! permissions of its own, so `freefall doctor` cannot see those of the app:
//! the app writes them down.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

use freefall_kernel::private;
use serde::{Deserialize, Serialize};

const FILE: &str = "Library/Application Support/Freefall/check.json";

/// What macOS does not let the app do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Lack {
    Screen,
    Accessibility,
    Microphone,
}

impl Lack {
    pub const ALL: [Lack; 3] = [Lack::Screen, Lack::Accessibility, Lack::Microphone];

    /// As macOS calls what is missing.
    pub fn name(self) -> &'static str {
        match self {
            Lack::Screen => "Screen Recording",
            Lack::Accessibility => "Accessibility",
            Lack::Microphone => "Microphone",
        }
    }

    /// What does not work without it, and where the user changes that.
    pub fn fix(self) -> &'static str {
        match self {
            Lack::Screen => {
                "Freefall cannot see the screen. In System Settings > Privacy & Security > Screen & System Audio \
                 Recording, turn on Freefall (not your terminal), then quit and reopen Freefall. Already on? Remove it \
                 there with - and add this copy with +."
            }
            Lack::Accessibility => {
                "Freefall cannot read or use other apps, so no screen is sent and nothing is clicked or typed. In \
                 System Settings > Privacy & Security > Accessibility (since macOS 27.3: System & App Protection \
                 Override), turn on Freefall (not your terminal). Already on? Remove it there with - and add this copy \
                 with +."
            }
            Lack::Microphone => {
                "Freefall cannot hear you. In System Settings > Privacy & Security > Microphone, turn on Freefall, or \
                 type your request instead."
            }
        }
    }
}

/// Since macOS 27.3 the user can allow the app a few apps in place of the whole
/// Mac: what does not work then, and the two ways out.
pub const SOME_APPS_ONLY: &str = "macOS lets Freefall use only the apps you chose. What it types and clicks may not \
                                  arrive, even in those, and it cannot read any other app. In System Settings > \
                                  Privacy & Security > System & App Protection Override, allow Freefall the whole Mac \
                                  (Override System Protections). Or turn on Background in Freefall's menu to work in an \
                                  app you chose: then it types and clicks in that app alone.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppCheck {
    /// Where the app is.
    pub app: PathBuf,
    pub lacks: BTreeSet<Lack>,
    /// See [`SOME_APPS_ONLY`]. An app from before that says nothing of it.
    #[serde(default)]
    pub some_apps_only: bool,
    /// Why the shortcut to talk does not work, if it does not.
    pub shortcut_problem: Option<String>,
    /// `vendor:model`.
    pub model: String,
    /// The name of the key that the model needs, when none is saved.
    pub missing_key: Option<String>,
}

impl AppCheck {
    /// The last one, and how old it is.
    pub fn load(home: &Path) -> Option<(AppCheck, Duration)> {
        let file = home.join(FILE);
        let written = fs::metadata(&file).ok()?.modified().ok()?;
        let check = serde_json::from_slice(&fs::read(&file).ok()?).ok()?;
        Some((check, written.elapsed().unwrap_or_default()))
    }

    pub fn save(&self, home: &Path) -> io::Result<()> {
        private::replace(&home.join(FILE), &serde_json::to_vec_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comes_back_as_it_was_written() {
        let home = tempfile::tempdir().unwrap();
        assert!(AppCheck::load(home.path()).is_none());
        let check = AppCheck {
            app: "/Applications/Freefall.app".into(),
            lacks: [Lack::Microphone, Lack::Screen].into(),
            some_apps_only: true,
            shortcut_problem: None,
            model: "openai:gpt-6-luna".into(),
            missing_key: Some("OPENAI_API_KEY".into()),
        };
        check.save(home.path()).unwrap();
        let (found, age) = AppCheck::load(home.path()).unwrap();
        assert_eq!(found, check);
        assert!(age < Duration::from_secs(60));
        fs::write(home.path().join(FILE), "half a fi").unwrap();
        assert!(AppCheck::load(home.path()).is_none());
    }

    #[test]
    fn an_older_app_says_nothing_of_some_apps() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join(FILE);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let old = r#"{"app": "/Applications/Freefall.app", "lacks": [], "shortcut_problem": null, "model": "a:b",
                      "missing_key": null}"#;
        fs::write(file, old).unwrap();
        let (found, _) = AppCheck::load(home.path()).unwrap();
        assert!(!found.some_apps_only);
    }

    #[test]
    fn each_fix_names_the_page_of_the_settings() {
        for lack in Lack::ALL {
            let page = format!("Privacy & Security > {}", lack.name());
            let page = page.replace("Screen Recording", "Screen & System Audio Recording");
            assert!(lack.fix().contains(&page), "{page}");
        }
    }
}
