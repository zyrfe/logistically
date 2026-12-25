//! What a place's years are usually like, worked out by reckoning the winters before the
//! game began. It is what the old settlers would say, and gives away nothing of the
//! winters to come.
use crate::Climate;
use crate::column::Column;
use crate::season::{declination, sun_hours};
use logistically_core::{GameTime, Span, time::days_in_month};

const DAYS: usize = 365;
/// Any year without a 29 February, for naming the days of a typical one.
const PLAIN_YEAR: i32 = 1870;

/// One day of the year as it usually is.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct TypicalDay {
    /// Mean temperature over the day and the years.
    pub temperature: f64,
    /// Snow lying, metres: as many years have more as have less.
    pub snow_depth: f64,
    /// The share of years with the ground snow-covered on this day.
    pub snow_covered: f64,
    /// The share of years with the ground frozen too hard to dig on this day.
    pub frozen: f64,
    /// How much of the sky is clouded over, from 0 to 1.
    pub cloud: f64,
}

impl TypicalDay {
    /// Whether the ground is frozen too hard to dig in most years.
    pub fn usually_frozen(&self) -> bool {
        self.frozen >= 0.5
    }
}

/// The usual course of a year at one place. Days of the year run from 1 to 365.
#[derive(Clone, PartialEq, Debug)]
pub struct Outlook {
    /// Every day of the year, 1 January first.
    pub days: Vec<TypicalDay>,
    /// The usual day of the winter's first and last snow cover, however brief. Nothing
    /// where fewer than half of winters have any, or where snow never goes.
    pub first_snow: Option<u32>,
    pub last_snow: Option<u32>,
    /// Days of snow cover and of frozen ground in an average year.
    pub snow_days: f64,
    pub frozen_days: f64,
    /// The deepest snow of an average year, metres.
    pub deepest_snow: f64,
    /// The coldest and warmest hours of an average year.
    pub coldest: f64,
    pub warmest: f64,
    /// Millimetres of water in an average year, rain and snow together.
    pub precipitation: f64,
    /// Hours of daylight on the shortest and longest days.
    pub shortest_day: f64,
    pub longest_day: f64,
    longest_break: usize,
}

impl Outlook {
    pub(crate) fn of(climate: &Climate, x: f64, z: f64, elevation: f64) -> Outlook {
        let (basis, rules, calendar) = (climate.basis(), climate.rules(), climate.calendar());
        let latitude = climate.latitude(z);
        let south = latitude < 0.0;
        let years = rules.outlook.years.max(1);
        let share = 1.0 / years as f64;
        let mut outlook = Outlook {
            days: vec![TypicalDay::default(); DAYS],
            first_snow: None,
            last_snow: None,
            snow_days: 0.0,
            frozen_days: 0.0,
            deepest_snow: 0.0,
            coldest: 0.0,
            warmest: 0.0,
            precipitation: 0.0,
            shortest_day: 24.0,
            longest_day: 0.0,
            longest_break: rules.outlook.longest_break,
        };
        let mut depths: Vec<Vec<f32>> = vec![Vec::new(); DAYS];
        let (mut firsts, mut lasts) = (Vec::new(), Vec::new());
        // The year the game begins in is still running, so start with the one before.
        let mut end = basis.year_start(0, south);
        for _ in 0..years {
            let start = basis.year_start(end - 1, south);
            let column = Column::new(basis, x, z, latitude, start);
            let (mut coldest, mut warmest, mut deepest) = (f64::MAX, f64::MIN, 0.0f64);
            let (mut first, mut last) = (None, None);
            let length = (end - start) as usize;
            let top = rules.grid.top;
            column.reckon(basis, elevation.min(top), length, |day, air, lying| {
                let date = calendar.date(GameTime(0) + Span::days(start + day as i64));
                // The last day of a leap year is counted with the day before it.
                let slot = (date.day_of_year as usize - 1).min(DAYS - 1);
                let typical = &mut outlook.days[slot];
                // Above the top of the grid only the air goes on getting colder.
                let above = (elevation - top).max(0.0) * rules.temperature.lapse / 1000.0;
                for air in air {
                    let temperature = air.temperature - above;
                    coldest = coldest.min(temperature);
                    warmest = warmest.max(temperature);
                    typical.temperature += temperature / air_count();
                    typical.cloud += air.cloud / air_count();
                    outlook.precipitation += air.precipitation * 24.0 / air_count() * share;
                }
                deepest = deepest.max(f64::from(lying.snow));
                depths[slot].push(lying.snow);
                if f64::from(lying.snow) >= rules.snow.covered {
                    typical.snow_covered += 1.0;
                    outlook.snow_days += share;
                    first = first.or(Some(day));
                    last = Some(day);
                }
                if f64::from(lying.frost) > rules.frost.hard {
                    typical.frozen += 1.0;
                    outlook.frozen_days += share;
                }
            });
            outlook.coldest += coldest * share;
            outlook.warmest += warmest * share;
            outlook.deepest_snow += deepest * share;
            firsts.extend(first);
            lasts.extend(last);
            end = start;
        }
        for (typical, depths) in outlook.days.iter_mut().zip(&mut depths) {
            let count = depths.len() as f64;
            typical.temperature /= count;
            typical.cloud /= count;
            typical.snow_covered /= count;
            typical.frozen /= count;
            depths.sort_by(f32::total_cmp);
            typical.snow_depth = f64::from(depths[depths.len() / 2]);
        }
        let always = outlook.days.iter().all(|day| day.snow_covered >= 0.5);
        if 2 * firsts.len() as i64 >= years && !always {
            // Counted from the start of the winter's year, so that December and January
            // are not averaged into June.
            let begins = calendar.date(GameTime(0) + Span::days(end)).day_of_year as usize - 1;
            let middle = |days: &mut Vec<usize>| {
                days.sort_unstable();
                Some(((begins + days[days.len() / 2]) % DAYS) as u32 + 1)
            };
            outlook.first_snow = middle(&mut firsts);
            outlook.last_snow = middle(&mut lasts);
        }
        for day in 0..DAYS as i64 {
            let declination = declination(rules, calendar, GameTime(0) + Span::days(day));
            let (sunrise, sunset) = sun_hours(&rules.daylight, latitude, declination);
            outlook.shortest_day = outlook.shortest_day.min(sunset - sunrise);
            outlook.longest_day = outlook.longest_day.max(sunset - sunrise);
        }
        outlook
    }

