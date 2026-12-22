//! Times in words, for whoever looks at them now.

const DAY: f64 = 86_400.0;
const WEEKDAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// All in seconds since 1970.
#[derive(Clone, Copy)]
pub struct Clock {
    pub now: f64,
    /// What a clock on the wall here shows more than one in Greenwich, at a
    /// moment.
    pub offset: fn(f64) -> f64,
    /// The user reads 3 in the afternoon as "3:00 PM".
    pub is_twelve_hours: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Day {
    Today,
    Yesterday,
    Earlier,
}

impl Clock {
    pub fn day(&self, then: f64) -> Day {
        match self.date(self.now) - self.date(then) {
            ..=0 => Day::Today,
            1 => Day::Yesterday,
            _ => Day::Earlier,
        }
    }

    pub fn day_name(&self, then: f64) -> String {
        match self.day(then) {
            Day::Today => "Today".into(),
            Day::Yesterday => "Yesterday".into(),
            Day::Earlier => day_and_month(self.date(then)),
        }
    }

    pub fn time(&self, then: f64) -> String {
        let minutes = (self.here(then).rem_euclid(DAY) / 60.0) as u32;
        let (hour, minute) = (minutes / 60, minutes % 60);
        match self.is_twelve_hours {
            true => {
                let half = if hour < 12 { "AM" } else { "PM" };
                format!("{}:{minute:02} {half}", (hour + 11) % 12 + 1)
            }
            false => format!("{hour}:{minute:02}"),
        }
    }

    /// Short enough for the end of a line.
    pub fn ago(&self, then: f64) -> String {
        let seconds = self.now - then;
        if seconds < 60.0 {
            "now".into()
        } else if seconds < 3600.0 {
            format!("{:.0} min", (seconds / 60.0).floor())
        } else if seconds < DAY {
            format!("{:.0} h", (seconds / 3600.0).floor())
        } else if seconds < 6.0 * DAY {
            WEEKDAYS[self.date(then).rem_euclid(7) as usize].into()
        } else {
            day_and_month(self.date(then))
        }
    }

    fn here(&self, then: f64) -> f64 {
        then + (self.offset)(then)
    }

    /// In days since 1970.
    fn date(&self, then: f64) -> i64 {
        self.here(then).div_euclid(DAY) as i64
    }
}

/// How long something was.
pub fn took(seconds: f64) -> String {
    // What rounds up to the next unit is said in it.
    if seconds < 9.95 {
        format!("{seconds:.1} s")
    } else if seconds < 59.5 {
        format!("{seconds:.0} s")
    } else if seconds < 3570.0 {
        format!("{:.0} min", seconds / 60.0)
    } else {
        format!("{:.0} h", seconds / 3600.0)
    }
}

/// Counted in years that begin in March, so the leap day is the last one.
fn day_and_month(date: i64) -> String {
    const FOUR_CENTURIES: i64 = 146_097;
    let day = (date + 719_468).rem_euclid(FOUR_CENTURIES);
    let year = (day - day / 1460 + day / 36_524 - day / (FOUR_CENTURIES - 1)) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    format!("{day} {}", MONTHS[(month as usize + 2) % 12])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tuesday, 22 December 2026, 15:04 in Greenwich.
    const NOW: f64 = 1_797_951_840.0;
    const HOUR: f64 = 3600.0;

    fn madrid() -> Clock {
        Clock {
            now: NOW,
            offset: |_| HOUR,
            is_twelve_hours: false,
        }
    }

    #[test]
    fn a_day_ends_at_midnight_where_the_user_is() {
        let clock = madrid();
        assert_eq!(clock.time(NOW), "16:04");
        let midnight = NOW - 16.0 * HOUR - 4.0 * 60.0;
        assert_eq!(clock.day(midnight), Day::Today);
        assert_eq!(clock.day(midnight - 1.0), Day::Yesterday);
        assert_eq!(clock.day(midnight - DAY - 1.0), Day::Earlier);
        assert_eq!(clock.day_name(midnight - 1.0), "Yesterday");
        assert_eq!(clock.day_name(midnight - DAY - 1.0), "20 Dec");
        // A clock that was put right since then.
        assert_eq!(clock.day(NOW + 5.0), Day::Today);
    }

    #[test]
    fn a_day_of_another_season_has_its_own_offset() {
        let new_york = Clock {
            now: NOW,
            offset: |then| {
                if then > 1_793_500_000.0 {
                    -5.0 * HOUR
                } else {
                    -4.0 * HOUR
                }
            },
            is_twelve_hours: true,
        };
        assert_eq!(new_york.time(NOW), "10:04 AM");
        assert_eq!(new_york.time(1_782_057_600.0), "12:00 PM");
        assert_eq!(new_york.day_name(1_782_057_600.0), "21 Jun");
    }

    #[test]
    fn how_long_ago_fits_at_the_end_of_a_line() {
        let clock = madrid();
        for (seconds, words) in [
            (5.0, "now"),
            (60.0, "1 min"),
            (3599.0, "59 min"),
            (2.5 * HOUR, "2 h"),
            (30.0 * HOUR, "Mon"),
            (5.0 * DAY, "Thu"),
            (7.0 * DAY, "15 Dec"),
        ] {
            assert_eq!(clock.ago(NOW - seconds), words, "{seconds}");
        }
    }

    #[test]
    fn how_long_it_was() {
        for (seconds, words) in [
            (0.44, "0.4 s"),
            (9.94, "9.9 s"),
            (9.96, "10 s"),
            (59.7, "1 min"),
            (95.0, "2 min"),
            (3580.0, "1 h"),
            (7400.0, "2 h"),
        ] {
            assert_eq!(took(seconds), words, "{seconds}");
        }
    }

    #[test]
    fn every_day_has_its_date() {
        for (date, words) in [
            (0, "1 Jan"),
            (59, "1 Mar"),
            (19_782, "29 Feb"),
            (19_783, "1 Mar"),
            (20_088, "31 Dec"),
        ] {
            assert_eq!(day_and_month(date), words);
        }
    }
}
