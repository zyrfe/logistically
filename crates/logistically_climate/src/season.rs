//! The ordinary weather of a latitude and a day of the year, and the hours of the sun.
use crate::pattern::{Passing, Pattern};
use crate::region::Region;
use crate::rules::{Daylight, Rules};
use logistically_core::{Calendar, GameTime, Normals, Span};
use std::f64::consts::TAU;

const DAYS_PER_YEAR: f64 = 365.25;
const HOURS_PER_YEAR: f64 = DAYS_PER_YEAR * 24.0;
const DAYS_IN_MONTH: [f64; 12] =
    [31.0, 28.25, 31.0, 30.0, 31.0, 30.0, 31.0, 31.0, 30.0, 31.0, 30.0, 31.0];

/// Where the year stands, as the northern half of the world sees it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Season {
    /// 1 when it is ordinarily coldest, -1 when it is warmest.
    pub winter: f64,
    /// 1 at the winter solstice, -1 at the summer one.
    pub dark: f64,
}

impl Season {
    pub fn at(rules: &Rules, calendar: &Calendar, time: GameTime) -> Season {
        let year = calendar.year_fraction(time);
        // Days are counted from 1, so noon on 1 January is half a day into the year.
        let since = |day: f64| (TAU * (year - (day - 0.5) / DAYS_PER_YEAR)).cos();
        Season { winter: since(rules.temperature.coldest_day), dark: since(rules.daylight.solstice) }
    }
}

/// The mean of [`Season::winter`] over each month, January first.
pub fn winter_of_months(rules: &Rules) -> [f64; 12] {
    let mut from = 0.0;
    DAYS_IN_MONTH.map(|days| {
        // The mean of a cosine between two points is the difference of the sines there.
        let turn = |day: f64| TAU * (day + 0.5 - rules.temperature.coldest_day) / DAYS_PER_YEAR;
        let (begin, end) = (turn(from), turn(from + days));
        from += days;
        (end.sin() - begin.sin()) / (end - begin)
    })
}

/// How warm the hour is within its day: 1 at the warmest hour, -1 twelve hours away.
pub fn warmth_of_hour(rules: &Rules, hour: f64) -> f64 {
    (TAU * (hour - rules.temperature.warmest_hour) / 24.0).cos()
}

/// What the air is doing at one place, time and height.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Air {
    pub temperature: f64,
    /// Millimetres of water an hour, as rain or snow.
    pub precipitation: f64,
    /// From 0 for a clear sky to 1 for a full overcast.
    pub cloud: f64,
}

/// The ordinary climate of one place at sea level: that of its latitude, changed by its
/// region.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Local {
    /// 1 in the northern half of the world and -1 in the southern, where the seasons are
    /// the other way about.
    pub half: f64,
    mean: f64,
    swing: f64,
    water: f64,
    summer_share: f64,
    /// How far the region has play; at 0 all below is as if it were not there.
    regional: f64,
    /// What the same latitude has at home: its water and its summer share.
    reference: [f64; 2],
    /// How dry midsummer is and how dry midwinter, from 0 as at home to 1 as in a desert.
    parched: [f64; 2],
}

impl Local {
    /// `latitude` in degrees, north positive.
    pub fn at(rules: &Rules, latitude: f64, region: Region) -> Local {
        let (warm, water) = (&rules.temperature, &rules.water);
        let poleward = latitude.abs() - warm.reference_latitude;
        // Near the equator the swing runs out, and with it every seasonal difference, so
        // nothing jumps where the seasons change over.
        let swing = (warm.yearly_swing + warm.swing_per_degree * poleward).max(0.0);
        let reference = [
            (water.yearly - water.per_degree * poleward).clamp(water.least, water.most),
            water.summer_share * (swing / warm.yearly_swing).min(1.0),
        ];
        let mut local = Local {
            half: if latitude < 0.0 { -1.0 } else { 1.0 },
            mean: warm.yearly_mean - warm.mean_per_degree * poleward,
            swing,
            water: reference[0],
            summer_share: reference[1],
            regional: region.share,
            reference,
            parched: [0.0; 2],
        };
        if region.share > 0.0 {
            let regions = &rules.regions;
            let summer_share = region.summer_share * (swing / warm.yearly_swing).min(1.0);
            local.water = (reference[0] * region.water).clamp(regions.least, regions.most);
            local.summer_share += region.share * (summer_share - reference[1]);
            local.parched = [-1.0, 1.0].map(|winter| {
                (-local.against_home(winter).ln() / regions.parched_at.ln()).clamp(0.0, 1.0)
            });
        }
        local
    }

    /// The water of a season against what the same latitude has then at home.
    fn against_home(&self, winter: f64) -> f64 {
        let [water, summer_share] = self.reference;
        self.water * (1.0 - self.summer_share * winter) / (water * (1.0 - summer_share * winter))
    }

