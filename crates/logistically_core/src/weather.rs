//! The weather, as seen by subsystems that only need to ask what it is doing somewhere.
//! The climate that answers lives in its own crate; this is the question and the answer.
use crate::GameTime;

/// What the sky and the season are doing at one place and time.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Conditions {
    /// Air temperature, degrees Celsius.
    pub temperature: f64,
    /// Snow lying on the ground, metres.
    pub snow_depth: f64,
    /// Rain or snow falling, millimetres of water an hour.
    pub precipitation: f64,
    /// Whether the ground is frozen too hard to dig.
    pub frozen: bool,
    /// Whether the sun is up.
    pub daylight: bool,
    /// Sunrise and sunset today by the clock, in hours since midnight. Equal when the sun
    /// does not rise; 0 and 24 when it does not set.
    pub sunrise: f64,
    pub sunset: f64,
}

impl Conditions {
    /// A mild, dry day with the sun up from six to six.
    pub const FAIR: Conditions = Conditions {
        temperature: 15.0,
        snow_depth: 0.0,
        precipitation: 0.0,
        frozen: false,
        daylight: true,
        sunrise: 6.0,
        sunset: 18.0,
    };

    /// Whether what is falling is snow.
    pub fn snowing(&self) -> bool {
        self.precipitation > 0.0 && self.temperature <= 0.0
    }

    /// Hours of daylight today.
    pub fn day_length(&self) -> f64 {
        (self.sunset - self.sunrise).max(0.0)
    }
}

/// What a place can expect of each month of the year, January first: the long-run
/// average, not any one year's weather.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Normals {
    /// Mean air temperature, degrees Celsius.
    pub temperature: [f64; 12],
    /// Rain and snow together, millimetres of water in the month.
    pub precipitation: [f64; 12],
}

impl Normals {
    /// Fifteen degrees and 60 mm every month: a mild place with rain all year.
    pub const FAIR: Normals = Normals { temperature: [15.0; 12], precipitation: [60.0; 12] };

    /// Millimetres of water in a year.
    pub fn yearly_precipitation(&self) -> f64 {
        self.precipitation.iter().sum()
    }

    /// Mean temperature over the year, each month counted alike.
    pub fn mean_temperature(&self) -> f64 {
        self.temperature.iter().sum::<f64>() / 12.0
    }

    /// Months whose mean is above a temperature: above 5 C is a fair count of the months
    /// in which crops grow.
    pub fn months_above(&self, temperature: f64) -> usize {
        self.temperature.iter().filter(|t| **t > temperature).count()
    }
}

/// Plan coordinates are metres, `x` east and `z` south; `elevation` is metres above the
/// sea. The same place and time always get the same answer.
pub trait Sky {
    fn conditions(&self, time: GameTime, x: f64, z: f64, elevation: f64) -> Conditions;

    /// What the place can expect month by month. A sky that knows no better says the same
    /// mild thing of everywhere.
    fn normals(&self, _x: f64, _z: f64, _elevation: f64) -> Normals {
        Normals::FAIR
    }
}

/// Weather that never changes: for tests, and for running a subsystem with no climate.
/// The sun is up between its sunrise and sunset whatever the date.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Steady(pub Conditions);

impl Default for Steady {
    fn default() -> Self {
        Steady(Conditions::FAIR)
    }
}

impl Sky for Steady {
    fn conditions(&self, time: GameTime, _x: f64, _z: f64, _elevation: f64) -> Conditions {
        let hour = time.0.rem_euclid(86_400) as f64 / 3600.0;
        Conditions {
            daylight: hour >= self.0.sunrise && hour < self.0.sunset,
            ..self.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Span;

    #[test]
    fn steady_weather_still_has_night_and_day() {
        let sky = Steady::default();
        let at = |hours| sky.conditions(GameTime(0) + Span::hours(hours), 0.0, 0.0, 0.0);
        assert!(!at(3).daylight);
        assert!(at(12).daylight);
        assert!(!at(24 + 19).daylight);
        assert_eq!(at(12).day_length(), 12.0);
    }

    #[test]
    fn snow_falls_only_at_or_below_freezing() {
        let wet = Conditions { precipitation: 1.0, ..Conditions::FAIR };
        assert!(!wet.snowing());
        assert!(Conditions { temperature: -3.0, ..wet }.snowing());
        assert!(!Conditions { temperature: -3.0, ..Conditions::FAIR }.snowing());
    }
}
