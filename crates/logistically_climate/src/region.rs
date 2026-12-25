//! The regions of the country: where it is wet and where dry, and when in the year the
//! rain comes. A slow pattern fixed by the seed, blind to the terrain; what height does to
//! the rain is added in [`crate::season`].
//!
//! Every seed has one dry quarter and one wet one, some hundreds of kilometres from home
//! and on different sides of it, and a direction in which the rain goes over from winter
//! to summer. Drifts of a seeded noise bend all three. Home itself, about the origin, has
//! none of this and is the reference climate of the [`Rules`].
use crate::pattern::bell;
use crate::rules::{Regions as Tuning, Rules};
use logistically_core::Rng;
use std::f64::consts::TAU;

/// How one place differs from the reference climate of its latitude.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Region {
    /// 0 where the place is exactly like home, 1 where the regions have full play.
    pub share: f64,
    /// Rain and snow of the year, as a multiple of the reference.
    pub water: f64,
    /// How far summer rises above the average in rain, and winter falls below it, where
    /// the regions have full play: negative where the rain comes in winter.
    pub summer_share: f64,
}

impl Region {
    pub const HOME: Region = Region { share: 0.0, water: 1.0, summer_share: 0.0 };
}

/// The regions of one seed. Lengths are in kilometres.
#[derive(Clone, Debug)]
pub struct Regions {
    tuning: Tuning,
    dry: [f64; 2],
    wet: [f64; 2],
    /// The direction towards rain in summer.
    summer: [f64; 2],
    /// In order: bending east and south, moisture broad and fine, and the season.
    drifts: [Drift; 5],
    /// The summer share of the reference climate, from which the seasons depart.
    at_home: f64,
}

impl Regions {
    pub fn new(seed: u64, rules: &Rules) -> Self {
        let tuning = &rules.regions;
        let mut rng = Rng::new(seed ^ 0x5EA5_0000_D257_0000);
        let mut place = |angle: f64| {
            let away = rng.range(tuning.nearest, tuning.farthest);
            [away * angle.cos(), away * angle.sin()]
        };
        let mut turn = Rng::new(seed ^ 0x0DD5_0000_7A2E_0000);
        let toward_dry = turn.range(0.0, TAU);
        let toward_wet = toward_dry + turn.range(1.0 / 3.0, 2.0 / 3.0) * TAU;
        let toward_summer = turn.range(0.0, TAU);
        let (dry, wet) = (place(toward_dry), place(toward_wet));
        let (bend, broad) = (tuning.bend_size, tuning.drift_size);
        let sizes = [bend, bend, broad, broad / 2.0, tuning.season_size];
        Regions {
            dry,
            wet,
            summer: [toward_summer.cos(), toward_summer.sin()],
            drifts: std::array::from_fn(|n| Drift::new(turn.next_u64(), sizes[n])),
            at_home: rules.water.summer_share,
            tuning: tuning.clone(),
        }
    }

    /// `x` and `z` in metres.
    pub fn at(&self, x: f64, z: f64) -> Region {
        let tuning = &self.tuning;
        let place = [x / 1000.0, z / 1000.0];
        let away = place[0].hypot(place[1]);
        if !tuning.varied || away <= tuning.home {
            return Region::HOME;
        }
        let t = ((away - tuning.home) / (tuning.blended - tuning.home)).min(1.0);
        let share = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let [east, south, broad, fine, season] = &self.drifts;
        let bent = [
            place[0] + tuning.bend * east.at(place, away),
            place[1] + tuning.bend * south.at(place, away),
        ];
        let near = |centre: [f64; 2]| {
            let off = (bent[0] - centre[0]).powi(2) + (bent[1] - centre[1]).powi(2);
            (-off / (2.0 * tuning.radius * tuning.radius)).exp()
        };
        let (wet, dry) = (near(self.wet), near(self.dry));
        // The drifts die away towards the middle of each quarter, so that no seed's drift
        // can do away with its desert or its wet country.
        let drifts = broad.at(place, away) + 0.5 * fine.at(place, away);
        let drift = tuning.drift * (1.0 - wet.max(dry)) * drifts;
        let moisture = tuning.wettest * wet - tuning.driest * dry + drift;
        let toward = (bent[0] * self.summer[0] + bent[1] * self.summer[1]) / tuning.season_width
            + tuning.season_drift * season.at(place, away);
        let rise = |t: f64| {
            let t = t.clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let summer_share = if toward > 0.0 {
            self.at_home + (tuning.summer_rain - self.at_home) * rise(toward)
        } else {
            // First home's summer rain is evened out, and beyond that winter's comes in.
            let even = tuning.even_at;
            self.at_home * (1.0 - rise(-toward / even))
                - tuning.winter_rain * rise((-toward - even) / (1.0 - even))
        };
        Region { share, water: (share * moisture).exp(), summer_share }
    }
}

/// A smooth pattern over the map, with a spread of a little under one.
#[derive(Clone, Copy, Debug)]
struct Drift {
    seed: u64,
    size: f64,
    /// Its lattice is turned and shifted, so that nothing runs due east by habit.
    turn: [f64; 2],
    shift: [f64; 2],
    at_home: f64,
}

impl Drift {
    fn new(seed: u64, size: f64) -> Self {
        let mut rng = Rng::new(seed);
        let angle = rng.range(0.0, TAU);
        let shift = [rng.unit(), rng.unit()];
        let mut drift = Drift { seed, size, turn: [angle.cos(), angle.sin()], shift, at_home: 0.0 };
        drift.at_home = drift.raw([0.0, 0.0]);
        drift
    }

    /// The pattern with whatever it has at home taken away about home, so that the country
    /// departs from home's climate gradually. `away` is the distance from home.
    fn at(&self, place: [f64; 2], away: f64) -> f64 {
        self.raw(place) - self.at_home * (-2.0 * (away / self.size).powi(2)).exp()
    }

    fn raw(&self, [x, z]: [f64; 2]) -> f64 {
        let [cos, sin] = self.turn;
        let at = [
            (x * cos - z * sin) / self.size + self.shift[0],
            (x * sin + z * cos) / self.size + self.shift[1],
        ];
        let base = at.map(f64::floor);
        let [u, v] = std::array::from_fn(|n| {
            let t = at[n] - base[n];
            t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
        });
        let corner = |dx: i64, dz: i64| {
            let place = ((base[0] as i64 + dx) as u64).wrapping_mul(0x8CB9_2BA7_2F3D_8DD7)
                ^ ((base[1] as i64 + dz) as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93).rotate_left(21);
            bell(Rng::new(self.seed ^ place).next_u64())
        };
        let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
        mix(mix(corner(0, 0), corner(1, 0), u), mix(corner(0, 1), corner(1, 1), u), v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_is_home_and_nothing_jumps_on_the_way_out() {
        let rules = Rules::default();
        let tuning = &rules.regions;
        for seed in 0..20 {
            let regions = Regions::new(seed, &rules);
            for angle in 0..12 {
                let (sin, cos) = (f64::from(angle) * TAU / 12.0).sin_cos();
                let at = |km: f64| regions.at(km * 1000.0 * cos, km * 1000.0 * sin);
                let mut last = at(tuning.home - 0.01);
                assert_eq!(last, Region::HOME);
                for km in tuning.home as i32 + 1..700 {
                    let here = at(f64::from(km));
                    assert!((here.share - last.share).abs() < 0.04);
                    assert!((here.water / last.water - 1.0).abs() < 0.05, "seed {seed}, {km} km");
                    last = here;
                }
                assert_eq!(last.share, 1.0);
            }
        }
    }
}
