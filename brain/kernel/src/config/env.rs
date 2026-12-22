//! The environment variables, read once.

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

/// The environment as the brain found it at start.
#[derive(Clone, Default)]
pub struct Env(Arc<HashMap<String, String>>);

impl Env {
    pub fn from_process() -> Env {
        std::env::vars().collect()
    }

    /// The value of a variable that is set and not empty.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str).filter(|v| !v.is_empty())
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    pub fn home(&self) -> PathBuf {
        // On Windows a HOME comes from a Unix shell and may be somewhere else.
        let names = match cfg!(windows) {
            true => ["USERPROFILE", "HOME"],
            false => ["HOME", "USERPROFILE"],
        };
        let home = names.into_iter().find_map(|name| self.get(name));
        PathBuf::from(home.unwrap_or("."))
    }
}

impl FromIterator<(String, String)> for Env {
    fn from_iter<T: IntoIterator<Item = (String, String)>>(vars: T) -> Env {
        Env(Arc::new(vars.into_iter().collect()))
    }
}

/// Names only: the values may be keys.
impl fmt::Debug for Env {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Env({} variables)", self.0.len())
    }
}
