//! The app keeps itself up to date. It looks for a newer version on its own
//! page on GitHub, gets it, and takes only one that the author of this one
//! signed.
#![cfg(target_os = "macos")]

mod folder;
mod github;
mod package;
mod release;
mod rhythm;
mod signer;
mod this_mac;
mod tool;
mod updater;
mod version;

use futures_util::stream::LocalBoxStream;

pub use release::{Release, Releases};
pub use signer::Signer;
pub use this_mac::{Mac, ThisMac};
pub use updater::{Setting, Updater};
pub use version::Version;

/// Newer versions of the app that runs.
pub trait Updates {
    /// It looks for as long as somebody listens. What there is comes again and
    /// again, until something else is so.
    fn news(&self) -> LocalBoxStream<'static, News>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// It is here, and right.
    Ready(Release),
}

impl News {
    pub fn release(&self) -> &Release {
        match self {
            News::Ready(release) => release,
        }
    }
}
