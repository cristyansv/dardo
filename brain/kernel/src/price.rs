//! What a request costs at the prices of the API, whoever pays for it.

/// What a model reads for one request, by how it is priced.
#[derive(Debug, Clone, Copy, Default)]
pub struct Read {
    pub new: u64,
    /// New, and kept for five minutes.
    pub five_minutes: u64,
    /// New, and kept for an hour.
    pub hour: u64,
    /// Kept of an earlier request.
    pub cached: u64,
}

/// In billionths of a dollar.
#[derive(Debug, Clone, Copy)]
pub struct Price {
    /// All that was read.
    input: u64,
    /// Each token that is written.
    output: u64,
}

impl Price {
    /// `None`: nobody here knows the prices of this model.
    pub fn of(model: &str, read: Read) -> Option<Price> {
        let Read {
            new,
            five_minutes,
            hour,
            cached,
        } = read;
        let read = [new, five_minutes, hour, cached];
        // What a token of each costs, and then one of output: 2000 are two dollars
        // for a million. platform.claude.com, "Pricing", on 23 December 2026.
        let [prices @ .., output] = match model {
            "claude-sonnet-5-6" => [2000, 2500, 4000, 100, 10_000],
            "claude-opus-5-6" => [4000, 5000, 8000, 200, 20_000],
            "claude-haiku-5-5" if sum(read) <= 100_000 => [100, 125, 200, 10, 500],
            "claude-haiku-5-5" => [500, 625, 1000, 50, 2500],
            _ => return None,
        };
        let each = read.into_iter().zip(prices);
        let input = sum(each.map(|(tokens, price)| tokens.saturating_mul(price)));
        Some(Price { input, output })
    }

    /// With so many tokens of output, in millionths of a dollar.
    pub fn microdollars(self, output: u64) -> u64 {
        let all = [self.input, self.output.saturating_mul(output), 500];
        sum(all) / 1000
    }
}

fn sum(all: impl IntoIterator<Item = u64>) -> u64 {
    all.into_iter().fold(0, u64::saturating_add)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MILLION: u64 = 1_000_000;

    fn cost(model: &str, read: Read, output: u64) -> Option<u64> {
        Price::of(model, read).map(|price| price.microdollars(output))
    }

    /// Three requests of Claude Code, which says itself what each would cost:
    /// 0.0237977, 0.0296674 and 0.00042997 dollars.
    #[test]
    fn it_is_what_claude_code_says() {
        for (model, hour, cached, output, says) in [
            ("claude-sonnet-5-6", 2085, 1037, 1535, 23_798),
            ("claude-opus-5-6", 2074, 1037, 643, 29_667),
            ("claude-haiku-5-5", 437, 2687, 631, 430),
        ] {
            let read = Read {
                new: 2,
                hour,
                cached,
                ..Read::default()
            };
            assert_eq!(cost(model, read, output), Some(says), "{model}");
        }
    }

    #[test]
    fn what_is_kept_for_five_minutes_costs_less_than_for_an_hour() {
        let (five_minutes, hour) = (
            Read {
                five_minutes: MILLION,
                ..Read::default()
            },
            Read {
                hour: MILLION,
                ..Read::default()
            },
        );
        for (model, less, more) in [
            ("claude-sonnet-5-6", 2_500_000, 4_000_000),
            ("claude-opus-5-6", 5_000_000, 8_000_000),
            ("claude-haiku-5-5", 625_000, 1_000_000),
        ] {
            assert_eq!(cost(model, five_minutes, 0), Some(less), "{model}");
            assert_eq!(cost(model, hour, 0), Some(more), "{model}");
        }
    }

    /// Everything that it reads counts for that, also what it had kept.
    #[test]
    fn a_long_request_to_haiku_costs_five_times_as_much() {
        let with = |cached| Read {
            new: 40_000,
            five_minutes: 20_000,
            hour: 10_000,
            cached,
        };
        assert_eq!(cost("claude-haiku-5-5", with(30_000), 1000), Some(9300));
        assert_eq!(cost("claude-haiku-5-5", with(30_001), 1000), Some(46_500));
        let long = Read {
            new: MILLION,
            ..Read::default()
        };
        assert_eq!(cost("claude-sonnet-5-6", long, 0), Some(2_000_000), "of others not");
    }

    #[test]
    fn of_other_models_nobody_knows_it() {
        for model in ["claude-sonnet-5", "claude-sonnet-5-60", "gpt-6-luna", ""] {
            assert_eq!(cost(model, Read::default(), 1), None, "{model}");
        }
    }

    /// The counts come from a server.
    #[test]
    fn no_count_is_too_high_for_it() {
        let read = Read {
            new: u64::MAX,
            cached: u64::MAX,
            ..Read::default()
        };
        assert_eq!(cost("claude-opus-5-6", read, u64::MAX), Some(u64::MAX / 1000));
    }
}
