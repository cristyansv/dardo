//! The user's own words.

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use serde::{Deserialize, Serialize};

/// Names of people and of what they work with, as they write them. They can
/// change while a brain runs, and all who have them see it at once.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(from = "Vec<String>", into = "Vec<String>")]
pub struct Words(Rc<RefCell<Vec<String>>>);

impl Words {
    pub fn set(&self, words: Vec<String>) {
        self.0.replace(words);
    }

    pub fn list(&self) -> Vec<String> {
        self.0.borrow().clone()
    }

    /// For a model that reads what the user says. `None`: there are none.
    pub fn told(&self) -> Option<String> {
        let words = self.0.borrow().join(", ");
        let told = || {
            format!(
                "The user's own words, as they write them: {words}. A word that makes no sense where it stands and \
                 sounds like one of these is that one."
            )
        };
        (!words.is_empty()).then(told)
    }

    /// The instructions of such a model, with a line about them at the end.
    pub fn after(&self, instructions: String) -> String {
        match self.told() {
            Some(told) => format!("{instructions}\n{told}"),
            None => instructions,
        }
    }
}

/// Whom they know is in no log.
impl fmt::Debug for Words {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} words", self.0.borrow().len())
    }
}

impl From<Vec<String>> for Words {
    fn from(words: Vec<String>) -> Words {
        Words(Rc::new(RefCell::new(words)))
    }
}

impl From<Words> for Vec<String> {
    fn from(words: Words) -> Vec<String> {
        words.list()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_who_have_them_see_a_change() {
        let words = Words::from(vec!["STAGE".to_owned()]);
        let others = words.clone();
        words.set(vec!["STAGE".into(), "Ada Byron".into()]);
        assert_eq!(others.list(), ["STAGE", "Ada Byron"]);
        assert_eq!(format!("{others:?}"), "2 words");
    }

    #[test]
    fn a_model_is_told_of_them_when_there_are_any() {
        let words = Words::default();
        assert_eq!(words.told(), None);
        assert_eq!(words.after("Do it.".into()), "Do it.");
        words.set(vec!["STAGE".into(), "Ada Byron".into()]);
        let told = words.after("Do it.".into());
        assert!(told.starts_with("Do it.\nThe user's own words, as they write them: STAGE, Ada Byron. "));
    }
}
