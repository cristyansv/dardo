//! Who an app is to this brain. The one that runs it sets what others cannot.

use std::cell::RefCell;
use std::collections::HashSet;

use freefall_protocol::brain::SessionCreate;
use freefall_protocol::owner::{MIN_TOKEN, Role, matches, proof};

const NONCE: std::ops::RangeInclusive<usize> = 32..=128;

/// Whose app it is.
#[derive(Debug, PartialEq)]
pub enum Standing {
    /// Anybody's: it can only make the user's settings stricter.
    Guest,
    /// The one that runs this brain, so it sets them. With what shows it that
    /// it reached its own brain, when there was a way to miss it.
    Owner(Option<String>),
}

pub struct Owner {
    /// The app and this brain know it, and nobody else.
    token: String,
    /// What the app sent is good once.
    used: RefCell<HashSet<String>>,
}

impl Owner {
    /// `None`: whoever wrote that token did not mean to protect anything.
    pub fn new(token: String) -> Option<Owner> {
        (token.len() >= MIN_TOKEN).then(|| Owner {
            token,
            used: RefCell::default(),
        })
    }

    /// The answer that shows the app it reached its own brain. `None`: this
    /// is another app.
    pub fn recognize(&self, asked: &SessionCreate) -> Option<String> {
        let (nonce, shown) = asked.owner_nonce.as_ref().zip(asked.owner_proof.as_ref())?;
        let is_nonce = NONCE.contains(&nonce.len()) && nonce.bytes().all(|b| b.is_ascii_alphanumeric());
        if !is_nonce || !matches(shown, &proof(&self.token, Role::App, nonce)) {
            return None;
        }
        let fresh = self.used.borrow_mut().insert(nonce.clone());
        fresh.then(|| proof(&self.token, Role::Brain, nonce))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    fn create(nonce: &str, proof: &str) -> SessionCreate {
        let asked = json!({"modes": [], "mode": "dry-run", "owner_nonce": nonce, "owner_proof": proof});
        serde_json::from_value(asked).unwrap()
    }

    #[test]
    fn only_who_knows_the_token_owns_the_brain_and_a_proof_is_good_once() {
        let owner = Owner::new(TOKEN.into()).unwrap();
        let nonce = "a".repeat(32);
        let shown = proof(TOKEN, Role::App, &nonce);
        let answer = owner.recognize(&create(&nonce, &shown));
        assert_eq!(answer, Some(proof(TOKEN, Role::Brain, &nonce)));
        assert_eq!(owner.recognize(&create(&nonce, &shown)), None);
        for (nonce, token) in [
            ("b".repeat(32), "another token that is long enough"),
            ("b".repeat(31), TOKEN),
            ("b".repeat(129), TOKEN),
            ("b-".repeat(16), TOKEN),
        ] {
            let shown = proof(token, Role::App, &nonce);
            assert_eq!(owner.recognize(&create(&nonce, &shown)), None);
        }
        let nobody = json!({"modes": [], "mode": "dry-run"});
        assert_eq!(owner.recognize(&serde_json::from_value(nobody).unwrap()), None);
        assert!(Owner::new("short".into()).is_none());
    }
}
