//! What they can say to stop something is of no use to them in another
//! language.

use freefall_text::tongue::Tongue;

/// How to stop what is about to happen. `is_heard`: they can say it.
pub fn stops(tongue: Tongue, is_heard: bool) -> &'static str {
    tongue.pick(match is_heard {
        true => ["Say “cancel” to stop", "Di “cancela” para cancelar"],
        false => ["Press Esc to stop", "Pulsa Esc para cancelar"],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_not_heard_has_a_key() {
        assert_eq!(stops(Tongue::Spanish, true), "Di “cancela” para cancelar");
        assert_eq!(stops(Tongue::Spanish, false), "Pulsa Esc para cancelar");
        assert_eq!(stops(Tongue::English, true), "Say “cancel” to stop");
        assert_eq!(stops(Tongue::English, false), "Press Esc to stop");
    }
}
