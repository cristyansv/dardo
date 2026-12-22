//! The keys the user saved, in their login keychain.

use dardo_app::Secrets;
use dardo_voice::Keychain;

pub struct Keys(pub Keychain);

impl Secrets for Keys {
    fn names(&self) -> Vec<String> {
        self.0.accounts()
    }

    fn get(&self, name: &str) -> Result<Option<String>, String> {
        self.0.get(name)
    }

    fn set(&self, name: &str, secret: &str) -> Result<(), String> {
        self.0.set(name, secret)
    }

    fn remove(&self, name: &str) -> Result<(), String> {
        self.0.remove(name)
    }
}
