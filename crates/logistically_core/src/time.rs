//! Game time. One unit is one second of game time; every subsystem is told the time and
//! decides for itself how finely to step.
use serde::{Deserialize, Serialize};
use std::fmt;
use std::ops::{Add, AddAssign, Sub};

/// Seconds since midnight on the day the scenario begins: 1 January of its first year
/// unless its [`Calendar`] says otherwise.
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

/// A day of the week.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Weekday {
    Sunday,
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
}

impl Weekday {
    pub const ALL: [Weekday; 7] = [
        Weekday::Sunday,
        Weekday::Monday,
        Weekday::Tuesday,
        Weekday::Wednesday,
        Weekday::Thursday,
        Weekday::Friday,
        Weekday::Saturday,
    ];

    /// 0 for Sunday to 6 for Saturday.
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][self.index()]
    }
}

/// A set of days of the week, for anything that happens on some days and not others.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct Weekdays(u8);

impl Weekdays {
    pub const NONE: Weekdays = Weekdays(0);
    pub const EVERY_DAY: Weekdays = Weekdays(0b111_1111);
    /// Monday to Saturday: the working week of the nineteenth century.
    pub const SIX_DAYS: Weekdays = Weekdays(0b111_1110);
    /// Monday to Friday.
    pub const FIVE_DAYS: Weekdays = Weekdays(0b011_1110);

    pub fn of(days: &[Weekday]) -> Weekdays {
        Weekdays(days.iter().fold(0, |set, day| set | 1 << day.index()))
    }

    pub fn contains(self, day: Weekday) -> bool {
        self.0 & (1 << day.index()) != 0
    }

    pub fn with(self, day: Weekday) -> Weekdays {
        Weekdays(self.0 | 1 << day.index())
    }

    pub fn without(self, day: Weekday) -> Weekdays {
        Weekdays(self.0 & !(1 << day.index()))
    }

    /// How many days of the week are in the set.
    pub fn count(self) -> u32 {
        self.0.count_ones()
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn days(self) -> impl Iterator<Item = Weekday> {
        Weekday::ALL.into_iter().filter(move |day| self.contains(*day))
    }
}

/// A time of day, in seconds since midnight: what a clock on a station wall shows.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Default, Serialize, Deserialize)]
pub struct TimeOfDay(pub u32);

impl TimeOfDay {
    pub const MIDNIGHT: TimeOfDay = TimeOfDay(0);
    pub const NOON: TimeOfDay = TimeOfDay(12 * 3600);

    /// `hour` 0 to 23 and `minute` 0 to 59; anything past midnight wraps round.
    pub const fn hm(hour: u32, minute: u32) -> TimeOfDay {
        TimeOfDay((hour * 3600 + minute * 60) % 86_400)
    }

    pub fn hour(self) -> u32 {
        self.0 / 3600
    }

    pub fn minute(self) -> u32 {
        self.0 % 3600 / 60
    }

    /// Hours since midnight, with the part-hour as a fraction.
    pub fn as_hours(self) -> f64 {
        f64::from(self.0) / 3600.0
    }

    /// Whether this time falls in a stretch that starts at `from` and lasts `length`,
    /// which may run past midnight.
    pub fn within(self, from: TimeOfDay, length: Span) -> bool {
        let since = (i64::from(self.0) - i64::from(from.0)).rem_euclid(86_400);
        since < length.0
    }
}

/// The time on a 24-hour clock, as `07:05`.
impl fmt::Display for TimeOfDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.hour(), self.minute())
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
    pub weekday: Weekday,
    /// 1 on 1 January, to 365 or 366.
    pub day_of_year: u32,
}

impl Date {
    pub fn time_of_day(&self) -> TimeOfDay {
        TimeOfDay::hm(self.hour, self.minute)
    }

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
    /// Days after 1 January of that year on which game time begins: nothing for a game
    /// that starts on New Year's Day.
    #[serde(default)]
    pub start_day: i64,
}

impl Calendar {
    /// A calendar whose time begins at midnight on 1 January.
    pub fn new(start_year: i32) -> Self {
        Self { start_year, start_day: 0 }
    }

    /// A calendar whose time begins at midnight on the given day: `month` 1 to 12 and
    /// `day` from 1.
    pub fn starting(year: i32, month: u32, day: u32) -> Self {
        Self {
            start_year: year,
            start_day: days_from_civil(year, month, day) - days_from_civil(year, 1, 1),
        }
    }

    pub fn date(&self, time: GameTime) -> Date {
        let days = time.0.div_euclid(86_400);
        let second = time.0.rem_euclid(86_400);
        let since_1970 = days + days_from_civil(self.start_year, 1, 1) + self.start_day;
        let (year, month, day) = civil_from_days(since_1970);
        Date {
            year,
            month,
            day,
            hour: (second / 3600) as u32,
            minute: (second % 3600 / 60) as u32,
            // 1 January 1970 was a Thursday.
            weekday: Weekday::ALL[(since_1970 + 4).rem_euclid(7) as usize],
            day_of_year: (since_1970 - days_from_civil(year, 1, 1) + 1) as u32,
        }
    }

    pub fn weekday(&self, time: GameTime) -> Weekday {
        self.date(time).weekday
    }

    /// What a clock shows at `time`.
    pub fn time_of_day(&self, time: GameTime) -> TimeOfDay {
        TimeOfDay(time.0.rem_euclid(86_400) as u32)
    }

    /// Midnight at the start of the day `time` falls in.
    pub fn midnight(&self, time: GameTime) -> GameTime {
        GameTime(time.0 - time.0.rem_euclid(86_400))
    }

