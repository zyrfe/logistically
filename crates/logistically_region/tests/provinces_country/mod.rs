//! A made-up country for the provinces and the holdings: a sea to the west and south-west,
//! wet plains behind it, a mountain belt toward the east and a desert in its lee. Its
//! rivers and towns are found by the real survey and settling.
#![allow(dead_code)]
use glam::DVec2;
use logistically_core::{Conditions, GameTime, Ground, Normals, Sky};
use logistically_region::viability::{self, Settlement, Viability};
use logistically_region::{Courses, Hydrology, hydrology, provinces, settle};

pub struct Land {
    pub seed: u64,
    pub half: f64,
}

impl Land {
    fn knot(&self, x: i64, z: i64, octave: u64) -> f64 {
        let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (z as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ (self.seed * 131 + octave).wrapping_mul(0x1656_67B1_9E37_79F9);
        h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }

    fn noise(&self, x: f64, z: f64, octave: u64) -> f64 {
        let (x0, z0) = (x.floor(), z.floor());
        let ease = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let (tx, tz) = (ease(x - x0), ease(z - z0));
        let at = |a: i64, b: i64| self.knot(x0 as i64 + a, z0 as i64 + b, octave);
        let north = at(0, 0) * (1.0 - tx) + at(1, 0) * tx;
        let south = at(0, 1) * (1.0 - tx) + at(1, 1) * tx;
        north * (1.0 - tz) + south * tz
    }

    fn hills(&self, x: f64, z: f64, wave: f64, octaves: u64, rough: f64, salt: u64) -> f64 {
        (0..octaves).map(|k| rough.powi(k as i32) * self.noise(x / wave * f64::from(1u32 << k), z / wave * f64::from(1u32 << k), salt + k)).sum()
    }

    /// 0 on the plains, 1 in the mountain belt.
    fn belt(&self, x: f64, z: f64) -> f64 {
        let h = self.half;
        let bend = 0.22 * h * self.noise(z / (0.7 * h), 0.3, 60);
        (-((x - 0.32 * h - bend) / (0.17 * h)).powi(2)).exp()
    }
}

impl Ground for Land {
    fn height(&self, x: f64, z: f64) -> f32 {
        let h = self.half;
        let shore = 0.72 * h + 0.2 * h * self.hills(x, z, 0.5 * h, 5, 0.5, 20);
        let inland = (x + shore - 0.12 * z).min(2.0 * h) / h;
        let plain = 420.0 * inland;
        let belt = self.belt(x, z);
        let rough = 60.0 * inland.clamp(0.0, 1.0) + 750.0 * belt;
        (plain + 1100.0 * belt + rough * self.hills(x, z, 0.16 * h, 7, 0.5, 40)) as f32
    }
}

impl Sky for Land {
    fn conditions(&self, _: GameTime, _: f64, _: f64, _: f64) -> Conditions {
        Conditions::FAIR
    }

    fn normals(&self, x: f64, z: f64, elevation: f64) -> Normals {
        let h = self.half;
        // Rain comes off the sea and is spent on the mountains.
        let lee = ((x - 0.25 * h - 0.22 * h * self.noise(z / (0.7 * h), 0.3, 60)) / (0.25 * h)).clamp(0.0, 1.0);
        let rain = (1000.0 - 330.0 * ((x / h + 0.7) / 0.9).clamp(0.0, 1.0)) * (1.0 - 0.82 * lee) + 0.12 * elevation;
        Normals {
            temperature: std::array::from_fn(|m| {
                let season = -(std::f64::consts::TAU * (m as f64 - 0.5) / 12.0).cos();
                8.5 + 4.0 * z / h + 12.5 * season - 0.0065 * elevation
            }),
            precipitation: std::array::from_fn(|m| rain / 12.0 * (1.0 + 0.3 * (std::f64::consts::TAU * (m as f64 - 5.0) / 12.0).cos())),
        }
    }
}

/// The country surveyed and settled.
pub struct Country {
    pub land: Land,
    pub water: Hydrology,
    pub courses: Courses,
    pub viability: Viability,
    pub towns: Vec<Settlement>,
}

impl Country {
    pub fn survey(seed: u64, half: f64, cell: f64) -> Country {
        let land = Land { seed, half };
        let water = Hydrology::survey(&land, &land, half, &hydrology::Rules { cell, ..hydrology::Rules::default() });
        let rules = viability::Rules::default();
        let viability = Viability::survey(&land, &land, &water, half, &rules);
        let towns = settle(seed, &viability, &rules);
        Country { courses: Courses::of(&water), land, water, viability, towns }
    }

    pub fn provinces(&self, rules: &provinces::Rules) -> provinces::Provinces {
        provinces::Provinces::found(self.land.seed, &self.land, &self.water, &self.courses, &self.towns, self.land.half, rules)
    }
}

/// Whether a place is dry land.
pub fn dry(country: &Country, at: DVec2) -> bool {
    use logistically_region::Waters;
    !country.water.is_water(at) && !country.land.is_water(at.x, at.y)
}

/// A small country that is quick to survey, kept for every test in a file, and the rules
/// that cut it into provinces as many as a large one has.
pub fn small() -> &'static Country {
    static SMALL: std::sync::OnceLock<Country> = std::sync::OnceLock::new();
    SMALL.get_or_init(|| Country::survey(1, 131_072.0, 1024.0))
}

pub fn small_rules() -> provinces::Rules {
    provinces::Rules { land: 6_500.0e6, basin: 400.0e6, border_flow: 6.0, front_flow: 4.0, clear_of_towns: 1_500.0, ..provinces::Rules::default() }
}