    /// The stretch of the year in which at least `depth` metres of snow usually lies, as
    /// its first and last day of the year: "the pass is shut from November to April".
    /// Nothing if it usually does not; 1 and 365 if it always does.
    pub fn snow_season(&self, depth: f64) -> Option<(u32, u32)> {
        self.longest(|day| day.snow_depth >= depth && day.snow_depth > 0.0)
    }

    /// The stretch of the year in which the ground is usually frozen too hard to dig.
    pub fn frozen_season(&self) -> Option<(u32, u32)> {
        self.longest(TypicalDay::usually_frozen)
    }

    /// For each month, January first, whether the ground is frozen for most of it in
    /// most years.
    pub fn frozen_months(&self) -> [bool; 12] {
        self.months(|day| day.frozen).map(|share| share >= 0.5)
    }

    /// The mean temperature of each month, January first.
    pub fn monthly_temperatures(&self) -> [f64; 12] {
        self.months(|day| day.temperature)
    }

    fn months(&self, pick: impl Fn(&TypicalDay) -> f64) -> [f64; 12] {
        let mut from = 0;
        std::array::from_fn(|month| {
            let length = days_in_month(PLAIN_YEAR, month as u32 + 1) as usize;
            let days = &self.days[from..from + length];
            from += length;
            days.iter().map(&pick).sum::<f64>() / length as f64
        })
    }

    /// The longest run of days that pass, going round the end of the year and over
    /// short breaks.
    fn longest(&self, passes: impl Fn(&TypicalDay) -> bool) -> Option<(u32, u32)> {
        let passing: Vec<usize> = (0..DAYS).filter(|day| passes(&self.days[*day])).collect();
        let (first, count) = (*passing.first()?, passing.len());
        if count == DAYS {
            return Some((1, DAYS as u32));
        }
        let gap = |n: usize| {
            let next = if n + 1 < count { passing[n + 1] } else { first + DAYS };
            next - passing[n] - 1
        };
        // Runs begin after a long break. With none, take the longest there is.
        let widest = (0..count).map(gap).max()?;
        let limit = self.longest_break.min(widest - 1);
        let mut best = (0, 0, 0);
        for n in (0..count).filter(|n| gap(*n) > limit) {
            let begin = (n + 1) % count;
            let mut last = begin;
            let mut length = 1;
            while gap(last) <= limit {
                length += gap(last) + 1;
                last = (last + 1) % count;
            }
            if length > best.0 {
                best = (length, passing[begin], passing[last]);
            }
        }
        Some((best.1 as u32 + 1, best.2 as u32 + 1))
    }
}

fn air_count() -> f64 {
    crate::column::STEPS_PER_DAY as f64
}

/// A day of an ordinary year by name, as `12 Nov`. `day` is 1 to 365.
pub fn name_of_day(day: u32) -> String {
    let calendar = logistically_core::Calendar::new(PLAIN_YEAR);
    let date = calendar.date(GameTime(0) + Span::days(i64::from(day) - 1));
    format!("{} {}", date.day, date.month_name())
}
