//! The sky as it usually is, for planning. A forecast that asked the real [`Climate`]
//! about days to come would know every storm in advance; this one knows only what the
//! winters before the game were like, as an [`Outlook`] does.
use crate::Climate;
use crate::outlook::Outlook;
use crate::season::{Season, warmth_of_hour};
use logistically_core::{Conditions, GameTime, Normals, Sky};

/// A sky with the usual weather for each place and day of the year; see
/// [`Climate::usual`]. It never rains or snows under it, though the snow that usually
/// lies does lie.
#[derive(Clone, Copy, Debug)]
pub struct Usual<'a> {
    pub(crate) climate: &'a Climate,
}

impl Sky for Usual<'_> {
    fn conditions(&self, time: GameTime, x: f64, z: f64, elevation: f64) -> Conditions {
        let climate = self.climate;
        let (rules, calendar) = (climate.rules(), climate.calendar());
        let hour = (time - calendar.midnight(time)).as_hours();
        let day = calendar.date(time).day_of_year;
        // Daily means belong to noon and lying snow to midnight; both run evenly from
        // one day to the next.
        let from_noon = hour / 24.0 - 0.5;
        let (temperature, cloud, snow_depth, frozen) =
            climate.with_usual(x, z, elevation, |outlook: &Outlook| {
                let days = outlook.days.len();
                let today = (day as usize - 1).min(days - 1);
                let (now, next) = (outlook.days[today], outlook.days[(today + 1) % days]);
                let near = if from_noon < 0.0 { outlook.days[(today + days - 1) % days] } else { next };
                let mix = |a: f64, b: f64, part: f64| a + (b - a) * part;
                (
                    mix(now.temperature, near.temperature, from_noon.abs()),
                    mix(now.cloud, near.cloud, from_noon.abs()),
                    mix(now.snow_depth, next.snow_depth, hour / 24.0),
                    now.usually_frozen(),
                )
            });
        let warm = &rules.temperature;
        let season = Season::at(rules, calendar, time);
        let clear = climate.local(x, z).daily_swing(rules, season);
        let swing = clear * (1.0 - warm.overcast_damping * cloud);
        let (sunrise, sunset) = climate.sun(time, z);
        Conditions {
            temperature: temperature + swing * warmth_of_hour(rules, hour),
            snow_depth,
            precipitation: 0.0,
            frozen,
            daylight: hour >= sunrise && hour < sunset,
            sunrise,
            sunset,
        }
    }

    fn normals(&self, x: f64, z: f64, elevation: f64) -> Normals {
        self.climate.normals(x, z, elevation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outlook::TypicalDay;
    use logistically_core::{Calendar, Span};

    /// Places that are not rounded, so that an outlook is for exactly the same spot:
    /// north and low, middle and high, south and low.
    const PLACES: [(f64, f64, f64); 3] =
        [(3000.0, -400_000.0, 200.0), (-8000.0, 0.0, 1500.0), (0.0, 900_000.0, 100.0)];

    fn climate() -> Climate {
        Climate::new(21, Calendar::new(1870), 45.0)
    }

    fn start(day: i64) -> GameTime {
        GameTime(0) + Span::days(day)
    }

    #[test]
    fn usual_weather_is_the_same_in_any_year() {
        let climate = climate();
        let usual = climate.usual();
        for (x, z, elevation) in PLACES {
            for hour in (0..365 * 24).step_by(5) {
                let at = |days| usual.conditions(start(days) + Span::hours(hour), x, z, elevation);
                // 1870, 1871 and 1881; the day of the year is what counts.
                let (first, second, later) = (at(0), at(365), at(11 * 365 + 3));
                for other in [second, later] {
                    assert_eq!(first.temperature, other.temperature);
                    assert_eq!(first.snow_depth, other.snow_depth);
                    assert_eq!(first.frozen, other.frozen);
                    assert!((first.sunrise - other.sunrise).abs() < 0.02);
                }
                assert_eq!(first.precipitation, 0.0);
            }
        }
    }

    #[test]
    fn usual_weather_agrees_with_the_outlook() {
        let climate = climate();
        let usual = climate.usual();
        let covered = climate.rules().snow.covered;
        for (x, z, elevation) in PLACES {
            let outlook = climate.outlook(x, z, elevation);
            // An outlook made again from what the usual sky says of each day.
            let mut again = outlook.clone();
            for (day, typical) in again.days.iter_mut().enumerate() {
                let hours: Vec<Conditions> = (0..24)
                    .map(|hour| start(day as i64) + Span::hours(hour))
                    .map(|time| usual.conditions(time, x, z, elevation))
                    .collect();
                let mean = hours.iter().map(|c| c.temperature).sum::<f64>() / 24.0;
                assert!((mean - typical.temperature).abs() < 1.5, "day {day}");
                *typical = TypicalDay {
                    temperature: mean,
                    snow_depth: hours[0].snow_depth,
                    frozen: f64::from(u8::from(hours[12].frozen)),
                    ..*typical
                };
            }
            assert_eq!(again.frozen_season(), outlook.frozen_season());
            assert_eq!(again.snow_season(covered), outlook.snow_season(covered));
            for (a, b) in again.monthly_temperatures().iter().zip(outlook.monthly_temperatures()) {
                assert!((a - b).abs() < 0.3, "{a} {b}");
            }
        }
    }

    #[test]
    fn a_storm_to_come_is_not_foretold() {
        let climate = climate();
        let usual = climate.usual();
        let (x, z, elevation) = PLACES[0];
        let storm = (0..365 * 24)
            .map(|hour| start(0) + Span::hours(hour))
            .find(|time| climate.at(*time).weather(x, z, elevation).storm)
            .expect("a storm within the year");
        let (real, planned) =
            (climate.conditions(storm, x, z, elevation), usual.conditions(storm, x, z, elevation));
        assert!(real.precipitation >= climate.rules().weather.storm_rate);
        assert_eq!(planned.precipitation, 0.0);
        assert_ne!(real.temperature, planned.temperature);
        assert_eq!((real.sunrise, real.sunset), (planned.sunrise, planned.sunset));
    }

    #[test]
    fn usual_afternoons_are_warmer_than_usual_nights_and_nothing_jumps() {
        let climate = climate();
        let usual = climate.usual();
        let (x, z, elevation) = PLACES[1];
        let at = |hour| usual.conditions(start(0) + Span::hours(hour), x, z, elevation);
        for day in 0..365 {
            assert!(at(day * 24 + 15).temperature > at(day * 24 + 3).temperature);
        }
        for hour in 1..2 * 8760 {
            assert!((at(hour).temperature - at(hour - 1).temperature).abs() < 2.0, "hour {hour}");
        }
    }

    #[test]
    fn places_close_together_share_what_is_worked_out() {
        let climate = climate();
        let usual = climate.usual();
        let ask = |x: f64, elevation: f64| usual.conditions(start(20), x, 0.0, elevation);
        assert_eq!(ask(3000.0, 200.0), ask(3300.0, 205.0));
        // The answer does not depend on which of them was asked about first.
        let other = self::climate();
        assert_eq!(other.usual().conditions(start(20), 3300.0, 0.0, 205.0), ask(3000.0, 200.0));
    }
}
