//! How likely a model is to write an order where nobody says a word. One that is
//! never likely needs help when somebody says it.
//!
//! The model is asked once, and the answers stay in its folder: there are more
//! than a thousand, which takes it seconds.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use freefall_kernel::private;

pub(super) struct Unheard {
    file: PathBuf,
    /// The logarithm of the chance that a text goes like this. Its language comes
    /// first.
    chances: HashMap<Vec<usize>, f32>,
    /// So many of them are in the file.
    kept: usize,
}

impl Unheard {
    /// What cannot be read is asked once more.
    pub fn open(file: PathBuf) -> Unheard {
        let text = fs::read(&file).unwrap_or_default();
        let chances: Vec<(Vec<usize>, f32)> = serde_json::from_slice(&text).unwrap_or_default();
        Unheard {
            file,
            kept: chances.len(),
            chances: chances.into_iter().collect(),
        }
    }

    pub fn chance(&self, language: usize, text: &[usize]) -> Option<f32> {
        self.chances.get(&[&[language], text].concat()).copied()
    }

    pub fn learn(&mut self, language: usize, text: &[usize], chance: f32) {
        self.chances.insert([&[language], text].concat(), chance);
    }

    /// Where they cannot be written, it is asked again after the next start.
    pub fn keep(&mut self) {
        if self.kept == self.chances.len() {
            return;
        }
        self.kept = self.chances.len();
        let chances: Vec<_> = self.chances.iter().collect();
        if let Ok(text) = serde_json::to_vec(&chances) {
            let _ = private::replace(&self.file, &text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPANISH: usize = 169;
    const ENGLISH: usize = 62;

    #[test]
    fn what_was_asked_once_is_known_after_a_start() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("unheard.json");
        let mut unheard = Unheard::open(file.clone());
        assert_eq!(unheard.chance(SPANISH, &[4, 7]), None);
        unheard.learn(SPANISH, &[4, 7], -31.25);
        unheard.learn(ENGLISH, &[4, 7], -40.5);
        unheard.keep();
        for unheard in [unheard, Unheard::open(file)] {
            assert_eq!(unheard.chance(SPANISH, &[4, 7]), Some(-31.25));
            assert_eq!(unheard.chance(ENGLISH, &[4, 7]), Some(-40.5));
            assert_eq!(unheard.chance(SPANISH, &[4]), None);
        }
    }

    #[test]
    fn it_writes_only_what_is_new() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("unheard.json");
        fs::write(&file, "half of i").unwrap();
        let mut unheard = Unheard::open(file.clone());
        unheard.keep();
        assert_eq!(fs::read_to_string(&file).unwrap(), "half of i");
        unheard.learn(SPANISH, &[4], -9.0);
        unheard.keep();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[[[169,4],-9.0]]");
        fs::remove_file(&file).unwrap();
        unheard.keep();
        assert!(!file.exists());
    }
}
