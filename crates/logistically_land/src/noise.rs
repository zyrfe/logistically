//! Gradient noise and the shape of the untouched land.
use crate::relief::{
    self, Point,
    tuning::{HANDOVER, HANDOVER_VALLEY, HANDOVER_WANDER, HOME},
};

pub(crate) fn hash(ix: i32, iz: i32, seed: u32) -> u32 {
    let mut h = seed
        ^ (ix as u32).wrapping_mul(0x8515_7AF5)
        ^ (iz as u32).wrapping_mul(0x27D4_EB2F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

fn gradient(h: u32, x: f32, z: f32) -> f32 {
    const D: f32 = std::f32::consts::SQRT_2;
    match h & 7 {
        0 => x + z,
        1 => x - z,
        2 => -x + z,
        3 => -x - z,
        4 => x * D,
        5 => -x * D,
        6 => z * D,
        _ => -z * D,
    }
}

/// Eight ways that none of the lattice's own lines runs along or across. Where the slopes
/// at both ends of a lattice line lie square to it the noise is nothing all along it, and
/// ridges made of it have a dead straight crest there.
fn turned_gradient(h: u32, x: f32, z: f32) -> f32 {
    const A: f32 = 1.306_563;
    const B: f32 = 0.541_196_1;
    match h & 7 {
        0 => A * x + B * z,
        1 => B * x + A * z,
        2 => -B * x + A * z,
        3 => -A * x + B * z,
        4 => -A * x - B * z,
        5 => -B * x - A * z,
        6 => B * x - A * z,
        _ => A * x - B * z,
    }
}

/// Perlin noise, roughly in `[-1, 1]`.
pub fn perlin(x: f64, z: f64, seed: u32) -> f32 {
    lattice(x, z, seed, gradient)
}

#[inline(always)]
fn lattice(x: f64, z: f64, seed: u32, gradient: impl Fn(u32, f32, f32) -> f32) -> f32 {
    let (fx, fz) = (x.floor(), z.floor());
    let (ix, iz) = (fx as i32, fz as i32);
    let (tx, tz) = ((x - fx) as f32, (z - fz) as f32);
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (u, v) = (fade(tx), fade(tz));
    let a = gradient(hash(ix, iz, seed), tx, tz);
    let b = gradient(hash(ix + 1, iz, seed), tx - 1.0, tz);
    let c = gradient(hash(ix, iz + 1, seed), tx, tz - 1.0);
    let d = gradient(hash(ix + 1, iz + 1, seed), tx - 1.0, tz - 1.0);
    let top = a + (b - a) * u;
    let bottom = c + (d - c) * u;
    top + (bottom - top) * v
}

/// Layered noise in roughly `[-1, 1]`: each octave is twice as fine and half as strong.
pub fn fbm(x: f64, z: f64, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amplitude, mut total, mut scale) = (0.0, 1.0, 0.0, 1.0);
    for octave in 0..octaves {
        sum += amplitude * perlin(x * scale, z * scale, seed.wrapping_add(octave * 131));
        total += amplitude;
        amplitude *= 0.5;
        scale *= 2.0;
    }
    sum / total
}

/// Layered ridges in `[0, 1]`: sharp crests where the noise crosses zero.
pub fn ridged(x: f64, z: f64, octaves: u32, seed: u32) -> f32 {
    ridges(x, z, octaves, |x, z, octave| perlin(x, z, seed.wrapping_add(octave * 173)))
}

fn ridges(x: f64, z: f64, octaves: u32, noise: impl Fn(f64, f64, u32) -> f32) -> f32 {
    let (mut sum, mut amplitude, mut total, mut scale) = (0.0, 1.0, 0.0, 1.0);
    for octave in 0..octaves {
        let n = 1.0 - noise(x * scale, z * scale, octave).abs();
        sum += amplitude * n * n;
        total += amplitude;
        amplitude *= 0.5;
        scale *= 2.0;
    }
    sum / total
}

pub(crate) fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The land before anyone touches it, wholly given by its seed. Round home it is rolling
/// hills with ranges here and there ([`home_shape`]); beyond, the country at large
/// ([`crate::relief`]) with hills and crags of the same kind standing on it.
#[derive(Clone, Copy, Debug)]
pub struct Generator {
    pub seed: u32,
}

/// Bends the coordinates a little so features do not line up with the axes.
pub(crate) fn bend(x: f64, z: f64, s: u32) -> (f64, f64) {
    (
        x + 900.0 * f64::from(fbm(x / 6000.0, z / 6000.0, 2, s ^ 0x11)),
        z + 900.0 * f64::from(fbm(x / 6000.0 + 31.7, z / 6000.0 - 12.3, 2, s ^ 0x12)),
    )
}

/// The land near home, in bent coordinates: broad basins and uplands, rolling hills
/// everywhere, and mountain ranges only where a slow-varying mask allows them. Saved games
/// and scripted plays stand on it, so it may not change by a bit.
pub(crate) fn home_shape(wx: f64, wz: f64, s: u32) -> f32 {
    let continent = fbm(wx / 30_000.0, wz / 30_000.0, 3, s ^ 0x01);
    let range = smoothstep(0.02, 0.45, fbm(wx / 18_000.0, wz / 18_000.0, 3, s ^ 0x02));
    let hills = fbm(wx / 3500.0, wz / 3500.0, 4, s ^ 0x03);
    let detail = fbm(wx / 500.0, wz / 500.0, 3, s ^ 0x04);
    let ridge = ridged(wx / 7000.0, wz / 7000.0, 5, s ^ 0x05);
    60.0 + continent * 140.0
        + hills * (25.0 + 90.0 * range)
        + ridge * ridge * 900.0 * range
        + detail * (2.0 + 6.0 * range)
}

/// The land away from home, in bent coordinates.
fn country_shape(country: Point, wx: f64, wz: f64, s: u32, open: bool) -> f32 {
    // The same hills as home's, so that where the two meet they are one landscape. They
    // stand mostly above the grid's height, which is that of the valley floors.
    let hills = fbm(wx / 3500.0, wz / 3500.0, 4, s ^ 0x03) + 0.3;
    let detail = fbm(wx / 500.0, wz / 500.0, 3, s ^ 0x04);
    let crags = if country.crags > 0.5 {
        let (x, z) = (wx / 7000.0, wz / 7000.0);
        let ridge = if open {
            ridges(x, z, 5, |x, z, octave| lattice(x, z, (s ^ 0x05).wrapping_add(octave * 173), turned_gradient))
        } else {
            ridged(x, z, 5, s ^ 0x05)
        };
        country.crags * ridge * ridge
    } else {
        0.0
    };
    country.height + country.hills * hills + crags + detail * (0.8 + 0.025 * country.hills + 0.006 * country.crags)
}

impl Generator {
    /// The open country's height: the country at large everywhere, the middle of the map
    /// included, with none of the old formula.
    pub fn open_height(&self, x: f64, z: f64) -> f32 {
        let s = self.seed;
        let (country, wx, wz) = relief::with(s, true, |relief| relief.open_at(x, z));
        country_shape(country, wx, wz, s, true)
    }

    pub fn height(&self, x: f64, z: f64) -> f32 {
        let s = self.seed;
        let (wx, wz) = bend(x, z, s);
        let out = x * x + z * z;
        if out <= HOME * HOME {
            return home_shape(wx, wz, s);
        }
        let country = relief::with(s, false, |relief| relief.at(wx, wz));
        let mut own = 1.0;
        if out < (HOME + HANDOVER_WANDER + HANDOVER).powi(2) {
            let wander = 0.5 + 0.5 * f64::from(perlin(x / 40_000.0, z / 40_000.0, s ^ 0x21)).clamp(-1.0, 1.0);
            let from = HOME + HANDOVER_WANDER * wander;
            let sooner = 1.0 + (HANDOVER_VALLEY - 1.0) * country.valley;
            own = smoothstep(0.0, 1.0, ((out.sqrt() - from) / HANDOVER) as f32 * sooner);
            if own <= 0.0 {
                return home_shape(wx, wz, s);
            }
        }
        let country = country_shape(country, wx, wz, s, false);
        if own >= 1.0 {
            return country;
        }
        let home = home_shape(wx, wz, s);
        home + (country - home) * own
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The old generator's heights at 5,109 points within 48 km of the origin, hashed bit
    /// by bit before the map was enlarged.
    #[test]
    fn home_is_what_it_was_to_the_last_bit() {
        for (seed, was) in [
            (1870, 0x75F0_9FF1_B0AE_4BD0),
            (1, 0xD310_33A8_6CD4_1F72),
            (7, 0xD3E4_B052_AEBB_2799),
            (42, 0x09FE_3FEF_3EC3_FCAE),
            (0xDEAD_BEEF, 0x13C8_6B2F_87E8_A88Au64),
        ] {
            let land = Generator { seed };
            let mut hash = 0xCBF2_9CE4_8422_2325u64;
            for iz in -40..=40 {
                for ix in -40..=40 {
                    let (x, z) = (f64::from(ix) * 1187.3 + 0.37 * f64::from(iz), f64::from(iz) * 1193.9);
                    if x * x + z * z > 48_000.0 * 48_000.0 {
                        continue;
                    }
                    for byte in land.height(x, z).to_bits().to_le_bytes() {
                        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3);
                    }
                }
            }
            assert_eq!(hash, was, "seed {seed}");
        }
    }

    /// The whole map of a bare game, home and the country round it, hashed the same way
    /// before the open country's grid was bent. Bare games are saved on it.
    #[test]
    fn a_bare_game_s_whole_country_is_what_it_was_to_the_last_bit() {
        for (seed, was) in [(1870, 0xB5DB_7DAF_9F2B_2DAB), (7, 0x5FB3_841C_83F1_BE65), (42, 0xEB1C_0565_32DD_3E57u64)] {
            let land = Generator { seed };
            let mut hash = 0xCBF2_9CE4_8422_2325u64;
            for iz in -400..=400 {
                for ix in -400..=400 {
                    let (x, z) = (f64::from(ix) * 1297.3 + 0.37 * f64::from(iz), f64::from(iz) * 1301.9);
                    hash = (hash ^ u64::from(land.height(x, z).to_bits())).wrapping_mul(0x0100_0000_01B3);
                }
            }
            assert_eq!(hash, was, "seed {seed}");
        }
    }
}
