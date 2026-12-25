//! What becomes of the rain and snow on each cell: a monthly water balance after
//! Thornthwaite and Mather, with snow and ground water added.
use super::Rules;
use crate::field::Field;
use logistically_core::{Normals, SEA_LEVEL, Sky};

/// Rounds of the year run to settle the stores before the last is kept.
const YEARS: usize = 5;

pub(super) struct Budget {
    /// Millimetres that run off each cell in each month.
    pub runoff: Vec<[f32; 12]>,
    /// Millimetres that open water would lose to the air in each month beyond what falls
    /// on it; negative where it gains.
    pub drying: Vec<[f32; 12]>,
    /// From 0 where rain matches evaporation over the year to 1 in full desert.
    pub aridity: Vec<f32>,
    /// Millimetres a year that reach the ground water and are not drawn up again.
    pub recharge: Vec<f32>,
    /// A bit for each month, January lowest, in which ice bears a loaded wagon.
    pub ice: Vec<u16>,
}

impl Budget {
    pub fn of(heights: &Field<f32>, sky: &dyn Sky, rules: &Rules) -> Budget {
        let count = heights.cells().len();
        let mut out = Budget {
            runoff: Vec::with_capacity(count),
            drying: Vec::with_capacity(count),
            aridity: Vec::with_capacity(count),
            recharge: Vec::with_capacity(count),
            ice: Vec::with_capacity(count),
        };
        for iz in 0..heights.side() {
            for ix in 0..heights.side() {
                let at = heights.centre(ix, iz);
                let elevation = heights.get(ix, iz).max(SEA_LEVEL) as f64;
                let normals = sky.normals(at.x, at.y, elevation);
                let year = year(&normals, rules);
                out.ice.push(ice(&normals.temperature, rules));
                out.runoff.push(year.runoff);
                out.drying.push(year.drying);
                out.aridity.push(year.aridity);
                out.recharge.push(year.recharge);
            }
        }
        out
    }
}

/// The months at whose middle the ice is thick enough, from the frost since it formed.
/// Any month above freezing clears it.
fn ice(temperature: &[f64; 12], rules: &Rules) -> u16 {
    let needed = (rules.ice_bears / rules.ice_growth).powi(2);
    let (mut frost, mut months) = (0.0, 0);
    // Twice round, so that a winter that spans the new year is counted from its start.
    for m in 0..24 {
        let degree_days = -temperature[m % 12] * 30.4;
        if degree_days <= 0.0 {
            frost = 0.0;
            months &= !(1 << (m % 12));
        } else {
            let bears = frost + degree_days / 2.0 >= needed;
            months = months & !(1 << (m % 12)) | u16::from(bears) << (m % 12);
            frost += degree_days;
        }
    }
    months
}

struct Year {
    runoff: [f32; 12],
    drying: [f32; 12],
    aridity: f32,
    recharge: f32,
}

/// Millimetres that well-watered ground gives off in each month, by its mean temperature:
/// Thornthwaite (1948), without the correction for length of day, as a `Sky` does not say
/// how far north it is.
fn evaporation(temperature: &[f64; 12]) -> [f64; 12] {
    let heat: f64 = temperature.iter().filter(|t| **t > 0.0).map(|t| (t / 5.0).powf(1.514)).sum();
    if heat <= 0.0 {
        return [0.0; 12];
    }
    let power = 6.75e-7 * heat.powi(3) - 7.71e-5 * heat.powi(2) + 1.792e-2 * heat + 0.49239;
    temperature.map(|t| {
        if t <= 0.0 {
            0.0
        } else if t < 26.5 {
            16.0 * (10.0 * t / heat).powf(power)
        } else {
            // Above this the power law no longer holds.
            let t = t.min(37.5);
            -415.85 + 32.24 * t - 0.43 * t * t
        }
    })
}

