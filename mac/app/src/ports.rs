//! What the app works with, and does not know how it is made: the program
//! hands over the real ones, and a test plays them.

use std::any::Any;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use freefall_eyes::{Seen, Sight};
use freefall_hands::{Hands, Takeover, Tolerance};
use freefall_kernel::Config;
use freefall_kernel::config::Env;
use freefall_kernel::connection::Connection;
use freefall_system::Desk;
use freefall_update::Updates;
use freefall_voice::{Access, Heard, Permission};
use futures_util::future::LocalBoxFuture;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::claude::Missing;

pub struct Ports {
    pub brains: Rc<dyn Brains>,
    pub mac: Rc<dyn Mac>,
    pub sound: Rc<dyn Sound>,
    pub secrets: Arc<dyn Secrets>,
    pub updates: Rc<dyn Updates>,
    pub places: Places,
    /// Without the keys that the user saved in the app.
    pub env: Env,
}

/// Where things are.
pub struct Places {
    /// The app itself.
    pub app: PathBuf,
    /// The folder with its settings and its list of tasks.
    pub folder: PathBuf,
}

/// It goes on for as long as somebody holds this.
pub type Running = Box<dyn Any>;

/// Brains in this program, and what they can think with.
pub trait Brains {
    /// Its models get ready at once.
    fn start(&self, config: Rc<Config>) -> Result<Rc<dyn Brain>, String>;

    /// `vendor:model`: the best one that works here, for whoever has not
    /// chosen any. When none does, the one to get.
    fn first_model(&self, config: Rc<Config>) -> LocalBoxFuture<'static, String>;

    /// Everybody whose models can be used, and what each needs to work now.
    fn providers(&self, config: Rc<Config>) -> LocalBoxFuture<'static, Vec<Provider>>;

    /// Asks whoever gave the user this key whether it is good. An error is
    /// their no; without any answer it may be good.
    fn try_key(&self, name: &str, key: &str) -> LocalBoxFuture<'static, Result<(), String>>;

    /// The speech models that can run on this Mac.
    fn speech_models(&self) -> Vec<SpeechModel>;

    /// `told`: how much of it is here, from 0 to 1. Nothing stays of one that
    /// was dropped before its end.
    fn download(&self, spec: &str, told: Box<dyn Fn(f64)>) -> LocalBoxFuture<'static, Result<(), String>>;

    fn delete(&self, spec: &str) -> Result<(), String>;

    /// Has Claude Code come to this Mac. An error is why it did not, in a
    /// sentence.
    fn install_claude(&self) -> LocalBoxFuture<'static, Result<(), String>>;

    /// Opens their browser, and waits until they have signed in to it there.
    fn sign_in_to_claude(&self) -> LocalBoxFuture<'static, Result<(), String>>;
}

pub trait Brain {
    /// Until the app hangs up. An error is why the brain does not want it.
    fn attend(&self, app: Connection) -> LocalBoxFuture<'static, Result<(), String>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    /// As it is written before the model: `claude-code`.
    pub vendor: String,
    /// "Claude".
    pub name: String,
    /// Models of theirs that do well here, the one to begin with first.
    pub models: Vec<String>,
    /// The name of its key, when it needs one: `OPENAI_API_KEY`.
    pub key: Option<String>,
    /// What stops it, and what to do about it. `None`: it works.
    pub problem: Option<String>,
    /// What stops it, when the app can have that brought.
    pub missing: Option<Missing>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechModel {
    pub spec: String,
    pub name: String,
    /// What it is good at, in a few words.
    pub about: String,
    pub megabytes: u32,
    pub is_here: bool,
}

pub trait Mac {
    fn desk(&self) -> Arc<dyn Desk>;

    fn hands(&self) -> Rc<Hands>;

    fn watch(&self, sight: Sight) -> (Running, UnboundedReceiver<Seen>);

    /// Whether the user touches the mouse or the keyboard. An error is why
    /// nobody can tell.
    fn guard(&self) -> Result<(Rc<dyn Guard>, UnboundedReceiver<Takeover>), String>;

    /// Without asking the user.
    fn access(&self, permission: Permission) -> Access;

    /// Has macOS ask them, or opens its settings when it does not ask again.
    fn allow(&self, permission: Permission);

    /// Those of macOS, where they change it.
    fn open_settings(&self, permission: Permission);

    /// How many times somebody clicked, in any app, since the Mac started.
    fn clicks(&self) -> u32;

    /// Into the clipboard.
    fn copy(&self, text: &str);
}

pub trait Guard {
    /// Whether there is something now that they can interrupt.
    fn heed(&self, busy: bool);

    fn tolerate(&self, tolerance: Tolerance);
}

pub trait Sound {
    /// `input`: the id of a microphone. `None`: the one the Mac uses.
    fn listen(&self, input: Option<&str>) -> (Running, UnboundedReceiver<Heard>);

    /// The voice of a model, at 24 kHz.
    fn play(&self, samples: &[i16]);

    /// Reads it aloud, in a voice of this Mac.
    fn read(&self, text: &str, voice: Option<&str>, rate: f64);

    /// Not another word.
    fn hush(&self);

    /// What was said, as this Mac understands it by itself.
    fn transcribe(&self, samples: Vec<i16>, language: &str) -> LocalBoxFuture<'static, Result<String, String>>;
}

/// The keys the user saved in the app, by name. Whoever asks may have to wait
/// until the user has answered to macOS.
pub trait Secrets: Send + Sync {
    fn names(&self) -> Vec<String>;
    fn get(&self, name: &str) -> Result<Option<String>, String>;
    fn set(&self, name: &str, secret: &str) -> Result<(), String>;
    fn remove(&self, name: &str) -> Result<(), String>;
}
