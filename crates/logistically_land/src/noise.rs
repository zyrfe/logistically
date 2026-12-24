//! Gradient noise and the shape of the untouched land.

fn hash(ix: i32, iz: i32, seed: u32) -> u32 {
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

/// Perlin noise, roughly in `[-1, 1]`.
pub fn perlin(x: f64, z: f64, seed: u32) -> f32 {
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
    let (mut sum, mut amplitude, mut total, mut scale) = (0.0, 1.0, 0.0, 1.0);
    for octave in 0..octaves {
        let n = 1.0 - perlin(x * scale, z * scale, seed.wrapping_add(octave * 173)).abs();
        sum += amplitude * n * n;
        total += amplitude;
        amplitude *= 0.5;
        scale *= 2.0;
    }
    sum / total
}

fn smoothstep(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The land before anyone touches it. Broad basins and uplands, rolling hills everywhere,
/// and mountain ranges only where a slow-varying mask allows them, so there is open
/// country to cross and high ground to get round or through.
#[derive(Clone, Copy, Debug)]
pub struct Generator {
    pub seed: u32,
}

impl Generator {
    pub fn height(&self, x: f64, z: f64) -> f32 {
        let s = self.seed;
        // Bend the coordinates a little so features do not line up with the axes.
        let wx = x + 900.0 * f64::from(fbm(x / 6000.0, z / 6000.0, 2, s ^ 0x11));
        let wz = z + 900.0 * f64::from(fbm(x / 6000.0 + 31.7, z / 6000.0 - 12.3, 2, s ^ 0x12));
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
}
