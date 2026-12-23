//! How much the models have read and written today, and about what that would
//! cost, in one quiet line.

use freefall_app::{Sharing, View};
use freefall_protocol::brain::Tokens;

use crate::clock::Day;
use crate::own::Own;
use crate::page::{Row, label};

/// `None`: nothing yet, or it was yesterday that somebody counted.
pub fn used_today(view: &View, own: &Own) -> Option<Row> {
    let (tokens, at) = view.tokens?;
    if tokens.input + tokens.output == 0 || own.clock.day(at) != Day::Today {
        return None;
    }
    let mut says = format!("{} in, {} out", short(tokens.input), short(tokens.output));
    let mut more = vec![];
    if tokens.cached > 0 {
        more.push(format!("{} of what it read came from the cache.", short(tokens.cached)));
    }
    if let Some(cost) = cost(&tokens) {
        says += &format!(", about {cost}");
        more.push(match view.sharing.as_ref().is_some_and(Sharing::is_on_their_plan) {
            true => "At API prices. Your plan covers it.".into(),
            false => "At API prices.".into(),
        });
    }
    Some(label("Tokens today").noted(says).hinted(more.join("\n")))
}

/// `None`: less than a cent, or nobody knows what some of it costs.
fn cost(tokens: &Tokens) -> Option<String> {
    let dollars = tokens.microdollars as f64 / 1e6;
    // What rounds up to ten dollars is said as those are.
    let digits = if dollars < 9.995 { 2 } else { 0 };
    let is_known = tokens.unpriced == 0 && dollars >= 0.01;
    is_known.then(|| format!("${dollars:.digits$}"))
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
    use freefall_kernel::Config;

    use super::*;
    use crate::testing::samples::{NOW, own, ready};

    const USED: Tokens = Tokens {
        input: 1_234_000,
        cached: 1_100_000,
        output: 34_000,
        microdollars: 986_000,
        unpriced: 0,
    };

    /// What it says, and under the pointer.
    fn line(tokens: Tokens, at: f64, view: View) -> Option<(String, String)> {
        let view = View {
            tokens: Some((tokens, at)),
            ..view
        };
        let row = used_today(&view, &own())?;
        assert_eq!(row.words, "Tokens today");
        Some((row.note, row.tip))
    }

    #[test]
    fn it_says_what_went_in_and_out_and_what_that_would_cost() {
        let (note, tip) = line(USED, NOW, ready()).unwrap();
        assert_eq!(note, "1.2M in, 34k out, about $0.99");
        assert_eq!(
            tip,
            "1.1M of what it read came from the cache.\nAt API prices. Your plan covers it."
        );
        // Not every model tells what came from a cache, and not all have a price.
        let plain = Tokens {
            cached: 0,
            unpriced: 1,
            ..USED
        };
        let plain = line(plain, NOW, ready());
        assert_eq!(plain, Some(("1.2M in, 34k out".into(), String::new())));
    }

    #[test]
    fn who_has_a_key_pays_for_it() {
        let config = Config {
            provider: "anthropic:claude-haiku-5-5".into(),
            ..Config::default()
        };
        let view = View {
            sharing: Some(Sharing::of(&config, false)),
            ..ready()
        };
        let tokens = Tokens { cached: 0, ..USED };
        assert_eq!(line(tokens, NOW, view).unwrap().1, "At API prices.");
    }

    #[test]
    fn it_is_there_from_the_first_one_until_midnight() {
        assert!(used_today(&ready(), &own()).is_none(), "an older brain never says it");
        assert_eq!(line(Tokens::default(), NOW, ready()), None);
        // It is four minutes past three in the afternoon.
        let midnight = NOW - 15.0 * 3600.0 - 4.0 * 60.0;
        assert!(line(USED, midnight, ready()).is_some());
        assert_eq!(line(USED, midnight - 1.0, ready()), None);
    }

    #[test]
    fn money_has_cents_as_long_as_they_matter() {
        for (microdollars, says) in [
            (0, None),
            (9_999, None),
            (10_000, Some("$0.01")),
            (2_099_000, Some("$2.10")),
            (9_994_000, Some("$9.99")),
            (9_995_000, Some("$10")),
            (12_400_000, Some("$12")),
            (1_234_567_890, Some("$1235")),
        ] {
            let tokens = Tokens { microdollars, ..USED };
            assert_eq!(cost(&tokens).as_deref(), says, "{microdollars}");
        }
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
