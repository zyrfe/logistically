//! The hazards of the whole country at a coarse grain, for a map.
use super::assess::Places;
use super::relief::{guess, snow_lies};
use super::river::{rough_shape, Floods};
use super::*;
use crate::field::Field;
use crate::waters::WaterKind;
use std::collections::HashMap;

/// How bad each hazard is in one square of the country.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Levels {
    /// Strikes a year on a kilometre of line laid across such country without care, by
    /// [`Kind`]. Nothing for cuttings, bridges and culverts, which depend on the line.
    pub per_km: [f32; Kind::ALL.len()],
}

impl Levels {
    pub fn of(&self, kind: Kind) -> f32 {
        self.per_km[kind as usize]
    }

    /// From 0 to 1 for colouring a map, evenly by ratio: nothing at once a century on a
    /// kilometre, and full at twice a year.
    pub fn shade(&self, kind: Kind) -> f32 {
        ((self.of(kind).max(1e-9) / 0.01).ln() / 200f32.ln()).clamp(0.0, 1.0)
    }
}

/// Places looked at along each side of a square, and metres across which slope is taken.
const LOOKS: usize = 3;
const SPAN: f64 = 160.0;
/// Metres on the ground that snow, earth and rock usually run: what turns so many starts a
/// square kilometre into so many crossings of a kilometre of line.
const RUN: [f64; 3] = [300.0, 300.0, 120.0];
/// Metres across the squares, and of height, over which one place's weather serves here.
const PLACE: [f64; 2] = [64_000.0, 200.0];

/// Looks at the country in squares about so many metres across: about 30 heights and one
/// question to the waters for each. A square says what is in it somewhere, not where; for
/// that, assess a line.
pub fn levels(country: &Country, half: f64, cell: f64, rules: &Rules) -> Field<Levels> {
    let mut places = Places::default();
    let mut rivers: HashMap<([u8; 12], usize), Floods> = HashMap::new();
    Field::from_fn(half, cell, |centre| {
        let mut per_km = [0.0f64; Kind::ALL.len()];
        let looks = (LOOKS * LOOKS) as f64;
        let near = country.waters.sources(centre, cell * 0.7 + rules.plain / 2.0);
        for k in 0..LOOKS * LOOKS {
            let at = centre + (DVec2::new((k % LOOKS) as f64 + 0.5, (k / LOOKS) as f64 + 0.5) / LOOKS as f64 - 0.5) * cell;
            let height = country.ground.height(at.x, at.y) as f64;
            if height < 0.0 {
                continue;
            }
            let rise = |dx: f64, dz: f64| (country.ground.height(at.x + dx, at.y + dz) as f64 - height) / SPAN;
            let slope = rise(SPAN, 0.0).hypot(rise(0.0, SPAN)) as f32;
            let angle = (slope as f64).atan().to_degrees();
            let id = places.within(country.sky, at, height, PLACE, rules);
            let place = &places.all[id];
            let ramp = |v: f64, from: f64, to: f64| ((v - from) / (to - from)).clamp(0.0, 1.0);
            let earth = country.earth.map_or_else(|| guess(angle, place), |earth| earth(at));
            let mut add = |kind: Kind, strikes: f64| per_km[kind as usize] += strikes / looks;
            if angle > rules.earth_slope[0] {
                let trees = if earth.wooded { rules.in_trees } else { 1.0 };
                // One release to a slab 200 m square.
                let starts = snow_lies(angle, rules) * trees * rules.large * 25.0 * place.yearly_trigger(Kind::Avalanche);
                add(Kind::Avalanche, starts * RUN[0] / 1_000.0);
                if earth.rock {
                    let starts = rules.rockfalls * ramp(angle, rules.rock_slope[0], rules.rock_slope[1]) * place.yearly_trigger(Kind::Rockfall) / 12.0;
                    add(Kind::Rockfall, starts * RUN[2] / 1_000.0);
                } else {
                    let steep = ramp(angle, rules.earth_slope[0], rules.earth_slope[1]) * (earth.soil as f64 / 1.5).min(1.0);
                    let starts = rules.slides * steep * place.yearly_trigger(Kind::Slide) / 12.0;
                    add(Kind::Slide, starts * RUN[1] / 1_000.0);
                }
            }
            let open = if earth.wooded { 0.3 } else { 1.0 } * (1.5 - slope as f64 / rules.open_slope as f64).clamp(0.0, 1.0);
            add(Kind::Drift, open * rules.drift_level * place.yearly_trigger(Kind::Drift));

            // The river nearest this place, of those near the square.
            let river = near.iter().filter(|s| s.kind == WaterKind::River && s.flow.most() > 0.0);
            let Some(river) = river.min_by(|a, b| a.at.distance(at).total_cmp(&b.at.distance(at))) else { continue };
            let bank = country.banks.and_then(|b| b(river.at)).unwrap_or_else(|| country.ground.height(river.at.x, river.at.y)) as f64;
            if height - bank > 12.0 {
                continue;
            }
            let hills = places.within(country.sky, river.at, bank + rules.catchment_above, PLACE, rules);
            let shape = rough_shape(&river.flow);
            let floods = rivers.entry((shape, hills)).or_insert_with(|| Floods::of(shape, &places.all[hills], rules));
            let times = floods.reaching(height - bank, floods.full_depth(river.flow.most() as f64, rules), rules);
            per_km[Kind::Flood as usize] += floods.rate(times).mean() as f64 * 12.0 / looks;
            let place = &places.all[id];
            let wet = place.yearly / (20.0 * place.mean_temperature + 140.0).max(140.0);
            if wet >= rules.marsh_wet && slope < rules.marsh_slope && height - bank < rules.marsh_above as f64 {
                per_km[Kind::SoftGround as usize] += rules.sinkings * place.yearly_trigger(Kind::SoftGround) / 12.0 / looks;
            }
        }
        Levels { per_km: per_km.map(|v| v as f32) }
    })
}
