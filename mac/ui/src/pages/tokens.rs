//! How much the models have read and written today, in one quiet line.

use freefall_app::View;

use crate::clock::Day;
use crate::own::Own;
use crate::page::{Row, label};

/// `None`: nothing yet, or it was yesterday that somebody counted.
pub fn used_today(view: &View, own: &Own) -> Option<Row> {
    let (tokens, at) = view.tokens?;
    if tokens.input + tokens.output == 0 || own.clock.day(at) != Day::Today {
        return None;
    }
    let row = label("Tokens today").noted(format!("{} in · {} out", short(tokens.input), short(tokens.output)));
    Some(match tokens.cached {
        0 => row,
        cached => row.hinted(format!("{} of what it read came from the cache.", short(cached))),
    })
}

/// In two digits or three, whatever it is: 940, 4.1k, 12k, 1.2M.
fn short(count: u64) -> String {
    let (count, unit) = match count {
        0..1000 => return count.to_string(),
        // What rounds up to the next unit is said in it.
        1000..999_500 => (count as f64 / 1e3, "k"),
        _ => (count as f64 / 1e6, "M"),
    };
    let digits = usize::from(count < 9.95);
    let number = format!("{count:.digits$}");
    format!("{}{unit}", number.trim_end_matches(".0"))
}

#[cfg(test)]
mod tests {
    use freefall_protocol::brain::Tokens;

    use super::*;
    use crate::testing::samples::{NOW, own, ready};

    fn line(input: u64, cached: u64, output: u64, at: f64) -> Option<(String, String)> {
        let tokens = Tokens { input, cached, output };
        let view = View {
            tokens: Some((tokens, at)),
            ..ready()
        };
        let row = used_today(&view, &own())?;
        assert_eq!(row.words, "Tokens today");
        Some((row.note, row.tip))
    }

    #[test]
    fn it_says_what_went_in_and_out_and_more_under_the_pointer() {
        let all = line(1_234_000, 1_100_000, 34_000, NOW);
        let more = "1.1M of what it read came from the cache.";
        assert_eq!(all, Some(("1.2M in · 34k out".into(), more.into())));
        // Not every model tells them apart.
        let plain = line(4100, 0, 89, NOW);
        assert_eq!(plain, Some(("4.1k in · 89 out".into(), String::new())));
    }

    #[test]
    fn it_is_there_from_the_first_one_until_midnight() {
        assert!(used_today(&ready(), &own()).is_none(), "an older brain never says it");
        assert_eq!(line(0, 0, 0, NOW), None);
        // It is four minutes past three in the afternoon.
        let midnight = NOW - 15.0 * 3600.0 - 4.0 * 60.0;
        assert!(line(5, 0, 1, midnight).is_some());
        assert_eq!(line(5, 0, 1, midnight - 1.0), None);
    }

    #[test]
    fn numbers_are_short() {
        for (count, says) in [
            (0, "0"),
            (999, "999"),
            (1000, "1k"),
            (4140, "4.1k"),
            (9949, "9.9k"),
            (9950, "10k"),
            (12_345, "12k"),
            (999_499, "999k"),
            (999_500, "1M"),
            (1_234_000, "1.2M"),
            (20_000_000, "20M"),
            (123_456_789, "123M"),
        ] {
            assert_eq!(short(count), says);
        }
    }
}
