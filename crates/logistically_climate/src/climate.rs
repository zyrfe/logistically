//! The climate: what the weather is, was and will be, anywhere on the map.
use crate::column::{Basis, Column, Lying, STEPS_PER_DAY};
use crate::outlook::Outlook;
use crate::pattern::{Passing, Pattern};
use crate::region::Regions;
use crate::rules::Rules;
use crate::season::{Local, Season, declination, sun_hours, warmth_of_hour, winter_of_months};
use crate::usual::Usual;
use logistically_core::{Calendar, Conditions, GameTime, Ground, Normals, Sky};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::{PoisonError, RwLock};

const SECONDS_PER_DAY: i64 = 86_400;

/// Seasons and weather over the whole map. Holds nothing that must be advanced or saved:
/// what it remembers is only work already done, and a clone or a saved copy starts
/// without it and gives the same answers.
#[derive(Serialize, Deserialize)]
#[serde(from = "Recipe", into = "Recipe")]
pub struct Climate {
    recipe: Recipe,
    pattern: Pattern,
    regions: Regions,
    /// The mean of [`Season::winter`] over each month, for the normals.
    months: [f64; 12],
    columns: RwLock<Columns>,
    /// Outlooks already worked out for the usual sky, by rounded place and height.
    usual: RwLock<HashMap<[i64; 3], Outlook>>,
}

/// All that a climate is made from.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Recipe {
    seed: u64,
    calendar: Calendar,
    latitude: f64,
    rules: Rules,
}

impl From<Recipe> for Climate {
    fn from(recipe: Recipe) -> Self {
        let pattern = Pattern::new(recipe.seed, &recipe.rules.weather);
        let regions = Regions::new(recipe.seed, &recipe.rules);
        let months = winter_of_months(&recipe.rules);
        Climate {
            recipe,
            pattern,
            regions,
            months,
            columns: RwLock::default(),
            usual: RwLock::default(),
        }
    }
}

impl From<Climate> for Recipe {
    fn from(climate: Climate) -> Self {
        climate.recipe
    }
}

impl Clone for Climate {
    fn clone(&self) -> Self {
        Climate {
            recipe: self.recipe.clone(),
            pattern: self.pattern.clone(),
            regions: self.regions.clone(),
            months: self.months,
            columns: RwLock::default(),
            usual: RwLock::default(),
        }
    }
}

impl std::fmt::Debug for Climate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.recipe.fmt(f)
    }
}

type Columns = HashMap<Key, Column, BuildHasherDefault<QuickHasher>>;

/// A point of the grid, by its number east and south, and the day its year began.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    east: i32,
    south: i32,
    start: i64,
}

/// A hash for small whole numbers. The standard one guards against hostile keys, which
/// these are not, and would be a good part of the cost of asking about the weather.
#[derive(Default)]
struct QuickHasher(u64);

impl Hasher for QuickHasher {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.write_u64(u64::from(*byte));
        }
    }
    fn write_i32(&mut self, n: i32) {
        self.write_u64(n as u64);
    }
    fn write_i64(&mut self, n: i64) {
        self.write_u64(n as u64);
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(23) ^ n).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

/// The weather at one place and time, with more to it than [`Conditions`] has.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Weather {
    /// Air temperature, degrees Celsius.
    pub temperature: f64,
    /// How much warmer than ordinary for the place, day and hour, degrees.
    pub departure: f64,
    /// Rain or snow falling, millimetres of water an hour.
    pub precipitation: f64,
    /// From 0 for a clear sky to 1 for a full overcast.
    pub cloud: f64,
    /// Whether it is raining or snowing hard enough to call a storm.
    pub storm: bool,
}

/// A rectangle of evenly spaced points, for asking about many places at once.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Patch {
    /// The north-west corner, metres.
    pub x: f64,
    pub z: f64,
    /// Metres from one point to the next.
    pub step: f64,
    /// Points from west to east and from north to south.
    pub across: usize,
    pub down: usize,
}

impl Patch {
    /// The points in rows from west to east, the northernmost row first.
    pub fn points(self) -> impl Iterator<Item = (f64, f64)> {
        (0..self.down).flat_map(move |row| {
            (0..self.across)
                .map(move |n| (self.x + n as f64 * self.step, self.z + row as f64 * self.step))
        })
    }
}

