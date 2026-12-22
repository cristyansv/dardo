//! Numbers as models write them: `12`, `-3`, `12.5`.

use std::sync::LazyLock;

use freefall_text::pattern::Pattern;
use freefall_text::text::{float, round};

pub(crate) const NUMBER: &str = r"-?\d+(?:\.\d+)?";
static PATTERN: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(NUMBER));

/// The nearest whole number, when it is one that a screen can have.
pub(crate) fn number(text: &str) -> Option<i64> {
    let number = PATTERN.is_whole(text).then(|| float(text))??;
    let is_sane = (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&number);
    is_sane.then(|| round(number))
}

/// It begins with one, as `12,` does.
pub(crate) fn begins_with_number(text: &str) -> bool {
    PATTERN.at_start(text).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_whole_and_fits() {
        for (text, expected) in [
            ("12", Some(12)),
            ("-3", Some(-3)),
            ("12.5", Some(12)),
            ("13.5", Some(14)),
            ("\u{663}", Some(3)),
            ("2147483647", Some(2_147_483_647)),
            ("2147483648", None),
            ("1e5", None),
            ("+1", None),
            ("12,", None),
            ("", None),
        ] {
            assert_eq!(number(text), expected, "{text}");
        }
        assert!(begins_with_number("12,") && !begins_with_number("a1"));
    }
}
