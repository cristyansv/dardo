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
}
