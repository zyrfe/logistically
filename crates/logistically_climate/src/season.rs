//! The ordinary weather of a latitude and a day of the year, and the hours of the sun.
use crate::pattern::Passing;
use crate::rules::{Daylight, Rules};
use logistically_core::{Calendar, GameTime, Span};
use std::f64::consts::TAU;

const DAYS_PER_YEAR: f64 = 365.25;
const HOURS_PER_YEAR: f64 = DAYS_PER_YEAR * 24.0;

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

/// The ordinary climate of one latitude at sea level.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Normals {
    /// 1 in the northern half of the world and -1 in the southern, where the seasons are
    /// the other way about.
    pub half: f64,
    mean: f64,
    swing: f64,
    water: f64,
    summer_share: f64,
}

impl Normals {
    /// `latitude` in degrees, north positive.
    pub fn at(rules: &Rules, latitude: f64) -> Normals {
        let (warm, water) = (&rules.temperature, &rules.water);
        let poleward = latitude.abs() - warm.reference_latitude;
        // Near the equator the swing runs out, and with it every seasonal difference, so
        // nothing jumps where the seasons change over.
        let swing = (warm.yearly_swing + warm.swing_per_degree * poleward).max(0.0);
        Normals {
            half: if latitude < 0.0 { -1.0 } else { 1.0 },
            mean: warm.yearly_mean - warm.mean_per_degree * poleward,
            swing,
            water: (water.yearly - water.per_degree * poleward).clamp(water.least, water.most),
            summer_share: water.summer_share * (swing / warm.yearly_swing).min(1.0),
        }
    }

    /// The temperature of an average day, with no weather passing.
    pub fn ordinary(&self, rules: &Rules, season: Season, elevation: f64) -> f64 {
        let warm = &rules.temperature;
        let winter = self.half * season.winter;
        let lapse = warm.lapse - warm.lapse_swing * winter;
        self.mean - self.swing * winter - lapse * elevation.max(0.0) / 1000.0
    }

    /// The ordinary temperature of midsummer.
    pub fn midsummer(&self, rules: &Rules, elevation: f64) -> f64 {
        self.ordinary(rules, Season { winter: -self.half, dark: 0.0 }, elevation)
    }

    /// The air with the passing weather added. `mean_wetness` is the pattern's, and
    /// `warmth_of_hour` is as the function of that name gives it.
    pub fn air(
        &self,
        rules: &Rules,
        season: Season,
        warmth_of_hour: f64,
        passing: Passing,
        mean_wetness: f64,
        elevation: f64,
    ) -> Air {
        let (warm, weather, water) = (&rules.temperature, &rules.weather, &rules.water);
        let winter = self.half * season.winter;
        let spread = weather.summer_spread + weather.winter_spread * self.swing * (1.0 + winter) / 2.0;
        let cloud = (1.0 + passing.storm / weather.cloud_margin).clamp(0.0, 1.0);
        let temperature = self.ordinary(rules, season, elevation)
            + spread * passing.warmth
            + warm.daily_swing * (1.0 - warm.overcast_damping * cloud) * warmth_of_hour;
        let hourly = self.water / HOURS_PER_YEAR
            * (1.0 - self.summer_share * winter)
            * (1.0 + water.per_kilometre * elevation.clamp(0.0, water.rises_to) / 1000.0);
        Air { temperature, precipitation: hourly * passing.storm.max(0.0) / mean_wetness, cloud }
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
