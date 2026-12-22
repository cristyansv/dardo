//! Which version runs, and what is known of a newer one.

use freefall_app::Update;

/// Of all of the program: its one number.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where there is room for one thing: this version, unless there is a newer
/// one.
pub fn in_short(update: Option<&Update>) -> String {
    let newer = update.filter(|update| update.release().is_some());
    newer.map_or_else(|| VERSION.into(), |newer| news(Some(newer)))
}

/// To go on after the version. Nothing until somebody has looked.
pub fn news(update: Option<&Update>) -> String {
    match update {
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
    use crate::testing::samples::release;

    #[test]
    fn in_short_it_is_this_one_until_there_is_a_newer_one() {
        assert_eq!(VERSION.split('.').count(), 3);
        for nothing_newer in [None, Some(Update::UpToDate), Some(Update::NoAnswer)] {
            assert_eq!(in_short(nothing_newer.as_ref()), VERSION);
        }
        assert_eq!(in_short(Some(&Update::Coming(release()))), "Updating to 9.0.1");
        assert_eq!(in_short(Some(&Update::Out(release()))), "9.0.1 is out");
    }

    #[test]
    fn next_to_the_version_it_is_all_that_is_known() {
        for (update, says) in [
            (None, ""),
            (Some(Update::UpToDate), "Up to date"),
            (Some(Update::Coming(release())), "Updating to 9.0.1"),
            (Some(Update::Out(release())), "9.0.1 is out"),
            (Some(Update::NoAnswer), "Could not check for updates"),
        ] {
            assert_eq!(news(update.as_ref()), says);
        }
    }
}
