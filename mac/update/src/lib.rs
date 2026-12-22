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
#[cfg(feature = "testing")]
pub mod testing;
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
    /// This version, when it has just taken the place of another. It is said
    /// once, and what the other one needed goes.
    fn arrived(&self) -> Option<Version>;

    /// It looks for as long as somebody listens, and tells every few seconds
    /// what it knows. It never ends.
    fn news(&self) -> LocalBoxStream<'static, Update>;

    /// Somebody wants to know: it looks at once, if it has not just done so.
    /// What comes of it is among the news.
    fn look_now(&self);

    /// Puts the one that is coming in the place of this app, and opens it once
    /// this program is gone. False: everything is as it was, and it may still
    /// be on its way.
    fn install(&self) -> LocalBoxFuture<'static, bool>;
}

/// What is known of newer versions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// There is none for this Mac.
    UpToDate,
    /// It is being fetched, or waits until nobody would notice.
    Coming(Release),
    /// This app cannot write where it is: the user has to get it.
    Out(Release),
    /// GitHub did not answer, as without a network. It is asked again.
    NoAnswer,
}

impl Update {
    /// The newer version, if there is one.
    pub fn release(&self) -> Option<&Release> {
        match self {
            Update::Coming(release) | Update::Out(release) => Some(release),
            Update::UpToDate | Update::NoAnswer => None,
        }
    }
}