impl Climate {
    /// `latitude` is that of the map's origin, in degrees, north positive.
    pub fn new(seed: u64, calendar: Calendar, latitude: f64) -> Self {
        Self::with_rules(seed, calendar, latitude, Rules::default())
    }

    pub fn with_rules(seed: u64, calendar: Calendar, latitude: f64, rules: Rules) -> Self {
        Recipe { seed, calendar, latitude, rules }.into()
    }

    pub fn rules(&self) -> &Rules {
        &self.recipe.rules
    }

    pub fn calendar(&self) -> &Calendar {
        &self.recipe.calendar
    }

    /// The latitude of a place `z` metres south of the origin, in degrees.
    pub fn latitude(&self, z: f64) -> f64 {
        let degrees = self.recipe.latitude - z / self.rules().daylight.metres_per_degree;
        degrees.clamp(-89.9, 89.9)
    }

    /// The `z` at which a latitude lies: the other way about from [`Climate::latitude`].
    pub fn z_of(&self, latitude: f64) -> f64 {
        (self.recipe.latitude - latitude) * self.rules().daylight.metres_per_degree
    }

    pub(crate) fn basis(&self) -> Basis<'_> {
        Basis {
            rules: self.rules(),
            calendar: self.calendar(),
            pattern: &self.pattern,
            regions: &self.regions,
        }
    }

    /// The ordinary climate of a place at sea level.
    pub(crate) fn local(&self, x: f64, z: f64) -> Local {
        Local::at(self.rules(), self.latitude(z), self.regions.at(x, z))
    }

    /// One moment over the whole map. Asking many places about one time is cheaper
    /// through this than through [`Sky::conditions`].
    pub fn at(&self, time: GameTime) -> Moment<'_> {
        let (rules, calendar) = (self.rules(), self.calendar());
        let day = time.0.div_euclid(SECONDS_PER_DAY);
        let hour = time.0.rem_euclid(SECONDS_PER_DAY) as f64 / 3600.0;
        Moment {
            climate: self,
            day,
            hour,
            starts: [false, true].map(|south| self.basis().year_start(day, south)),
            season: Season::at(rules, calendar, time),
            warmth_of_hour: warmth_of_hour(rules, hour),
            declination: declination(rules, calendar, time),
        }
    }

    /// Sunrise and sunset on the day of `time`, in hours since midnight. Equal when the
    /// sun does not rise; 0 and 24 when it does not set.
    pub fn sun(&self, time: GameTime, z: f64) -> (f64, f64) {
        let declination = declination(self.rules(), self.calendar(), time);
        sun_hours(&self.rules().daylight, self.latitude(z), declination)
    }

    /// The height above which snow lies, in metres: zero when it lies down to the sea,
    /// nothing when even the highest ground is bare.
    pub fn snow_line(&self, time: GameTime, x: f64, z: f64) -> Option<f64> {
        self.at(time).snow_line(x, z)
    }

    /// What the years are usually like at a place, drawn from the winters before the
    /// game began. Takes some milliseconds: ask when a place is picked, not every frame.
    pub fn outlook(&self, x: f64, z: f64, elevation: f64) -> Outlook {
        Outlook::of(self, x, z, elevation)
    }

    /// The sky as it usually is, for planning: a forecast made under it knows no more of
    /// the days to come than an outlook does. What it works out is kept in the climate,
    /// so this may be called afresh each time.
    pub fn usual(&self) -> Usual<'_> {
        Usual { climate: self }
    }

    /// Runs `read` with the outlook of the round numbers nearest a place, so that the
    /// answer does not depend on which of several neighbours asked first.
    pub(crate) fn with_usual<T>(
        &self,
        x: f64,
        z: f64,
        elevation: f64,
        read: impl FnOnce(&Outlook) -> T,
    ) -> T {
        let rules = &self.rules().outlook;
        let sizes = [rules.usual_spacing, rules.usual_spacing, rules.usual_level];
        let place = [x, z, elevation.max(0.0)];
        let key: [i64; 3] = std::array::from_fn(|n| (place[n] / sizes[n]).round() as i64);
        if let Some(outlook) =
            self.usual.read().unwrap_or_else(PoisonError::into_inner).get(&key)
        {
            return read(outlook);
        }
        let [x, z, elevation] = std::array::from_fn(|n| key[n] as f64 * sizes[n]);
        let outlook = self.outlook(x, z, elevation);
        let answer = read(&outlook);
        let mut kept = self.usual.write().unwrap_or_else(PoisonError::into_inner);
        if kept.len() >= rules.usual_kept {
            kept.clear();
        }
        kept.insert(key, outlook);
        answer
    }

    /// Runs `read` with the columns named, working out any that are not in memory.
    fn with_columns<T>(&self, keys: [Key; 4], read: impl FnOnce([&Column; 4]) -> T) -> T {
        loop {
            {
                let columns = self.columns.read().unwrap_or_else(PoisonError::into_inner);
                if let [Some(a), Some(b), Some(c), Some(d)] = keys.map(|key| columns.get(&key)) {
                    return read([a, b, c, d]);
                }
            }
            let made: Vec<(Key, Column)> = {
                let columns = self.columns.read().unwrap_or_else(PoisonError::into_inner);
                keys.into_iter().filter(|key| !columns.contains_key(key)).collect::<Vec<_>>()
            }
            .into_iter()
            .map(|key| (key, self.column(key)))
            .collect();
            let mut columns = self.columns.write().unwrap_or_else(PoisonError::into_inner);
            // When memory is full, let other years go first, then everything.
            if columns.len() + made.len() > self.rules().grid.kept {
                columns.retain(|key, _| keys.iter().any(|kept| kept.start == key.start));
                if columns.len() + made.len() > self.rules().grid.kept {
                    columns.clear();
                }
            }
            columns.extend(made);
        }
    }

    fn column(&self, key: Key) -> Column {
        let spacing = self.rules().grid.spacing;
        let (x, z) = (f64::from(key.east) * spacing, f64::from(key.south) * spacing);
        Column::new(self.basis(), x, z, self.latitude(z), key.start)
    }
}

