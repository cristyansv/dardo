//! Everything but the windows, on a thread of its own.

use std::io;
use std::rc::Rc;

use freefall::runtime;
use freefall_app::{Places, Ports, View, Wish};
use freefall_hands::Hands;
use freefall_kernel::config::Env;
use freefall_stage::{Stage, Touch};
use freefall_system::OwnWindows;
use freefall_update::{Updater, Version};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;

use crate::VERSION;
use crate::brains::Brains;
use crate::diary::Diary;
use crate::mac::Mac;
use crate::sound::Sound;

/// What the main thread hands over.
pub struct Engine {
    pub places: Places,
    pub hands: Hands,
    pub own: OwnWindows,
    pub stage: Stage,
    pub wishes: UnboundedReceiver<Wish>,
    pub touches: UnboundedReceiver<Touch>,
    pub view: watch::Sender<View>,
}

impl Engine {
    /// Until the user quits, or somebody ends the program.
    pub fn run(self) -> io::Result<()> {
        runtime::run(async {
            let env = without_keys(Env::from_process());
            let note = self.places.folder.join("switched-on.json");
            let ours = Version::read(VERSION).expect("a version");
            let updates = Updater::new(ours, self.places.app.clone(), self.places.folder.join("updates"));
            let ports = Ports {
                brains: Rc::new(Brains::new(env.clone())),
                mac: Rc::new(Mac::new(self.hands, self.own, note)),
                sound: Rc::new(Sound::default()),
                updates: Rc::new(updates),
                diary: Rc::new(Diary::new(self.places.folder.join("diary.txt"))),
                places: self.places,
                env,
            };
            freefall_app::run(ports, self.wishes, self.view, self.stage, self.touches).await;
        })?;
        Ok(())
    }
}

/// A key that is there for other programs would be used without the user
/// knowing it.
fn without_keys(env: Env) -> Env {
    let is_key = |name: &str| name.to_ascii_uppercase().ends_with("_API_KEY");
    let others = env.iter().filter(|(name, _)| !is_key(name));
    others
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_key_comes_from_where_the_program_was_started() {
        let vars = [
            ("HOME", "/a"),
            ("OPENAI_API_KEY", "x"),
            ("some_api_key", "y"),
            ("API_KEYS", "z"),
        ];
        let env = vars
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .into_iter()
            .collect();
        let env = without_keys(env);
        let mut left: Vec<_> = env.iter().map(|(name, _)| name).collect();
        left.sort_unstable();
        assert_eq!(left, ["API_KEYS", "HOME"]);
    }
}
