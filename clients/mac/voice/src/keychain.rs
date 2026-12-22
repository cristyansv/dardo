//! The secrets of this app in the login keychain of the user.

use security_framework::base::Error;
use security_framework::item::{ItemClass, ItemSearchOptions, Limit, SearchResult};
use security_framework::passwords::{PasswordOptions, delete_generic_password, generic_password, set_generic_password};

/// `errSecItemNotFound`.
const NOT_THERE: i32 = -25_300;

/// Those of one service, by account. It never touches another service, and
/// it keeps no secret itself.
///
/// macOS may ask the user first, and waits for the answer: not for the main
/// thread, and not for the engine's.
#[derive(Debug, Clone)]
pub struct Keychain {
    service: String,
}

impl Keychain {
    pub fn new(service: &str) -> Keychain {
        Keychain {
            service: service.into(),
        }
    }

    /// Only for whoever uses the secret, and never to show it. An empty one is
    /// none.
    pub fn get(&self, account: &str) -> Result<Option<String>, String> {
        match generic_password(PasswordOptions::new_generic_password(&self.service, account)) {
            Ok(secret) => Ok(String::from_utf8(secret).ok().filter(|secret| !secret.is_empty())),
            Err(why) if why.code() == NOT_THERE => Ok(None),
            Err(why) => Err(why.to_string()),
        }
    }

    /// Without reading the secret, so macOS does not ask the user.
    pub fn has(&self, account: &str) -> bool {
        let found = self.items().account(account).search();
        found.is_ok_and(|found| !found.is_empty())
    }

    /// In place of the one that is there.
    pub fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        set_generic_password(&self.service, account, secret.as_bytes()).map_err(|why| why.to_string())
    }

    pub fn remove(&self, account: &str) -> Result<(), String> {
        let is_gone = |why: &Error| why.code() == NOT_THERE;
        match delete_generic_password(&self.service, account) {
            Err(why) if !is_gone(&why) => Err(why.to_string()),
            _ => Ok(()),
        }
    }

    /// Who has a secret here, by name, and none of the secrets.
    pub fn accounts(&self) -> Vec<String> {
        let found = self.items().limit(Limit::All).search().unwrap_or_default();
        // `kSecAttrAccount`.
        let account = |item: &SearchResult| item.simplify_dict()?.remove("acct");
        let mut accounts: Vec<_> = found.iter().filter_map(account).collect();
        accounts.sort();
        accounts
    }

    /// What there is to know of an item, except its secret.
    fn items(&self) -> ItemSearchOptions {
        let mut items = ItemSearchOptions::new();
        items
            .class(ItemClass::generic_password())
            .service(&self.service)
            .load_attributes(true);
        items
    }
}