impl Sky for Climate {
    fn conditions(&self, time: GameTime, x: f64, z: f64, elevation: f64) -> Conditions {
        self.at(time).conditions(x, z, elevation)
    }

    /// Worked out directly, with no years reckoned through: cheap enough to ask of every
    /// point of a survey.
    fn normals(&self, x: f64, z: f64, elevation: f64) -> Normals {
        self.local(x, z).normals(self.rules(), &self.pattern, &self.months, elevation)
    }
}

/// The whole map at one time; see [`Climate::at`].
#[derive(Clone, Copy)]
pub struct Moment<'a> {
    climate: &'a Climate,
    day: i64,
    hour: f64,
    /// When this year's reckoning began, in the northern half of the world and the
    /// southern.
    starts: [i64; 2],
    season: Season,
    warmth_of_hour: f64,
    declination: f64,
}

/// The four columns about a place and how much each counts.
struct Corners {
    keys: [Key; 4],
    shares: [f64; 4],
}

impl Moment<'_> {
    pub fn conditions(&self, x: f64, z: f64, elevation: f64) -> Conditions {
        let corners = self.corners(x, z);
        let (passing, snow, frost) = self.climate.with_columns(corners.keys, |columns| {
            let (snow, frost) = self.ground(columns, &corners.shares, elevation);
            (self.passing(columns, &corners.shares), snow, frost)
        });
        let weather = self.weather_from(passing, x, z, elevation);
        let daylight = &self.climate.rules().daylight;
        let (sunrise, sunset) = sun_hours(daylight, self.climate.latitude(z), self.declination);
        Conditions {
            temperature: weather.temperature,
            snow_depth: snow,
            precipitation: weather.precipitation,
            frozen: frost > self.climate.rules().frost.hard,
            daylight: self.hour >= sunrise && self.hour < sunset,
            sunrise,
            sunset,
        }
    }

    /// The sky only: no snow on the ground, no sunrise.
    pub fn weather(&self, x: f64, z: f64, elevation: f64) -> Weather {
        let corners = self.corners(x, z);
        let passing = self
            .climate
            .with_columns(corners.keys, |columns| self.passing(columns, &corners.shares));
        self.weather_from(passing, x, z, elevation)
    }

    /// Snow lying, metres.
    pub fn snow_depth(&self, x: f64, z: f64, elevation: f64) -> f64 {
        let corners = self.corners(x, z);
        self.climate
            .with_columns(corners.keys, |columns| self.ground(columns, &corners.shares, elevation).0)
    }

    /// Conditions at every point of a patch, in the order of [`Patch::points`].
    pub fn conditions_over(&self, patch: Patch, ground: &impl Ground) -> Vec<Conditions> {
        patch.points().map(|(x, z)| self.conditions(x, z, f64::from(ground.height(x, z)))).collect()
    }

    /// Snow lying at every point of a patch, metres, in the order of [`Patch::points`].
    /// About half the cost of asking for everything.
    pub fn snow_over(&self, patch: Patch, ground: &impl Ground) -> Vec<f32> {
        patch
            .points()
            .map(|(x, z)| self.snow_depth(x, z, f64::from(ground.height(x, z))) as f32)
            .collect()
    }

    /// The height above which snow lies; see [`Climate::snow_line`].
    pub fn snow_line(&self, x: f64, z: f64) -> Option<f64> {
        let (grid, covered) = (&self.climate.rules().grid, self.climate.rules().snow.covered);
        let corners = self.corners(x, z);
        self.climate.with_columns(corners.keys, |columns| {
            let depth = |level: usize| {
                self.ground(columns, &corners.shares, level as f64 * grid.level).0
            };
            let mut above = depth((grid.top / grid.level).ceil() as usize);
            if above < covered {
                return None;
            }
            for level in (0..(grid.top / grid.level).ceil() as usize).rev() {
                let here = depth(level);
                if here < covered {
                    let part = (covered - here) / (above - here);
                    return Some((level as f64 + part) * grid.level);
                }
                above = here;
            }
            Some(0.0)
        })
    }

    fn corners(&self, x: f64, z: f64) -> Corners {
        let spacing = self.climate.rules().grid.spacing;
        let (east, south) = (x / spacing, z / spacing);
        let (west, north) = (east.floor(), south.floor());
        let (u, v) = (east - west, south - north);
        let key = |de: i32, ds: i32| {
            let south = north as i32 + ds;
            let below = self.climate.latitude(f64::from(south) * spacing) < 0.0;
            Key { east: west as i32 + de, south, start: self.starts[usize::from(below)] }
        };
        Corners {
            keys: [key(0, 0), key(1, 0), key(0, 1), key(1, 1)],
            shares: [(1.0 - u) * (1.0 - v), u * (1.0 - v), (1.0 - u) * v, u * v],
        }
    }

    fn passing(&self, columns: [&Column; 4], shares: &[f64; 4]) -> Passing {
        let steps = self.hour / 24.0 * STEPS_PER_DAY as f64;
        let mut sum = Passing::default();
        for (column, share) in columns.into_iter().zip(shares) {
            let step = (self.day - column.start()) as usize * STEPS_PER_DAY + steps as usize;
            let passing = column.passing(step, steps.fract());
            sum.warmth += share * passing.warmth;
            sum.storm += share * passing.storm;
        }
        sum
    }

    /// Snow depth and frost index, between the four columns, the levels above and below,
    /// and this midnight and the next.
    fn ground(&self, columns: [&Column; 4], shares: &[f64; 4], elevation: f64) -> (f64, f64) {
        let grid = &self.climate.rules().grid;
        let height = elevation.clamp(0.0, grid.top) / grid.level;
        let below = height as usize;
        let up = height - below as f64;
        let through = self.hour / 24.0;
        let (mut snow, mut frost) = (0.0, 0.0);
        for (column, share) in columns.into_iter().zip(shares) {
            let day = (self.day - column.start()) as usize;
            for (level, part) in [(below, 1.0 - up), (below + 1, up)] {
                let weight = share * part;
                // Nothing is worked out for a level that does not count.
                if weight > 0.0 {
                    let days = column.level(self.climate.basis(), level);
                    let mix = |pick: fn(&Lying) -> f32| {
                        let (a, b) = (f64::from(pick(&days[day])), f64::from(pick(&days[day + 1])));
                        weight * (a + (b - a) * through)
                    };
                    snow += mix(|lying| lying.snow);
                    frost += mix(|lying| lying.frost);
                }
            }
        }
        (snow, frost)
    }

    fn weather_from(&self, passing: Passing, x: f64, z: f64, elevation: f64) -> Weather {
        let rules = self.climate.rules();
        let local = self.climate.local(x, z);
        let pattern = &self.climate.pattern;
        let air = local.air(rules, self.season, self.warmth_of_hour, passing, pattern, elevation);
        Weather {
            temperature: air.temperature,
            departure: air.temperature
                - local.ordinary(rules, self.season, elevation)
                - local.daily_swing(rules, self.season) * self.warmth_of_hour,
            precipitation: air.precipitation,
            cloud: air.cloud,
            storm: air.precipitation >= rules.weather.storm_rate,
        }
    }
}
