//! The drifting patterns behind the weather: smooth random fields over the map and time,
//! each a pure function of the seed, so that any moment can be asked for directly.
use crate::rules::{Layer, Weather};
use logistically_core::Rng;
use std::f64::consts::TAU;

/// The state of the passing weather at one place and time.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Passing {
    /// Departure from ordinary warmth, in spreads (standard deviations).
    pub warmth: f64,
    /// How near the sky is to raining, in spreads; it rains above zero.
    pub storm: f64,
}

/// The patterns of one seed, scaled so that the rules' spreads and wet hours come true.
/// Everything here is spread by the bell curve about zero, evenly over the map and time.
#[derive(Clone, Debug)]
pub struct Pattern {
    seed: u64,
    warmth: [Layer; 3],
    storms: [Layer; 2],
    /// How far above its middle the storm pattern is when rain begins, in spreads.
    rain_from: f64,
    /// The average over all hours, wet and dry, of how far above zero `storm` is.
    pub mean_wetness: f64,
}

impl Pattern {
    pub fn new(seed: u64, rules: &Weather) -> Self {
        let (rain_from, mean_wetness) = tail(rules.wet_hours);
        Pattern { seed, warmth: rules.warmth, storms: rules.storms, rain_from, mean_wetness }
    }

    /// `days` since the start of game time; `x` and `z` in metres.
    pub fn at(&self, days: f64, x: f64, z: f64) -> Passing {
        let sum = |layers: &[Layer], salt: u64| {
            let (mut total, mut weights) = (0.0, 0.0);
            for (n, layer) in layers.iter().enumerate() {
                total += layer.weight * patch(self.seed ^ ((salt + n as u64) << 56), layer, days, x, z);
                weights += layer.weight * layer.weight;
            }
            total / weights.sqrt()
        };
        Passing { warmth: sum(&self.warmth, 1), storm: sum(&self.storms, 101) - self.rain_from }
    }
}

/// The point that `share` of a bell curve lies above, and the average over the whole
/// curve of how far above it things are. Found by adding up the curve from its far end.
fn tail(share: f64) -> (f64, f64) {
    const STEP: f64 = 1e-3;
    let (mut from, mut above, mut excess) = (8.0, 0.0, 0.0);
    while above < share && from > -8.0 {
        from -= STEP;
        above += STEP * (-from * from / 2.0).exp() / TAU.sqrt();
        excess += STEP * above;
    }
    (from, excess)
}

/// One layer's value: random values at the corners of a lattice in place and time, blended
/// smoothly between. The lattice travels with the layer. A blend of several values is
/// spread less widely than one alone, so it is widened again to match: without that, a
/// town that happened to lie on a line of the lattice would have wilder weather for ever.
fn patch(seed: u64, layer: &Layer, days: f64, x: f64, z: f64) -> f64 {
    let at = [
        (x / 1000.0 - layer.east * days) / layer.size,
        (z / 1000.0 - layer.south * days) / layer.size,
        days / layer.life,
    ];
    let base = at.map(f64::floor);
    let blend: [f64; 3] = std::array::from_fn(|n| {
        let t = at[n] - base[n];
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    });
    let corner = |dx: i64, dz: i64, dt: i64| {
        let place = ((base[0] as i64 + dx) as u64).wrapping_mul(0x8CB9_2BA7_2F3D_8DD7)
            ^ ((base[1] as i64 + dz) as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93).rotate_left(21)
            ^ ((base[2] as i64 + dt) as u64).wrapping_mul(0xA24B_AED4_963E_E407).rotate_left(42);
        bell(Rng::new(seed ^ place).next_u64())
    };
    let mix = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let sheet = |dt: i64| {
        let near = mix(corner(0, 0, dt), corner(1, 0, dt), blend[0]);
        let far = mix(corner(0, 1, dt), corner(1, 1, dt), blend[0]);
        mix(near, far, blend[1])
    };
    let narrowed: f64 = blend.iter().map(|t| t * t + (1.0 - t) * (1.0 - t)).product();
    mix(sheet(0), sheet(1), blend[2]) / narrowed.sqrt()
}

/// A number near enough from the bell curve with a spread of one: the sum of four even
/// ones, cut from one draw because this is the innermost loop.
fn bell(draw: u64) -> f64 {
    let sum: u64 = (0..4).map(|n| (draw >> (16 * n)) & 0xFFFF).sum();
    (sum as f64 / 65_536.0 - 2.0) * 3f64.sqrt()
}
