//! One year at one place, from late summer to late summer, reckoned through once: the
//! passing weather, the snow that has settled and melted, and the frost in the ground.
//!
//! Snow has a memory, but not a long one: by late August nothing is left of the last
//! winter except on the highest ground. So each year is reckoned on its own from bare
//! ground, and a column never depends on the clock, on what was asked before it or on
//! the column of another year. High ground, where snow may last a summer, is given two
//! more years beforehand to build its snowfield.
use crate::pattern::{Passing, Pattern};
use crate::region::Regions;
use crate::rules::Rules;
use crate::season::{Air, Local, Season, warmth_of_hour};
use logistically_core::{Calendar, GameTime, Span};
use std::sync::OnceLock;

/// The passing weather is looked at eight times a day: storms take half a day to go by.
pub const STEPS_PER_DAY: usize = 8;
const HOURS_PER_STEP: f64 = 24.0 / STEPS_PER_DAY as f64;
const DAYS_PER_STEP: f64 = 1.0 / STEPS_PER_DAY as f64;
/// The longest a year can be.
const DAYS: usize = 366;

/// What the climate is made of, lent to whatever reckons with it.
#[derive(Clone, Copy)]
pub struct Basis<'a> {
    pub rules: &'a Rules,
    pub calendar: &'a Calendar,
    pub pattern: &'a Pattern,
    pub regions: &'a Regions,
}

impl Basis<'_> {
    /// The day, counted from the start of game time, on which the winter's year holding
    /// `day` began. `south` is for the half of the world where winter is in July.
    pub fn year_start(&self, day: i64, south: bool) -> i64 {
        let starts = (self.rules.snow.year_starts - 1 + if south { 183 } else { 0 }) % 365;
        let new_year = |day: i64| {
            day + 1 - i64::from(self.calendar.date(GameTime(0) + Span::days(day)).day_of_year)
        };
        let january = new_year(day);
        if day >= january + starts { january + starts } else { new_year(january - 1) + starts }
    }
}

/// What lies on and in the ground at the start of a day.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Lying {
    /// Depth of snow, metres.
    pub snow: f32,
    /// The frozen ground index, degree-days.
    pub frost: f32,
}

/// Snow on the ground, as water and how closely it is packed, with the frost beneath.
#[derive(Clone, Copy, Default)]
struct Pack {
    /// Millimetres of water, which is also kilograms a square metre.
    water: f64,
    /// Metres.
    depth: f64,
    frost: f64,
}

impl Pack {
    /// `melt` is millimetres a day for each degree above freezing.
    fn step(&mut self, rules: &Rules, air: Air, melt: f64) {
        let snow = &rules.snow;
        let warmth = air.temperature.max(0.0);
        let fallen = air.precipitation * HOURS_PER_STEP;
        let as_snow = ((snow.mixed_band - air.temperature) / (2.0 * snow.mixed_band)).clamp(0.0, 1.0);
        let fresh = fallen * as_snow;
        self.water += fresh;
        self.depth += fresh / snow.fresh_density;
        if self.water <= 0.0 {
            return;
        }
        // Melting takes the snow away evenly, leaving what remains as dense as it was.
        let melted = warmth * (melt * DAYS_PER_STEP + snow.rain_melt * (fallen - fresh));
        let left = (self.water - melted).clamp(0.0, snow.most_water);
        self.depth *= left / self.water;
        self.water = left;
        let settled = self.water / snow.settled_density;
        let rate = if warmth > 0.0 { snow.settle_thaw } else { snow.settle_cold };
        self.depth -= (self.depth - settled).max(0.0) * rate * DAYS_PER_STEP;
    }

    /// The day's effect on the ground, given its mean temperature and the depth of snow
    /// it began with.
    fn freeze(&mut self, rules: &Rules, mean: f64, snow: f64) {
        let frost = &rules.frost;
        let shield = if mean < 0.0 { frost.snow_shields_cold } else { frost.snow_shields_warmth };
        self.frost = (self.frost * frost.kept - mean * (-shield * snow).exp()).max(0.0);
    }

    fn lying(&self) -> Lying {
        Lying { snow: self.depth as f32, frost: self.frost as f32 }
    }
}

/// The passing weather over one place for a year, every three hours.
struct Passage {
    start: i64,
    steps: Vec<[f32; 2]>,
}

impl Passage {
    fn new(basis: Basis, x: f64, z: f64, start: i64) -> Self {
        let steps = (0..=DAYS * STEPS_PER_DAY)
            .map(|step| {
                let days = start as f64 + step as f64 * DAYS_PER_STEP;
                let passing = basis.pattern.at(days, x, z);
                [passing.warmth as f32, passing.storm as f32]
            })
            .collect();
        Passage { start, steps }
    }

    /// The weather `part` of the way from one step to the next.
    fn at(&self, step: usize, part: f64) -> Passing {
        let mix = |n: usize| {
            let (a, b) = (f64::from(self.steps[step][n]), f64::from(self.steps[step + 1][n]));
            a + (b - a) * part
        };
        Passing { warmth: mix(0), storm: mix(1) }
    }

