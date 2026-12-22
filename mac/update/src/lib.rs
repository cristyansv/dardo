//! The app keeps itself up to date. It looks for a newer version on its own
//! page on GitHub, gets it, and takes only one that the author of this one
//! signed.
#![cfg(target_os = "macos")]

mod change;
mod folder;
mod github;
mod package;
mod place;
mod release;
mod rhythm;
mod signer;
mod start;
mod this_mac;
mod tool;
mod updater;
mod version;

use futures_util::future::LocalBoxFuture;
use futures_util::stream::LocalBoxStream;

pub use release::{Release, Releases};
pub use signer::Signer;
pub use start::start;
pub use this_mac::{Mac, ThisMac};
pub use updater::{Setting, Updater};
pub use version::Version;

/// Newer versions of the app that runs.
pub trait Updates {
    /// When this version has just taken the place of another. It is said once,
    /// and what the other one needed goes.
    fn arrived(&self) -> Option<Arrived>;

    /// It looks for as long as somebody listens. What there is comes again and
    /// again, until something else is so.
    fn news(&self) -> LocalBoxStream<'static, News>;

    /// Puts the one that is ready in the place of this app, and opens it once
    /// this program is gone. `live`: whether Live is on now. False: nothing
    /// has changed.
    fn install(&self, live: bool) -> LocalBoxFuture<'static, bool>;

    /// The page of the one that the user has to get.
    fn show_page(&self);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arrived {
    pub version: Version,
    /// Live was on before.
    pub live: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// It is here, and right.
    Ready(Release),
    /// This app cannot put it in its place: the user has to get it.
    ByHand(Release),
}

impl News {
    pub fn release(&self) -> &Release {
        match self {
            News::Ready(release) | News::ByHand(release) => release,
        }
    }
}
