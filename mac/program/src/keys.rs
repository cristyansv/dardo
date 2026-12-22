//! The keys the user once saved, in their login keychain.

use freefall_app::Secrets;
use freefall_voice::Keychain;

pub struct Keys(pub Keychain);

impl Secrets for Keys {
    fn names(&self) -> Vec<String> {
        self.0.accounts()
    }

    fn get(&self, name: &str) -> Result<Option<String>, String> {
        self.0.get(name)
    }
}