    /// Half the difference between a clear day's low and high.
    pub fn daily_swing(&self, rules: &Rules, season: Season) -> f64 {
        let summer = (1.0 - self.half * season.winter) / 2.0;
        let parched = self.parched[1] + (self.parched[0] - self.parched[1]) * summer;
        rules.temperature.daily_swing * (1.0 + rules.regions.parched_swing * parched)
    }

    /// Millimetres of water an hour, averaged over wet hours and dry. `winter` is 1 in
    /// midwinter and -1 in midsummer, in this half of the world.
    fn hourly(&self, rules: &Rules, winter: f64, elevation: f64) -> f64 {
        let (water, regions) = (&rules.water, &rules.regions);
        // At home these come to what the water rules say, and `thinner` to one.
        let rises_to = water.rises_to + self.regional * (regions.rises_to - water.rises_to);
        let dry = (self.parched[0] + self.parched[1]) / 2.0;
        let per_kilometre = water.per_kilometre + regions.parched_per_kilometre * dry;
        let above = (elevation - rises_to).max(0.0) / 1000.0;
        let thinner = regions.falls_per_kilometre * self.regional * above;
        self.water / HOURS_PER_YEAR
            * (1.0 - self.summer_share * winter)
            * (1.0 + per_kilometre * elevation.clamp(0.0, rises_to) / 1000.0)
            * (1.0 - thinner).max(regions.falls_to)
    }

    /// What the months bring over many years. `months` is the mean of [`Season::winter`]
    /// over each, and `pattern` the one the weather is made with.
    pub fn normals(
        &self,
        rules: &Rules,
        pattern: &Pattern,
        months: &[f64; 12],
        elevation: f64,
    ) -> Normals {
        Normals {
            temperature: months
                .map(|winter| self.ordinary(rules, Season { winter, dark: 0.0 }, elevation)),
            precipitation: std::array::from_fn(|n| {
                let hourly = self.hourly(rules, self.half * months[n], elevation);
                hourly * pattern.tails.home * DAYS_IN_MONTH[n] * 24.0
            }),
        }
    }

    /// The temperature of an average day, with no weather passing.
    pub fn ordinary(&self, rules: &Rules, season: Season, elevation: f64) -> f64 {
        let warm = &rules.temperature;
        let winter = self.half * season.winter;
        let lapse = warm.lapse - warm.lapse_swing * winter;
        let heat = rules.regions.parched_heat * self.parched[0] * (1.0 - winter) / 2.0;
        self.mean - self.swing * winter - lapse * elevation.max(0.0) / 1000.0 + heat
    }

    /// The ordinary temperature of midsummer.
    pub fn midsummer(&self, rules: &Rules, elevation: f64) -> f64 {
        self.ordinary(rules, Season { winter: -self.half, dark: 0.0 }, elevation)
    }

    /// The air with the passing weather added. `pattern` is the one it comes from, and
    /// `warmth_of_hour` is as the function of that name gives it.
    pub fn air(
        &self,
        rules: &Rules,
        season: Season,
        warmth_of_hour: f64,
        passing: Passing,
        pattern: &Pattern,
        elevation: f64,
    ) -> Air {
        let (warm, weather) = (&rules.temperature, &rules.weather);
        let winter = self.half * season.winter;
        let spread = weather.summer_spread + weather.winter_spread * self.swing * (1.0 + winter) / 2.0;
        let (mut storm, mut wetness) = (passing.storm, pattern.mean_wetness);
        if self.regional > 0.0 {
            let (further, against_home) = pattern.tails.at(self.against_home(winter));
            storm -= further;
            wetness *= against_home;
        }
        let cloud = (1.0 + storm / weather.cloud_margin).clamp(0.0, 1.0);
        let temperature = self.ordinary(rules, season, elevation)
            + spread * passing.warmth
            + self.daily_swing(rules, season) * (1.0 - warm.overcast_damping * cloud) * warmth_of_hour;
        let hourly = self.hourly(rules, winter, elevation);
        Air { temperature, precipitation: hourly * storm.max(0.0) / wetness, cloud }
    }
}

/// The sun's height at noon over the equator (its declination, in degrees) on the day
/// `time` falls in. The same all day, so that a day has one sunrise and one sunset.
pub fn declination(rules: &Rules, calendar: &Calendar, time: GameTime) -> f64 {
    let noon = calendar.midnight(time) + Span::hours(12);
    -rules.daylight.tilt * Season::at(rules, calendar, noon).dark
}

/// Sunrise and sunset in hours since midnight, with noon when the sun is highest: the
/// local time that every town kept before the railways agreed on zones. Equal when the
/// sun does not rise, 0 and 24 when it does not set.
pub fn sun_hours(rules: &Daylight, latitude: f64, declination: f64) -> (f64, f64) {
    let (lat, dec) = (latitude.to_radians(), declination.to_radians());
    let angle =
        ((-rules.horizon).to_radians().sin() - lat.sin() * dec.sin()) / (lat.cos() * dec.cos());
    let half_day = angle.clamp(-1.0, 1.0).acos().to_degrees() / 15.0;
    (12.0 - half_day, 12.0 + half_day)
}
