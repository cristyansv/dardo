//! Who gets to see the screen, and the user's yes to it. It is asked for
//! once: again only when somebody new would see it.

use std::path::PathBuf;

use freefall_kernel::config::Env;
use freefall_kernel::private;
use serde::{Deserialize, Serialize};

use crate::terminal::Terminal;

/// Whom the user has agreed to, on this computer.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Agreed {
    accepted: Vec<String>,
}

pub struct Sharing {
    /// The part of the screen.
    pub what: String,
    pub whom: Vec<String>,
}

impl Sharing {
    /// In a sentence for the user.
    pub fn sentence(&self) -> String {
        let what = &self.what;
        match and(&self.whom) {
            Some(whom) => format!("While it works, Freefall sends {what} and what you ask for to {whom}."),
            None => format!("While it works, Freefall looks at {what}. Nothing leaves this computer."),
        }
    }

    /// `yes`: the user gave it with the command.
    pub fn settle(&self, env: &Env, yes: bool, terminal: &mut dyn Terminal) -> Result<(), String> {
        let file = file(env);
        let agreed = read(&file);
        let is_new = |name: &&String| !agreed.as_ref().is_some_and(|agreed| agreed.accepted.contains(name));
        let new: Vec<String> = self.whom.iter().filter(is_new).cloned().collect();
        if agreed.is_some() && new.is_empty() {
            return Ok(());
        }
        if !yes {
            let since = and(&new).filter(|_| agreed.is_some());
            let since = since.map_or(String::new(), |new| format!("New since you last agreed: {new}. "));
            let answer = terminal.ask(&format!("{since}Do you agree? [y/N]"));
            let answer = answer.ok_or("this needs your yes: start it in a terminal, or add --yes")?;
            if !matches!(answer.to_lowercase().as_str(), "y" | "yes") {
                return Err("you did not agree, so nothing of the screen was sent".into());
            }
        }
        let mut all = agreed.unwrap_or_default();
        all.accepted.extend(new);
        let bytes = serde_json::to_vec(&all).map_err(|why| why.to_string())?;
        private::replace(&file, &bytes)
            .map_err(|why| format!("could not remember your yes in {}: {why}", file.display()))
    }
}

fn file(env: &Env) -> PathBuf {
    env.home().join(".freefall").join("client-consent.json")
}

/// `None`: the user never agreed, or nobody can tell to what.
fn read(file: &PathBuf) -> Option<Agreed> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// `A`, `A and B`, `A, B and C`.
fn and(names: &[String]) -> Option<String> {
    let (last, before) = names.split_last()?;
    Some(match before {
        [] => last.clone(),
        before => format!("{} and {last}", before.join(", ")),
    })
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::testing::{Script, env};

    fn sharing(whom: &[&str]) -> Sharing {
        Sharing {
            what: "your screen".into(),
            whom: whom.iter().map(|name| name.to_string()).collect(),
        }
    }

    /// Whether it went on, and what was asked. `answer`: of somebody, if
    /// there is somebody.
    fn settled(home: &TempDir, whom: &[&str], answer: Option<&str>) -> (bool, Vec<String>) {
        let mut terminal = Script::new(answer);
        let done = sharing(whom).settle(&env(home.path(), &[]), false, &mut terminal);
        (done.is_ok(), terminal.asked)
    }

    #[test]
    fn it_says_who_sees_what() {
        assert_eq!(
            sharing(&["Anthropic", "OpenAI", "Google"]).sentence(),
            "While it works, Freefall sends your screen and what you ask for to Anthropic, OpenAI and Google."
        );
        assert!(
            sharing(&[])
                .sentence()
                .ends_with("looks at your screen. Nothing leaves this computer.")
        );
    }

    #[test]
    fn everybody_is_asked_for_once() {
        let home = tempfile::tempdir().unwrap();
        let (went_on, asked) = settled(&home, &["Anthropic"], Some("y"));
        assert_eq!((went_on, &asked[..]), (true, &["Do you agree? [y/N]".to_owned()][..]));
        assert_eq!(settled(&home, &["Anthropic"], None), (true, vec![]));
        // Fewer than before, and nobody at all.
        assert_eq!(settled(&home, &[], None), (true, vec![]));

        let (went_on, asked) = settled(&home, &["Anthropic", "Google"], Some("Yes"));
        assert!(
            went_on && asked[0].starts_with("New since you last agreed: Google. "),
            "{asked:?}"
        );
        assert_eq!(settled(&home, &["Google", "Anthropic"], None), (true, vec![]));
    }

    #[test]
    fn the_first_yes_is_also_asked_for_when_everything_stays_here() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(settled(&home, &[], Some("y")).1.len(), 1);
        assert_eq!(settled(&home, &[], None), (true, vec![]));
    }

    #[test]
    fn without_a_yes_nothing_is_remembered() {
        let home = tempfile::tempdir().unwrap();
        for answer in [Some("no"), Some(""), Some("yes please"), None] {
            assert_eq!(settled(&home, &["Anthropic"], answer).1.len(), 1, "{answer:?}");
            assert!(!settled(&home, &["Anthropic"], answer).0, "{answer:?}");
        }
        assert!(!file(&env(home.path(), &[])).exists());
    }

    #[test]
    fn a_yes_can_come_with_the_command() {
        let home = tempfile::tempdir().unwrap();
        let mut nobody = Script::new([]);
        let env = env(home.path(), &[]);
        assert_eq!(sharing(&["Anthropic"]).settle(&env, true, &mut nobody), Ok(()));
        assert!(nobody.asked.is_empty());
        assert_eq!(settled(&home, &["Anthropic"], None), (true, vec![]));
    }

    #[test]
    fn a_file_nobody_can_read_counts_for_nothing() {
        let home = tempfile::tempdir().unwrap();
        settled(&home, &["Anthropic"], Some("y"));
        std::fs::write(file(&env(home.path(), &[])), "{").unwrap();
        assert_eq!(settled(&home, &["Anthropic"], None).1.len(), 1);
    }
}
