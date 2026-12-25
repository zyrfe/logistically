//! The drifting patterns behind the weather: smooth random fields over the map and time,
//! each a pure function of the seed, so that any moment can be asked for directly.
use crate::column::STEPS_PER_DAY;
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
    /// How the beginning of rain moves where more or less falls than at home.
    pub tails: Tails,
}

impl Pattern {
    pub fn new(seed: u64, rules: &Weather) -> Self {
        let (rain_from, mean_wetness) = tail(rules.wet_hours);
        let tails = Tails::new(rules, rain_from, mean_wetness);
        Pattern { seed, warmth: rules.warmth, storms: rules.storms, rain_from, mean_wetness, tails }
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

/// What makes wet country wet and dry country dry: not only how hard it rains but how
/// often. Where a season has less water than the same season at home, the storm pattern
/// must rise further before rain begins, so that most of the falls home would have had
/// pass over dry, and the rest are lighter.
#[derive(Clone, Debug)]
pub struct Tails {
    /// For evenly spaced logarithms of the water, against home's: how much further the
    /// pattern must rise, in spreads, and the logarithm of its mean wetness, against
    /// home's.
    table: Vec<[f64; 2]>,
    /// What falls at home over many years, against what the rules mean to fall: a few
    /// hundredths short of one, because the pattern's extremes are rarer than the bell
    /// curve's and are cut off between one step of three hours and the next.
    pub home: f64,
}

/// The table runs from this logarithm of the water, by this step, to that one.
const DRIEST: i32 = -6;
const WETTEST: i32 = 3;
const PER_UNIT: i32 = 32;

impl Tails {
    /// `rain_from` and `mean_wetness` are the pattern's own, which are home's.
    fn new(rules: &Weather, rain_from: f64, mean_wetness: f64) -> Self {
        const STEP: f64 = 1e-3;
        let flatness = flatness(&rules.storms);
        let spread = spread_between_steps(&rules.storms);
        let share = |home: f64, n: i32| {
            let water = f64::from(DRIEST) + f64::from(n) / f64::from(PER_UNIT);
            (home * (rules.wet_hours_follow * water).exp()).min(rules.most_wet_hours)
        };
        // The curve added up from its far end, as `tail` does it: each point with the share
        // that lies beyond it and the average excess over it.
        let (mut above, mut excess) = (0.0, 0.0);
        let curve: Vec<[f64; 3]> = (1..=9000)
            .map(|n| {
                let from = 6.0 - STEP * f64::from(n);
                let square = from * from;
                // The bell curve with its shoulders squared by so much (Gram and Charlier).
                let squared = 1.0 + flatness / 24.0 * (square * square - 6.0 * square + 3.0);
                above += STEP * (-square / 2.0).exp() / TAU.sqrt() * squared.max(0.0);
                excess += STEP * above;
                [from * spread, above, excess * spread]
            })
            .collect();
        let point = |passes: &dyn Fn(&[f64; 3]) -> bool| {
            curve.iter().find(|p| passes(p)).unwrap_or(&curve[curve.len() - 1])
        };
        let at_home = point(&|p| p[0] <= rain_from)[1];
        let mut points = curve.iter().peekable();
        let found: Vec<[f64; 2]> = (0..=(WETTEST - DRIEST) * PER_UNIT)
            .map(|n| {
                while points.next_if(|p| p[1] < share(at_home, n)).is_some() {}
                let [from, _, excess] = **points.peek().unwrap_or(&&curve[curve.len() - 1]);
                [from, excess]
            })
            .collect();
        let [from, excess] = found[(-DRIEST * PER_UNIT) as usize];
        let table = found.iter().map(|[f, e]| [f - from, (e / excess).ln()]).collect();
        Tails { table, home: excess / mean_wetness }
    }

    /// For a season with `water` times what home has: how much further the pattern must
    /// rise before it rains, and the mean wetness that leaves, against home's.
    pub fn at(&self, water: f64) -> (f64, f64) {
        let last = self.table.len() - 1;
        let place = ((water.ln() - f64::from(DRIEST)) * f64::from(PER_UNIT)).clamp(0.0, last as f64);
        let below = (place as usize).min(last - 1);
        let part = place - below as f64;
        let ([a, b], [c, d]) = (self.table[below], self.table[below + 1]);
        (a + (c - a) * part, (b + (d - b) * part).exp())
    }
}

/// The spread of the storm pattern as the climate sees it, which is drawn straight between
/// one step and the next and so misses some of the peaks. Found by trying the pattern at
/// many pairs of steps, always the same ones.
fn spread_between_steps(layers: &[Layer; 2]) -> f64 {
    const PAIRS: u64 = 3000;
    let mut rng = Rng::new(0);
    let weights: f64 = layers.iter().map(|layer| layer.weight.powi(2)).sum();
    let unlike: f64 = (0..PAIRS)
        .map(|_| {
            let (days, x, z) = (rng.range(0.0, 1e5), rng.range(-1e8, 1e8), rng.range(-1e8, 1e8));
            let sum = |days: f64| -> f64 {
                let one = |(n, layer): (usize, &Layer)| {
                    layer.weight * patch((n as u64) << 56, layer, days, x, z)
                };
                layers.iter().enumerate().map(one).sum()
            };
            (sum(days) - sum(days + 1.0 / STEPS_PER_DAY as f64)).powi(2)
        })
        .sum::<f64>()
        / (PAIRS as f64 * weights);
    // Between two points alike but for this much, a straight line has on average the
    // spread of either less a sixth of the square of their difference.
    (1.0 - unlike / 6.0).sqrt()
}

/// How much rarer the extremes of a sum of layers are than the bell curve's: its excess
/// kurtosis. That of `bell` is -0.3; blending corners and adding layers brings it nearer
/// to nothing.
fn flatness(layers: &[Layer]) -> f64 {
    const PARTS: i32 = 200;
    let blended = (0..PARTS)
        .map(|n| {
            let t = (f64::from(n) + 0.5) / f64::from(PARTS);
            let t = t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
            let (a, b) = (t * t, (1.0 - t) * (1.0 - t));
            (a * a + b * b) / (a + b).powi(2)
        })
        .sum::<f64>()
        / f64::from(PARTS);
    let squares: f64 = layers.iter().map(|layer| layer.weight.powi(2)).sum();
    let fourths: f64 = layers.iter().map(|layer| layer.weight.powi(4)).sum();
    -0.3 * blended.powi(3) * fourths / (squares * squares)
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
pub(crate) fn bell(draw: u64) -> f64 {
    let sum: u64 = (0..4).map(|n| (draw >> (16 * n)) & 0xFFFF).sum();
    (sum as f64 / 65_536.0 - 2.0) * 3f64.sqrt()
}
