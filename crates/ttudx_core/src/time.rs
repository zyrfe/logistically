//! Game time. One unit is one second of game time; every subsystem is told the time and
//! decides for itself how finely to step.
use serde::{Deserialize, Serialize};
use std::fmt;
use std::ops::{Add, AddAssign, Sub};

/// Seconds since midnight on 1 January of the scenario's first year.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Default, Serialize, Deserialize)]
pub struct GameTime(pub i64);

/// A length of game time, in seconds.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Default, Serialize, Deserialize)]
pub struct Span(pub i64);

impl Span {
    pub const SECOND: Span = Span(1);
    pub const MINUTE: Span = Span(60);
    pub const HOUR: Span = Span(3600);
    pub const DAY: Span = Span(86_400);

    pub const fn seconds(n: i64) -> Span {
        Span(n)
    }
    pub const fn minutes(n: i64) -> Span {
        Span(n * 60)
    }
    pub const fn hours(n: i64) -> Span {
        Span(n * 3600)
    }
    pub const fn days(n: i64) -> Span {
        Span(n * 86_400)
    }
    pub fn as_hours(self) -> f64 {
        self.0 as f64 / 3600.0
    }
    pub fn as_days(self) -> f64 {
        self.0 as f64 / 86_400.0
    }
}

impl Add<Span> for GameTime {
    type Output = GameTime;
    fn add(self, rhs: Span) -> GameTime {
        GameTime(self.0 + rhs.0)
    }
}

impl AddAssign<Span> for GameTime {
    fn add_assign(&mut self, rhs: Span) {
        self.0 += rhs.0;
    }
}

impl Sub for GameTime {
    type Output = Span;
    fn sub(self, rhs: GameTime) -> Span {
        Span(self.0 - rhs.0)
    }
}

impl Add for Span {
    type Output = Span;
    fn add(self, rhs: Span) -> Span {
        Span(self.0 + rhs.0)
    }
}

/// A calendar date and time of day.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Date {
    pub year: i32,
    /// 1 to 12.
    pub month: u32,
    /// 1 to 31.
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

impl Date {
    pub fn month_name(&self) -> &'static str {
        [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ][(self.month - 1) as usize]
    }
}

/// The day, as `3 Mar 1870`.
impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}", self.day, self.month_name(), self.year)
    }
}

/// Turns game time into dates. The year a scenario starts in is the scenario's choice.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Calendar {
    pub start_year: i32,
}

impl Calendar {
    pub fn new(start_year: i32) -> Self {
        Self { start_year }
    }

    pub fn date(&self, time: GameTime) -> Date {
        let days = time.0.div_euclid(86_400);
        let second = time.0.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days + days_from_civil(self.start_year, 1, 1));
        Date {
            year,
            month,
            day,
            hour: (second / 3600) as u32,
            minute: (second % 3600 / 60) as u32,
        }
    }

    /// Midnight on the first day of the month `time` falls in.
    pub fn month_start(&self, time: GameTime) -> GameTime {
        let date = self.date(time);
        let midnight = GameTime(time.0 - time.0.rem_euclid(86_400));
        midnight + Span::days(1 - i64::from(date.day))
    }

    /// Midnight on the first day of the month after the one `time` falls in.
    pub fn next_month_start(&self, time: GameTime) -> GameTime {
        let date = self.date(time);
        self.month_start(time) + Span::days(days_in_month(date.year, date.month))
    }

    /// Whole years since the scenario began, with the part-year as a fraction.
    pub fn years_elapsed(&self, time: GameTime) -> f64 {
        time.0 as f64 / (365.2425 * 86_400.0)
    }
}

/// Days in a month of the Gregorian calendar; `month` is 1 to 12.
pub fn days_in_month(year: i32, month: u32) -> i64 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 31,
    }
}

/// Days since 1970-01-01 for a Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(if month <= 2 { year - 1 } else { year });
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_calendar_starts_on_new_years_day() {
        let calendar = Calendar::new(1870);
        let date = calendar.date(GameTime(0));
        assert_eq!((date.year, date.month, date.day, date.hour), (1870, 1, 1, 0));
    }

    #[test]
    fn leap_years_are_honoured() {
        let calendar = Calendar::new(1872);
        let date = calendar.date(GameTime(0) + Span::days(59));
        assert_eq!((date.month, date.day), (2, 29));
        // 1900 was not a leap year.
        let calendar = Calendar::new(1900);
        let date = calendar.date(GameTime(0) + Span::days(59));
        assert_eq!((date.month, date.day), (3, 1));
    }

    #[test]
    fn months_start_and_end_on_the_first() {
        let calendar = Calendar::new(1872);
        let mid_feb = GameTime(0) + Span::days(40) + Span::hours(7);
        assert_eq!(calendar.month_start(mid_feb), GameTime(0) + Span::days(31));
        // 1872 was a leap year, so March begins 29 days after February does.
        assert_eq!(calendar.next_month_start(mid_feb), GameTime(0) + Span::days(60));
        assert_eq!(calendar.next_month_start(GameTime(0)), GameTime(0) + Span::days(31));
        assert_eq!(days_in_month(1900, 2), 28);
    }

    #[test]
    fn a_date_prints_day_month_and_year() {
        let calendar = Calendar::new(1870);
        assert_eq!(calendar.date(GameTime(0) + Span::days(61)).to_string(), "3 Mar 1870");
    }

    #[test]
    fn time_of_day_is_read_back() {
        let calendar = Calendar::new(1870);
        let date = calendar.date(GameTime(0) + Span::days(400) + Span::hours(13) + Span::minutes(7));
        assert_eq!((date.year, date.month, date.day), (1871, 2, 5));
        assert_eq!((date.hour, date.minute), (13, 7));
    }
}