fn year(normals: &Normals, rules: &Rules) -> Year {
    let evaporation = evaporation(&normals.temperature);
    let falls = normals.yearly_precipitation().max(0.0);
    let dries = evaporation.iter().sum::<f64>();
    let aridity = if dries > falls { 1.0 - falls / dries } else { 0.0 };
    let (mut snow, mut soil, mut ground) = (0.0, rules.soil * 0.5, 0.0);
    let mut runoff = [0.0f64; 12];
    let mut recharge = 0.0;
    // What reached the deep ground last year, and comes out evenly through this one.
    let mut deep = 0.0;
    for _ in 0..YEARS {
        let (snow_before, soil_before, ground_before) = (snow, soil, ground);
        let deep_before = std::mem::take(&mut deep);
        recharge = 0.0;
        for m in 0..12 {
            let (t, falls) = (normals.temperature[m], normals.precipitation[m].max(0.0));
            let rain = falls * ((t - rules.snow_below) / (rules.rain_above - rules.snow_below)).clamp(0.0, 1.0);
            snow += falls - rain;
            let melted = (rules.melt * (t - rules.snow_below).max(0.0)).min(snow);
            snow -= melted;

            let direct = rain * rules.direct;
            let water = rain - direct + melted;
            let mut surplus = 0.0;
            if water >= evaporation[m] {
                soil += water - evaporation[m];
                if soil > rules.soil {
                    surplus = soil - rules.soil;
                    soil = rules.soil;
                }
            } else {
                let wanted = evaporation[m] - water;
                let given = soil * (1.0 - (-wanted / rules.soil).exp());
                soil -= given;
                let drawn = ((wanted - given) * rules.drawn_up).min(ground);
                ground -= drawn;
                recharge -= drawn;
            }
            let sunk = surplus * rules.sinking;
            ground += sunk * (1.0 - rules.deep);
            deep += sunk * rules.deep;
            recharge += sunk;
            let springs = ground * rules.springs;
            ground -= springs;
            runoff[m] = direct + surplus - sunk + springs + deep_before / 12.0;
        }
        // Snow that no summer clears would pile up for ever. It leaves as ice does, melting
        // lower down in the warmest months.
        let kept = snow - snow_before;
        if kept > 0.0 {
            snow = snow_before;
            let mut order: [usize; 12] = std::array::from_fn(|m| m);
            order.sort_by(|a, b| normals.temperature[*b].total_cmp(&normals.temperature[*a]));
            for m in &order[..3] {
                runoff[*m] += kept / 3.0;
            }
        }
        if (soil - soil_before).abs() + (ground - ground_before).abs() + (deep - deep_before).abs() + (snow - snow_before).abs() < 0.1 {
            break;
        }
    }
    Year {
        runoff: runoff.map(|r| r as f32),
        drying: std::array::from_fn(|m| (evaporation[m] * rules.open_water - normals.precipitation[m]) as f32),
        aridity: aridity as f32,
        recharge: recharge.max(0.0) as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(year: &Year) -> f32 {
        year.runoff.iter().sum()
    }

    #[test]
    fn no_more_runs_off_than_falls() {
        for (t, p) in [(5.0, 100.0), (15.0, 60.0), (-10.0, 40.0), (25.0, 20.0)] {
            let normals = Normals { temperature: [t; 12], precipitation: [p; 12] };
            let year = year(&normals, &Rules::default());
            assert!(total(&year) <= (12.0 * p * 1.01) as f32, "{t} C, {p} mm: {}", total(&year));
        }
    }

    #[test]
    fn winter_snow_runs_off_in_the_thaw() {
        let mut normals = Normals { temperature: [-8.0; 12], precipitation: [80.0; 12] };
        for (m, t) in [(4, 4.0), (5, 9.0), (6, 12.0), (7, 11.0), (8, 6.0)] {
            normals.temperature[m] = t;
        }
        let year = year(&normals, &Rules::default());
        let peak = (0..12).max_by(|a, b| year.runoff[*a].total_cmp(&year.runoff[*b]));
        assert!(matches!(peak, Some(4 | 5)), "{:?}", year.runoff);
        assert!(year.runoff[1] < year.runoff[5] * 0.2, "{:?}", year.runoff);
    }

    #[test]
    fn ground_that_never_thaws_still_sheds_its_ice() {
        let normals = Normals { temperature: [-5.0; 12], precipitation: [50.0; 12] };
        let year = year(&normals, &Rules::default());
        assert!((total(&year) - 600.0).abs() < 1.0, "{}", total(&year));
    }

    #[test]
    fn springs_outlast_the_rain_in_mild_country_but_not_in_hot() {
        let mut normals = Normals { temperature: [6.0; 12], precipitation: [120.0; 12] };
        normals.precipitation[6] = 0.0;
        assert!(year(&normals, &Rules::default()).runoff[6] > 5.0);
        let mut hot = Normals { temperature: [24.0; 12], precipitation: [0.0; 12] };
        hot.precipitation[0] = 350.0;
        hot.precipitation[1] = 250.0;
        let hot = year(&hot, &Rules::default());
        // Only the trickle from the deep ground is left.
        assert!(hot.runoff[1] > 10.0 && hot.runoff[7] < hot.runoff[1] * 0.02, "{:?}", hot.runoff);
    }
}
