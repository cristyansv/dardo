//! Which version runs, and what is known of a newer one.

use freefall_app::{Update, View};

/// All in one: this version, and that it is the last one, or else the newer
/// one. That nobody could look is not worth a word here.
pub fn in_short(view: &View) -> String {
    match &view.update {
        None | Some(Update::NoAnswer) => view.version.into(),
        Some(Update::UpToDate) => format!("{}, {}", view.version, news(view).to_lowercase()),
        Some(Update::Coming(_) | Update::Out(_)) => news(view),
    }
}

/// To go on after the version. Nothing until somebody has looked.
pub fn news(view: &View) -> String {
    match &view.update {
        None => String::new(),
        Some(Update::UpToDate) => "Up to date".into(),
        Some(Update::Coming(release)) => format!("Updating to {}", release.version),
        Some(Update::Out(release)) => format!("{} is out", release.version),
        Some(Update::NoAnswer) => "Could not check for updates".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::samples::{ready, release, with_news};

    #[test]
    fn it_is_this_one_until_there_is_a_newer_one() {
        let says = |view: &View| [in_short(view), news(view)];
        assert_eq!(says(&ready()), ["1.2.3", ""], "nobody has looked yet");
        for (update, short, long) in [
            (Update::UpToDate, "1.2.3, up to date", "Up to date"),
            (Update::Coming(release()), "Updating to 9.0.1", "Updating to 9.0.1"),
            (Update::Out(release()), "9.0.1 is out", "9.0.1 is out"),
            (Update::NoAnswer, "1.2.3", "Could not check for updates"),
        ] {
            assert_eq!(says(&with_news(update)), [short, long]);
        }
    }
}