    /// Goes through `days` days at one height, telling `each` the day, its hours of air
    /// and the ground at its start.
    fn run(
        &self,
        basis: Basis,
        local: &Local,
        elevation: f64,
        days: usize,
        pack: &mut Pack,
        mut each: impl FnMut(usize, &[Air; STEPS_PER_DAY], Lying),
    ) {
        let rules = basis.rules;
        let hours: [f64; STEPS_PER_DAY] =
            std::array::from_fn(|n| warmth_of_hour(rules, (n as f64 + 0.5) * HOURS_PER_STEP));
        for day in 0..days {
            let noon = GameTime(0) + Span::days(self.start + day as i64) + Span::hours(12);
            let season = Season::at(rules, basis.calendar, noon);
            let sun = (1.0 - local.half * season.dark) / 2.0;
            let melt = rules.snow.melt_winter + (rules.snow.melt_summer - rules.snow.melt_winter) * sun;
            let air: [Air; STEPS_PER_DAY] = std::array::from_fn(|n| {
                let passing = self.at(day * STEPS_PER_DAY + n, 0.5);
                local.air(rules, season, hours[n], passing, basis.pattern, elevation)
            });
            each(day, &air, pack.lying());
            let snow = pack.depth;
            for air in air {
                pack.step(rules, air, melt);
            }
            let mean = air.iter().map(|a| a.temperature).sum::<f64>() / STEPS_PER_DAY as f64;
            pack.freeze(rules, mean, snow);
        }
    }
}

pub struct Column {
    x: f64,
    z: f64,
    local: Local,
    passage: Passage,
    /// The years before this one, oldest first, for high ground only.
    before: OnceLock<Vec<Passage>>,
    /// The ground at each level of the grid, worked out when it is first asked for.
    levels: Box<[OnceLock<Box<[Lying]>>]>,
}

impl Column {
    /// The year that begins on day `start`, which must come from [`Basis::year_start`].
    pub fn new(basis: Basis, x: f64, z: f64, latitude: f64, start: i64) -> Self {
        let grid = &basis.rules.grid;
        let levels = (grid.top / grid.level).ceil() as usize + 1;
        Column {
            x,
            z,
            local: Local::at(basis.rules, latitude, basis.regions.at(x, z)),
            passage: Passage::new(basis, x, z, start),
            before: OnceLock::new(),
            levels: (0..levels).map(|_| OnceLock::new()).collect(),
        }
    }

    pub fn start(&self) -> i64 {
        self.passage.start
    }

    /// The passing weather `part` of the way through the step after `step`, counted from
    /// the start of this year.
    pub fn passing(&self, step: usize, part: f64) -> Passing {
        self.passage.at(step, part)
    }

    /// The ground at the start of each day of the year, at one level of the grid.
    pub fn level(&self, basis: Basis, level: usize) -> &[Lying] {
        self.levels[level].get_or_init(|| {
            let mut days = Vec::with_capacity(DAYS + 1);
            let elevation = level as f64 * basis.rules.grid.level;
            let last = self.reckon(basis, elevation, DAYS, |_, _, lying| days.push(lying));
            days.push(last);
            days.into()
        })
    }

    /// Reckons the first `days` days of the year at any height, and returns the ground
    /// at the end of them.
    pub fn reckon(
        &self,
        basis: Basis,
        elevation: f64,
        days: usize,
        each: impl FnMut(usize, &[Air; STEPS_PER_DAY], Lying),
    ) -> Lying {
        let mut pack = Pack::default();
        let snow = &basis.rules.snow;
        if self.local.midsummer(basis.rules, elevation) < snow.lasting_below {
            let before = self.before.get_or_init(|| {
                let mut start = self.start();
                let mut years: Vec<Passage> = (0..snow.lead_in_years)
                    .map(|_| {
                        start = basis.year_start(start - 1, self.local.half < 0.0);
                        Passage::new(basis, self.x, self.z, start)
                    })
                    .collect();
                years.reverse();
                years
            });
            for (n, year) in before.iter().enumerate() {
                let end = before.get(n + 1).map_or(self.start(), |next| next.start);
                let days = (end - year.start) as usize;
                year.run(basis, &self.local, elevation, days, &mut pack, |_, _, _| {});
            }
        }
        self.passage.run(basis, &self.local, elevation, days, &mut pack, each);
        pack.lying()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settled() -> Pack {
        Pack { water: 90.0, depth: 0.3, frost: 0.0 }
    }

    fn air(temperature: f64, precipitation: f64) -> Air {
        Air { temperature, precipitation, cloud: 1.0 }
    }

    #[test]
    fn warm_rain_melts_snow_faster_than_warm_air_alone() {
        let rules = Rules::default();
        let (mut dry, mut wet, mut cold) = (settled(), settled(), settled());
        dry.step(&rules, air(6.0, 0.0), 2.0);
        wet.step(&rules, air(6.0, 3.0), 2.0);
        cold.step(&rules, air(-6.0, 0.0), 2.0);
        assert!(wet.water < dry.water && dry.water < cold.water);
        assert_eq!(cold.water, 90.0);
    }

    #[test]
    fn new_snow_is_deep_and_settles() {
        let rules = Rules::default();
        let mut pack = Pack::default();
        pack.step(&rules, air(-5.0, 2.0), 2.0);
        let fresh = pack.depth;
        assert!((pack.water - 6.0).abs() < 1e-9);
        assert!((0.055..0.061).contains(&fresh), "6 mm of water is about 6 cm: {fresh}");
        for _ in 0..10 * STEPS_PER_DAY {
            pack.step(&rules, air(-5.0, 0.0), 2.0);
        }
        assert!(pack.depth < fresh / 2.0 && (pack.water - 6.0).abs() < 1e-9);
    }

    #[test]
    fn deep_snow_keeps_the_frost_out_of_the_ground() {
        let rules = Rules::default();
        let (mut bare, mut covered) = (Pack::default(), Pack::default());
        for _ in 0..30 {
            bare.freeze(&rules, -8.0, 0.0);
            covered.freeze(&rules, -8.0, 0.8);
        }
        assert!(bare.frost > rules.frost.hard && covered.frost < rules.frost.hard);
    }
}
