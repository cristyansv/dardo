//! What the app works with, and does not know how it is made: the program
//! hands over the real ones, and a test plays them.

use std::any::Any;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use freefall_eyes::{Seen, Sight};
use freefall_hands::{Hands, Takeover, Tolerance};
use freefall_kernel::Config;
use freefall_kernel::config::{Env, Words};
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
    pub updates: Rc<dyn Updates>,
    pub diary: Rc<dyn Diary>,
    pub places: Places,
    /// Of this program, without the keys in it.
    pub env: Env,
}

/// Where things are.
pub struct Places {
    /// The app itself.
    pub app: PathBuf,
    /// The folder with its settings and what it remembers.
    pub folder: PathBuf,
}

/// It goes on for as long as somebody holds this.
pub type Running = Box<dyn Any>;

/// Brains in this program, and what they can think with.
pub trait Brains {
    /// Its models get ready at once.
    fn start(&self, config: Rc<Config>) -> Result<Rc<dyn Brain>, String>;

    /// Whoever can think without a key, and whoever the settings name, with
    /// what stops each.
    fn providers(&self, config: Rc<Config>) -> LocalBoxFuture<'static, Vec<Provider>>;

    /// The speech models that can run on this Mac.
    fn speech_models(&self) -> Vec<SpeechModel>;

    /// `told`: how much of it is here, from 0 to 1. One that did not come to
    /// its end goes on where it was the next time. An error is why, for the
    /// end of a sentence: "the disk is full".
    fn download(&self, spec: &str, told: Box<dyn Fn(f64)>) -> LocalBoxFuture<'static, Result<(), String>>;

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
    /// What stops it, and what to do about it. `None`: it works.
    pub problem: Option<String>,
    /// What stops it, when the app can have that brought.
    pub missing: Option<Missing>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechModel {
    pub spec: String,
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

    /// The names of the apps that are on it.
    fn apps(&self) -> Vec<String>;

    /// Puts the names of the tabs and windows that are open there, in place of
    /// those of before. That takes the apps a moment, and nobody waits for it.
    fn read_open(&self, into: &Words);

    /// How many times somebody clicked, in any app, since the Mac started.
    fn clicks(&self) -> u32;

    /// Whether the screen is locked, so that nobody sees what is on it.
    fn is_locked(&self) -> bool;

    /// Whether it has a way to the internet: at once, and each time that
    /// changes. Nobody there is asked.
    fn internet(&self) -> (Running, UnboundedReceiver<bool>);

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

    /// The other apps that use a microphone, by the names that the user knows:
    /// at once, and each time that they are others. None is opened for it.
    fn others(&self) -> (Running, UnboundedReceiver<Vec<String>>);

    /// The voice of a model, at 24 kHz.
    fn play(&self, samples: &[i16]);

    /// Reads it aloud, in a voice of this Mac.
    fn read(&self, text: &str, voice: Option<&str>, rate: f64);

    /// Not another word.
    fn hush(&self);

    /// What was said, as this Mac understands it by itself.
    fn transcribe(&self, samples: Vec<i16>, language: &str) -> LocalBoxFuture<'static, Result<String, String>>;
}

/// What happened and when, for whoever looks for what went wrong.
pub trait Diary {
    /// One line more. That it could not be written is no problem of the user.
    fn write(&self, line: &str);

    /// All of it. The next line begins another one.
    fn delete(&self) -> io::Result<()>;
}
