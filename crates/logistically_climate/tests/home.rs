//! Home, the country within 48 km of the origin, has the weather it had before the wider
//! country was given regions: to the bit, at every time.
use logistically_climate::{Climate, Rules};
use logistically_core::{Calendar, Conditions, GameTime, Rng, Sky};

const HOME: f64 = 48_000.0;

/// Times in five years, one of them before the game begins, and places at home. Few
/// years and few heights, because each costs the climate a year's reckoning.
fn questions() -> Vec<(GameTime, f64, f64, f64)> {
    let mut rng = Rng::new(48);
    (0..4000)
        .map(|n| {
            // Every fourth place is on the very edge.
            let from = if n % 4 == 0 { HOME } else { HOME * rng.unit().sqrt() };
            let angle = rng.range(0.0, std::f64::consts::TAU);
            let year = [-3, 0, 1, 6, 20][rng.below(5)] as f64;
            let time = GameTime(((year + rng.unit()) * 3.155e7) as i64);
            let height = [-20.0, 0.0, 85.0, 310.0, 1240.0, 3125.0, 5000.0][rng.below(7)];
            (time, from * angle.cos(), from * angle.sin(), height)
        })
        .collect()
}

fn mix(digest: u64, bits: u64) -> u64 {
    (digest ^ bits).wrapping_mul(0x0000_0100_0000_01B3).rotate_left(17)
}

fn digest(sky: &dyn Sky, few: usize) -> u64 {
    questions().iter().step_by(few).fold(0xCBF2_9CE4_8422_2325, |sum, q| {
        let c: Conditions = sky.conditions(q.0, q.1, q.2, q.3);
        let flags = u64::from(c.frozen) * 2 + u64::from(c.daylight);
        [c.temperature, c.snow_depth, c.precipitation, c.sunrise, c.sunset]
            .iter()
            .fold(mix(sum, flags), |sum, value| mix(sum, value.to_bits()))
    })
}

/// Recorded on 25 December 2026, from the climate as it was before it had regions. The
/// sines and cosines of another system may differ in the last bit, so only there.
#[test]
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn home_has_the_weather_it_always_had() {
    for (seed, latitude, weather, usual) in RECORDED {
        let sky = Climate::new(seed, Calendar::new(1870), latitude);
        let now = (digest(&sky, 1), digest(&sky.usual(), 400));
        assert_eq!(now, (weather, usual), "seed {seed} at {latitude}: {now:#x?}");
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const RECORDED: [(u64, f64, u64, u64); 4] = [
    (1, 43.0, 0x8d1d_3381_9a28_79c1, 0x2686_c477_db43_50dd),
    (1870, 43.0, 0x4eb0_2d1b_3701_d411, 0x72bd_4c46_37e2_0c57),
    (7, 45.0, 0x82f1_8c60_9e44_79a0, 0x0c82_2c87_ad20_52ab),
    (99, -45.0, 0xd99d_8865_ff59_2f5f, 0x252b_bf16_7aee_c606),
];

/// The same against the climate with its regions left out, which is what it was before.
/// This holds on any system.
#[test]
fn home_is_as_it_would_be_with_no_regions() {
    let mut rules = Rules::default();
    rules.regions.varied = false;
    for seed in [3, 1870] {
        let sky = Climate::new(seed, Calendar::new(1870), 43.0);
        let even = Climate::with_rules(seed, Calendar::new(1870), 43.0, rules.clone());
        for (time, x, z, elevation) in questions() {
            assert_eq!(sky.conditions(time, x, z, elevation), even.conditions(time, x, z, elevation));
            assert_eq!(sky.normals(x, z, elevation), even.normals(x, z, elevation));
        }
    }
}