    /// The first moment at or after `time` when a clock shows `at`.
    pub fn next_at(&self, time: GameTime, at: TimeOfDay) -> GameTime {
        let today = self.midnight(time) + Span(i64::from(at.0));
        if today >= time { today } else { today + Span::DAY }
    }

    /// The first moment at or after `time` when a clock shows `at` on one of `days`, or
    /// nothing if `days` is empty.
    pub fn next_on(&self, time: GameTime, days: Weekdays, at: TimeOfDay) -> Option<GameTime> {
        if days.is_empty() {
            return None;
        }
        let mut next = self.next_at(time, at);
        while !days.contains(self.weekday(next)) {
            next += Span::DAY;
        }
        Some(next)
    }

    /// How far through the year `time` is, from 0 at the start of 1 January up to 1.
    pub fn year_fraction(&self, time: GameTime) -> f64 {
        let date = self.date(time);
        let length = if days_in_month(date.year, 2) == 29 { 366.0 } else { 365.0 };
        let second = time.0.rem_euclid(86_400) as f64;
        (f64::from(date.day_of_year - 1) + second / 86_400.0) / length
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
    fn a_game_may_begin_in_spring() {
        let calendar = Calendar::starting(1870, 4, 1);
        let date = calendar.date(GameTime(0));
        assert_eq!((date.year, date.month, date.day), (1870, 4, 1));
        // 1 April 1870 was a Friday, the 91st day of the year.
        assert_eq!((date.weekday, date.day_of_year), (Weekday::Friday, 91));
        assert_eq!(calendar.next_month_start(GameTime(0)), GameTime(0) + Span::days(30));
        assert_eq!(calendar.date(GameTime(0) + Span::days(275)).to_string(), "1 Jan 1871");
        assert_eq!(Calendar::starting(1870, 1, 1), Calendar::new(1870));
    }

    #[test]
    fn the_first_of_january_1870_was_a_saturday() {
        let calendar = Calendar::new(1870);
        assert_eq!(calendar.weekday(GameTime(0)), Weekday::Saturday);
        assert_eq!(calendar.weekday(GameTime(0) + Span::days(2)), Weekday::Monday);
        // 4 July 1876 was a Tuesday.
        let calendar = Calendar::new(1876);
        let fourth = GameTime(0) + Span::days(31 + 29 + 31 + 30 + 31 + 30 + 3);
        let date = calendar.date(fourth);
        assert_eq!((date.month, date.day, date.weekday), (7, 4, Weekday::Tuesday));
        assert_eq!(date.day_of_year, 186);
    }

    #[test]
    fn the_next_departure_is_found_by_clock_and_by_day() {
        let calendar = Calendar::new(1870);
        let start = GameTime(0) + Span::hours(9);
        let seven = TimeOfDay::hm(7, 0);
        // Seven has gone by on Saturday, so the next is Sunday's.
        assert_eq!(calendar.next_at(start, seven), GameTime(0) + Span::days(1) + Span::hours(7));
        assert_eq!(calendar.next_at(start, TimeOfDay::hm(9, 0)), start);
        // On working days only, it is Monday's.
        assert_eq!(
            calendar.next_on(start, Weekdays::SIX_DAYS, seven),
            Some(GameTime(0) + Span::days(2) + Span::hours(7))
        );
        assert_eq!(calendar.next_on(start, Weekdays::NONE, seven), None);
        assert_eq!(calendar.time_of_day(start).to_string(), "09:00");
        assert_eq!(calendar.midnight(start), GameTime(0));
    }

    #[test]
    fn sets_of_weekdays_hold_what_they_are_given() {
        let days = Weekdays::of(&[Weekday::Monday, Weekday::Thursday]);
        assert!(days.contains(Weekday::Monday) && !days.contains(Weekday::Sunday));
        assert_eq!(days.count(), 2);
        assert_eq!(Weekdays::SIX_DAYS.count(), 6);
        assert!(!Weekdays::SIX_DAYS.contains(Weekday::Sunday));
        assert_eq!(Weekdays::FIVE_DAYS.days().last(), Some(Weekday::Friday));
        assert_eq!(days.with(Weekday::Sunday).without(Weekday::Monday).days().next(), Some(Weekday::Sunday));
    }

    #[test]
    fn a_shift_may_run_past_midnight() {
        let night = TimeOfDay::hm(22, 0);
        assert!(TimeOfDay::hm(23, 30).within(night, Span::hours(8)));
        assert!(TimeOfDay::hm(5, 59).within(night, Span::hours(8)));
        assert!(!TimeOfDay::hm(6, 0).within(night, Span::hours(8)));
        assert!(!TimeOfDay::hm(12, 0).within(night, Span::hours(8)));
    }

    #[test]
    fn the_year_fraction_runs_from_nothing_to_one() {
        let calendar = Calendar::new(1870);
        assert_eq!(calendar.year_fraction(GameTime(0)), 0.0);
        let midsummer = calendar.year_fraction(GameTime(0) + Span::days(182) + Span::hours(12));
        assert!((midsummer - 0.5).abs() < 1e-9);
    }

    #[test]
    fn time_of_day_is_read_back() {
        let calendar = Calendar::new(1870);
        let date = calendar.date(GameTime(0) + Span::days(400) + Span::hours(13) + Span::minutes(7));
        assert_eq!((date.year, date.month, date.day), (1871, 2, 5));
        assert_eq!((date.hour, date.minute), (13, 7));
    }
}
