//! A key that the user types in, until the keychain has it.

use std::fmt;

/// What was typed stays when it could not be saved.
#[derive(Clone, Default, PartialEq)]
pub struct Draft {
    pub typed: String,
    is_replacing: bool,
    failure: Option<String>,
}

impl Draft {
    /// The user wants another key in place of the one that is saved.
    pub fn replace(&mut self) {
        self.is_replacing = true;
        self.failure = None;
    }

    pub fn is_replacing(&self) -> bool {
        self.is_replacing
    }

    /// Why it was not saved.
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    pub fn can_save(&self) -> bool {
        !self.typed.trim().is_empty()
    }

    /// Whether it is saved. The draft is as new then.
    pub fn save(&mut self, save: impl FnOnce(&str) -> Result<(), String>) -> bool {
        if !self.can_save() {
            return false;
        }
        match save(self.typed.trim()) {
            Ok(()) => *self = Draft::default(),
            Err(why) => self.failure = Some(why),
        }
        self.failure.is_none()
    }
}

/// Never what was typed.
impl fmt::Debug for Draft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut draft = f.debug_struct("Draft");
        draft
            .field("is_replacing", &self.is_replacing)
            .field("failure", &self.failure);
        draft.finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(typed: &str) -> Draft {
        Draft {
            typed: typed.into(),
            ..Draft::default()
        }
    }

    #[test]
    fn a_key_that_was_not_saved_can_be_tried_again() {
        let mut draft = typed(" example-value ");
        draft.replace();
        assert!(!draft.save(|_| Err("the keychain is locked".into())));
        assert!(draft.is_replacing());
        assert_eq!(
            (draft.typed.as_str(), draft.failure()),
            (" example-value ", Some("the keychain is locked"))
        );

        let mut saved = String::new();
        assert!(draft.save(|key| {
            saved = key.into();
            Ok(())
        }));
        assert_eq!(saved, "example-value");
        assert_eq!(draft, Draft::default());
    }

    #[test]
    fn a_blank_never_reaches_the_keychain() {
        let mut draft = typed(" \n");
        assert!(!draft.can_save());
        assert!(!draft.save(|_| panic!("a blank was saved")));
    }

    #[test]
    fn a_log_never_shows_what_was_typed() {
        let shown = format!("{:?}", typed("example-value"));
        assert!(!shown.contains("example"), "{shown}");
    }
}
