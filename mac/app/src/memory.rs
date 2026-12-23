//! What the user asked for lately and said they prefer, for the model that
//! plans: short, in a file of the user, and only while they want it.

use std::fs;
use std::io;
use std::path::Path;

use freefall_kernel::private;
use freefall_kernel::redact::names_a_secret;
use serde::{Deserialize, Serialize};

/// Of each kind.
const KEPT: usize = 12;
const MAX_CHARS: usize = 200;
/// Of all of it together.
const MAX_CONTEXT: usize = 1500;
/// What follows is what they want. Who types leaves accents out.
const REMEMBER: [&str; 8] = [
    "remember that ",
    "remember: ",
    "remember ",
    "recuerda que ",
    "acuérdate de que ",
    "acuérdate de ",
    "acuerdate de que ",
    "acuerdate de ",
];
const PREFERENCES: [&str; 12] = [
    "i prefer ",
    "i always ",
    "i never ",
    "i like ",
    "i use ",
    "call me ",
    "always ",
    "never ",
    "my name is ",
    "prefiero ",
    "a partir de ahora ",
    "a partir de ahora, ",
];

/// An older app wrote when, too.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Entry {
    text: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    tasks: Vec<Entry>,
    preferences: Vec<Entry>,
}

impl Memory {
    pub fn load(file: &Path) -> Memory {
        serde_json::from_slice(&fs::read(file).unwrap_or_default()).unwrap_or_default()
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
        private::replace(file, &serde_json::to_vec_pretty(self)?)
    }

    /// The user asked for something.
    pub fn remember(&mut self, task: &str) {
        keep(&mut self.tasks, task);
        if let Some(preference) = preference(task) {
            keep(&mut self.preferences, preference);
        }
    }

    /// For the model. Empty when there is nothing.
    pub fn context(&self) -> String {
        let all = self.lines().join("\n");
        all.chars().take(MAX_CONTEXT).collect()
    }

    /// Each kind on its own.
    pub fn lines(&self) -> Vec<String> {
        let kinds = [
            ("Stated preferences: ", &self.preferences),
            ("Recent tasks (newest first): ", &self.tasks),
        ];
        let lines = kinds.into_iter().filter(|(_, entries)| !entries.is_empty());
        let lines = lines.map(|(title, entries)| {
            let texts: Vec<&str> = entries.iter().map(|entry| entry.text.as_str()).collect();
            format!("{title}{}", texts.join(" | "))
        });
        lines.collect()
    }
}

/// What was said again is the newest again.
fn keep(entries: &mut Vec<Entry>, text: &str) {
    let Some(text) = clean(text) else { return };
    entries.retain(|entry| entry.text.to_lowercase() != text.to_lowercase());
    entries.insert(0, Entry { text });
    entries.truncate(KEPT);
}

/// "Remember that I use Arc", "Always answer in French".
fn preference(said: &str) -> Option<&str> {
    let said = said.trim();
    let starts = |with: &str| {
        said.get(..with.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(with))
    };
    match REMEMBER.iter().find(|with| starts(with)) {
        Some(with) => Some(&said[with.len()..]),
        None => PREFERENCES.iter().any(|with| starts(with)).then_some(said),
    }
}

/// One line without anything that may be a key or a password.
fn clean(text: &str) -> Option<String> {
    if names_a_secret(text) {
        return None;
    }
    let words: Vec<&str> = text.split_whitespace().filter(|word| !may_be_a_key(word)).collect();
    let line: String = words.join(" ").chars().take(MAX_CHARS).collect();
    (!line.is_empty()).then_some(line)
}

