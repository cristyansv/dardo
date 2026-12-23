//! A moment on the clock of this computer, to the millisecond: as a person
//! reads it in a file, and as a number.

use std::fmt;
use std::mem;
use std::ops::Range;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const DAY: i64 = 24 * 60;

/// `2026-12-23T00:41:07.123+01:00`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Moment {
    text: String,
    /// Milliseconds since 1970.
    ms: i64,
}

impl Moment {
    pub fn now() -> Moment {
        SystemTime::now().into()
    }

    /// As 2026-12-23.
    pub fn day(&self) -> &str {
        &self.text[..10]
    }

    /// In seconds.
    pub fn since_1970(&self) -> f64 {
        self.ms as f64 / 1000.0
    }

    /// Milliseconds from `earlier` to this one.
    pub fn since(&self, earlier: &Moment) -> i64 {
        self.ms - earlier.ms
    }

    /// `shows`: what the clock here shows then, from the year to the second.
    fn shown(ms: i64, shows: [i64; 6]) -> Moment {
        let [year, month, day, hour, minute, second] = shows;
        let ahead = days(year, month, day) * DAY + hour * 60 + minute - ms.div_euclid(60_000);
        let sign = if ahead < 0 { '-' } else { '+' };
        let (hours, minutes) = (ahead.abs() / 60, ahead.abs() % 60);
        let ms_of_it = ms.rem_euclid(1000);
        let text = format!(
            "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{ms_of_it:03}{sign}{hours:02}:{minutes:02}"
        );
        Moment { text, ms }
    }
}

impl From<SystemTime> for Moment {
    fn from(moment: SystemTime) -> Moment {
        let since_1970 = moment.duration_since(UNIX_EPOCH).unwrap_or_default();
        Moment::shown(since_1970.as_millis() as i64, clock_here(since_1970.as_secs()))
    }
}

impl fmt::Display for Moment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

impl FromStr for Moment {
    type Err = String;

    fn from_str(text: &str) -> Result<Moment, String> {
        let number = |at: Range<usize>| text.get(at)?.parse::<i64>().ok();
        let ms = || {
            let minutes = days(number(0..4)?, number(5..7)?, number(8..10)?) * DAY + number(11..13)? * 60;
            let ahead = number(24..26)? * 60 + number(27..29)?;
            let ahead = if text.get(23..24)? == "-" { -ahead } else { ahead };
            Some((minutes + number(14..16)? - ahead) * 60_000 + number(17..19)? * 1000 + number(20..23)?)
        };
        let ms = ms().ok_or_else(|| format!("no moment: {text:?}"))?;
        Ok(Moment { text: text.into(), ms })
    }
}

impl TryFrom<String> for Moment {
    type Error = String;

    fn try_from(text: String) -> Result<Moment, String> {
        text.parse()
    }
}

impl From<Moment> for String {
    fn from(moment: Moment) -> String {
        moment.text
    }
}

/// Days since 1970. The years begin in March, so that the leap day is the last
/// one.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month > 2 { year } else { year - 1 };
    let month = (month + 9) % 12;
    let leaps = year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    365 * year + leaps + (153 * month + 2) / 5 + day - 719_469
}

fn clock_here(since_1970: u64) -> [i64; 6] {
    let moment = since_1970 as libc::time_t;
    // SAFETY: a date is numbers, and the name of its time zone where it has
    // one: zeros are good for both. The call fills it in and keeps nothing.
    let date = unsafe {
        let mut date: libc::tm = mem::zeroed();
        #[cfg(unix)]
        libc::localtime_r(&moment, &mut date);
        #[cfg(windows)]
        libc::localtime_s(&mut date, &moment);
        date
    };
    let (year, month) = (date.tm_year + 1900, date.tm_mon + 1);
    [year, month, date.tm_mday, date.tm_hour, date.tm_min, date.tm_sec].map(i64::from)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn after_1970(ms: u64) -> Moment {
        (UNIX_EPOCH + Duration::from_millis(ms)).into()
    }

    #[test]
    fn it_is_read_as_it_is_written_wherever_that_was() {
        for (text, ms) in [
            ("1970-01-01T00:00:00.000+00:00", 0),
            ("2026-12-23T00:41:07.123+01:00", 1_797_982_867_123),
            ("2026-12-22T20:11:07.123-03:30", 1_797_982_867_123),
            ("2024-02-29T23:59:59.999+00:00", 1_709_251_199_999),
            ("2024-03-01T05:30:00.000+05:30", 1_709_251_200_000),
        ] {
            let moment: Moment = text.parse().unwrap();
            assert_eq!((moment.ms, moment.to_string()), (ms, text.into()));
            assert_eq!(moment.since_1970(), ms as f64 / 1000.0);
        }
        for text in [
            "",
            "2026-12-23",
            "2026-12-23T00:41:07.123",
            "yesterday, at half past six in the evening",
        ] {
            assert!(text.parse::<Moment>().is_err(), "{text}");
        }
    }

    #[test]
    fn it_says_how_far_the_clock_is_from_the_one_in_greenwich() {
        const MS: i64 = 1_797_982_867_045;
        for (shows, text) in [
            ([2026, 12, 23, 0, 41, 7], "2026-12-23T00:41:07.045+01:00"),
            ([2026, 12, 22, 20, 11, 7], "2026-12-22T20:11:07.045-03:30"),
            ([2026, 12, 22, 23, 41, 7], "2026-12-22T23:41:07.045+00:00"),
        ] {
            let moment = Moment::shown(MS, shows);
            assert_eq!((moment.day(), moment.to_string()), (&text[..10], text.into()));
            assert_eq!(moment, text.parse().unwrap());
        }
    }

    #[test]
    fn it_knows_how_long_ago_another_one_was() {
        let (one, other) = (after_1970(1_797_982_867_123), after_1970(1_797_982_868_500));
        assert_eq!((other.since(&one), one.since(&other)), (1377, -1377));
    }

    /// Also where the clocks change in spring, and where the day does not begin
    /// when it does in Greenwich.
    #[cfg(target_os = "macos")]
    #[test]
    fn it_is_the_time_that_the_mac_shows() {
        // The hours around the end of 2026, and then the weeks of a year.
        let hours = (0..48).map(|hour| 1_798_675_200 + 3600 * hour);
        let weeks = (0..52).map(|week| 1_798_675_207 + 7 * 86_400 * week);
        for second in hours.chain(weeks) {
            let date = std::process::Command::new("/bin/date")
                .args(["-r", &second.to_string(), "+%Y-%m-%dT%H:%M:%S.045%z"])
                .output()
                .unwrap();
            let date = String::from_utf8(date.stdout).unwrap();
            let (hours, minutes) = date.trim().split_at(26);
            assert_eq!(after_1970(second * 1000 + 45).to_string(), format!("{hours}:{minutes}"));
        }
    }
}
