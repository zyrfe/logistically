//! What a year's rain and warmth let the ground grow, by a monthly account of the water in
//! the soil.
use logistically_core::Normals;

use super::rules::Rules;

/// How the year goes for a farmer.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FarmYear {
    /// Months both warm and moist enough for crops with nothing but rain. A month that is
    /// barely one or the other counts in part, so that the country has no hard edges.
    pub growing_months: f64,
    /// Months warm enough, if water were brought, counted the same way.
    pub warm_months: f64,
    /// Share of the water that crops could use in the warm months that rain and soil give.
    pub moisture: f64,
    /// Rain over what the air could take up in the year: under 0.2 is desert.
    pub aridity: f64,
}

/// Millimetres of water the air could take up in a month at this mean temperature, by
/// Thornthwaite's formula (1948) with every month counted as twelve-hour days, and by
/// Willmott's for months above 26.5 C.
fn thirst(temperature: f64, heat_index: f64) -> f64 {
    if temperature <= 0.0 || heat_index <= 0.0 {
        0.0
    } else if temperature > 26.5 {
        let t = temperature.min(38.0);
        -415.85 + 32.24 * t - 0.43 * t * t
    } else {
        let i = heat_index;
        let power = 6.75e-7 * i.powi(3) - 7.71e-5 * i * i + 1.792e-2 * i + 0.492_39;
        16.0 * (10.0 * temperature / i).powf(power)
    }
}

impl FarmYear {
    pub fn of(normals: &Normals, rules: &Rules) -> FarmYear {
        let index: f64 = normals.temperature.iter().map(|t| (t.max(0.0) / 5.0).powf(1.514)).sum();
        let need = normals.temperature.map(|t| thirst(t, index));
        // The first year fills the soil; the second is counted.
        let mut soil = 0.0;
        let mut used = [0.0; 12];
        for month in (0..12).chain(0..12) {
            let wet = soil + normals.precipitation[month];
            used[month] = wet.min(need[month]);
            soil = (wet - used[month]).min(rules.soil_water);
        }
        // How far a month is past a level, spread evenly over a band about it.
        let past = |value: f64, level: f64, band: f64| ((value - level) / band + 0.5).clamp(0.0, 1.0);
        let warm: [f64; 12] =
            std::array::from_fn(|m| past(normals.temperature[m], rules.growing_temperature, rules.growing_band));
        let moist = |m: usize| past(used[m] / need[m].max(1.0), rules.growing_moisture, 0.4);
        let wanted: f64 = (0..12).map(|m| warm[m] * need[m]).sum();
        let had: f64 = (0..12).map(|m| warm[m] * used[m]).sum();
        let thirsty: f64 = need.iter().sum();
        FarmYear {
            growing_months: (0..12).map(|m| warm[m] * moist(m)).sum(),
            warm_months: warm.iter().sum(),
            moisture: if wanted > 0.0 { had / wanted } else { 0.0 },
            // Where the air takes up next to nothing, any rain is plenty.
            aridity: normals.yearly_precipitation() / thirsty.max(100.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn year(mean: f64, swing: f64, rain: f64) -> FarmYear {
        let temperature = std::array::from_fn(|m| {
            mean - swing * (std::f64::consts::TAU * m as f64 / 12.0).cos()
        });
        FarmYear::of(&Normals { temperature, precipitation: [rain; 12] }, &Rules::default())
    }

    #[test]
    fn a_mild_wet_year_grows_crops_most_of_the_year() {
        let farm = year(10.0, 9.0, 70.0);
        assert!(farm.growing_months >= 7.0, "{farm:?}");
        assert!(farm.aridity > 1.0 && farm.moisture > 0.9, "{farm:?}");
    }

    #[test]
    fn a_desert_year_is_warm_and_grows_nothing() {
        let farm = year(22.0, 10.0, 6.0);
        assert!(farm.growing_months < 0.5, "{farm:?}");
        assert!(farm.warm_months > 11.0);
        assert!(farm.aridity < 0.2, "{farm:?}");
    }
}