fn may_be_a_key(word: &str) -> bool {
    let word = word.trim_matches(|c: char| c.is_ascii_punctuation());
    word.chars().count() >= 20
        && word.chars().all(|c| c.is_alphanumeric() || "-_./+=".contains(c))
        && word.chars().any(char::is_numeric)
        && word.chars().any(char::is_alphabetic)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(said: &[&str]) -> Memory {
        let mut memory = Memory::default();
        said.iter().for_each(|text| memory.remember(text));
        memory
    }

    #[test]
    fn the_model_hears_what_they_prefer_and_asked_for() {
        assert_eq!(after(&[]).context(), "");
        assert_eq!(
            after(&["open Notes"]).context(),
            "Recent tasks (newest first): open Notes"
        );
        let memory = after(&[
            "open  Notes\n",
            "Remember that I use Arc",
            "ALWAYS answer in French",
            "open notes",
        ]);
        assert_eq!(
            memory.context(),
            "Stated preferences: ALWAYS answer in French | I use Arc\n\
             Recent tasks (newest first): open notes | ALWAYS answer in French | Remember that I use Arc"
        );
    }

    #[test]
    fn it_knows_what_they_prefer_in_spanish_too() {
        for (said, preference) in [
            ("Prefiero Arc", "Prefiero Arc"),
            ("Recuerda que uso Arc", "uso Arc"),
            ("acuérdate de que uso Arc", "uso Arc"),
            ("Acuérdate de cerrar Arc", "cerrar Arc"),
            ("acuerdate de cerrar Arc", "cerrar Arc"),
            ("a partir de ahora usa Arc", "a partir de ahora usa Arc"),
            ("A partir de ahora, usa Arc.", "A partir de ahora, usa Arc."),
        ] {
            let lines = after(&[said]).lines();
            assert_eq!(lines[0], format!("Stated preferences: {preference}"), "{said}");
        }
        for said in ["abre Arc", "recuérdame que llame a Ana"] {
            assert_eq!(after(&[said]).preferences, [], "{said}");
        }
    }

    #[test]
    fn little_is_kept() {
        let long = "é".repeat(300);
        let many: Vec<String> = (0..30).map(|n| format!("I like {n} {long}")).collect();
        let memory = after(&many.iter().map(String::as_str).collect::<Vec<_>>());
        assert_eq!((memory.tasks.len(), memory.preferences.len()), (KEPT, KEPT));
        assert!(memory.tasks[0].text.starts_with("I like 29 "));
        assert_eq!(memory.tasks[0].text.chars().count(), MAX_CHARS);
        assert_eq!(memory.context().chars().count(), MAX_CONTEXT);
    }

    #[test]
    fn keys_and_passwords_are_not() {
        for said in [
            "my Password is hunter2",
            "remember the API key",
            "recuerda que mi contraseña es hunter2",
            "acuérdate de que el pin es 1234",
            "a partir de ahora la clave es hunter2",
            "la CLAVE del wifi es hunter2",
            "el código es 123456",
            "mein Passwort ist hunter2",
            "my pin is 1234",
        ] {
            assert_eq!(after(&[said]), Memory::default(), "{said}");
        }
        assert_ne!(after(&["pinta el panel de Opinión"]), Memory::default());
        let key = ["abcdef", "ghijkl", "0123456789"].concat();
        let memory = after(&[
            &format!("use \"{key}\" for the build"),
            "see https://example.com/a/long/path",
        ]);
        assert_eq!(
            memory.context(),
            "Recent tasks (newest first): see https://example.com/a/long/path | use for the build"
        );
        assert_eq!(after(&[&key]), Memory::default());
    }

    #[test]
    fn comes_back_also_from_an_older_app() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("memory.json");
        let memory = after(&["I use Arc"]);
        memory.save(&file).unwrap();
        assert_eq!(Memory::load(&file), memory);
        let older =
            r#"{"version": 1, "tasks": [{"text": "open Notes", "at": "2026-12-20T10:00:00Z"}], "preferences": []}"#;
        fs::write(&file, older).unwrap();
        assert_eq!(Memory::load(&file), after(&["open Notes"]));
        fs::write(&file, "{half").unwrap();
        assert_eq!(Memory::load(&file), Memory::default());
    }
}
