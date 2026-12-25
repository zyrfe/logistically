//! Surveys and settles a made-up country and draws it: how well a town could live at each
//! place (pale to green), the sea and the rivers, and a dot for each town by its size.
//!
//! `cargo run -p logistically_region --example settle --release -- out.ppm [seed] [real]`
//!
//! The rivers are drawn by hand unless the last word is `real`, when the hydrology finds
//! them from the same ground and sky.
use std::time::Instant;

use glam::DVec2;
use logistically_core::Ground;
use logistically_region::viability::{settle, Layer, Rank, Rules, Viability};
use logistically_region::{hydrology, Hydrology, Waters};

#[path = "../tests/viability_doubles/mod.rs"]
mod doubles;

const PIXELS: usize = 1024;

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().unwrap_or_else(|| "settle.ppm".into());
    let seed = args.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    let half = 524_288.0;
    let rules = Rules::default();
    let country = doubles::Country::new(half);
    let sky = country.sky();
    let begun = Instant::now();
    let real = args.next().is_some_and(|word| word == "real");
    let found = real.then(|| Hydrology::survey(&country, &sky, half, &hydrology::Rules::default()));
    println!("hydrology {:.2} s", begun.elapsed().as_secs_f64());
    let waters: &dyn Waters = found.as_ref().map_or(&country.waters, |found| found);
    let begun = Instant::now();
    let viability = Viability::survey(&country, &sky, waters, half, &rules);
    println!("survey {:.2} s", begun.elapsed().as_secs_f64());
    let begun = Instant::now();
    let towns = settle(seed, &viability, &rules);
    println!("settling {:.0} ms", begun.elapsed().as_secs_f64() * 1e3);

    let in_towns: f64 = towns.iter().map(|t| t.people).sum();
    println!("{} towns, {:.0} people in them, {:.0} in the whole country", towns.len(), in_towns, viability.country_people());
    for rank in [Rank::City, Rank::MarketTown, Rank::Village, Rank::Hamlet] {
        println!("{:4} {}", towns.iter().filter(|t| t.rank == rank).count(), rank.name());
    }
    for n in [1, 2, 3, 5, 10, 30, 100, 300, 1000] {
        if let Some(t) = towns.get(n - 1) {
            println!("no. {n:4}: {:6.0} people at {:4.0}, {:4.0} km: {}", t.people, t.at.x / 1e3, t.at.y / 1e3, t.reasons.join("; "));
        }
    }
    for at in [(0.6, 0.9), (0.45, 0.6), (-0.4, -0.7), (0.8, -0.8), (-0.7, 0.2)] {
        let e = viability.explain(DVec2::new(at.0, at.1) * half).expect("on the map");
        println!("{at:?}: {:.2}, {:.0} people. {}", e.viability, e.people, e.words.join(". "));
    }

    // The combined map with towns, then each layer in a strip below at a quarter the size.
    let small = PIXELS / 5;
    let mut picture = vec![[255u8; 3]; PIXELS * (PIXELS + small)];
    let layers = Layer::ALL.map(|l| viability.layer(l));
    let place = |x: usize, y: usize, n: usize| (DVec2::new(x as f64 + 0.5, y as f64 + 0.5) / n as f64 * 2.0 - 1.0) * half;
    let shade = |v: f32| {
        let mix = |from: f32, to: f32| (from + (to - from) * v.clamp(0.0, 1.0)) as u8;
        [mix(236.0, 20.0), mix(222.0, 120.0), mix(186.0, 50.0)]
    };
    for y in 0..PIXELS {
        for x in 0..PIXELS {
            let at = place(x, y, PIXELS);
            let river = waters.sources(at, 700.0).iter().any(|s| s.fresh());
            picture[y * PIXELS + x] = if country.height(at.x, at.y) <= 0.0 {
                [120, 160, 200]
            } else if river {
                [60, 110, 200]
            } else {
                shade(viability.combined().sample(at).unwrap_or(0.0))
            };
        }
    }
    for (k, layer) in layers.iter().enumerate() {
        for y in 0..small {
            for x in 0..small {
                picture[(PIXELS + y) * PIXELS + k * small + x] = shade(layer.sample(place(x, y, small)).unwrap_or(0.0));
            }
        }
    }
    for town in &towns {
        let (radius, colour) = match town.rank {
            Rank::City => (7.0, [180, 0, 0]),
            Rank::MarketTown => (4.0, [200, 60, 0]),
            Rank::Village => (2.0, [40, 20, 20]),
            Rank::Hamlet => (1.0, [90, 60, 60]),
        };
        let middle = (town.at / half + 1.0) * 0.5 * PIXELS as f64;
        for y in (middle.y - radius).max(0.0) as usize..=((middle.y + radius) as usize).min(PIXELS - 1) {
            for x in (middle.x - radius).max(0.0) as usize..=((middle.x + radius) as usize).min(PIXELS - 1) {
                if DVec2::new(x as f64 + 0.5, y as f64 + 0.5).distance(middle) <= radius {
                    picture[y * PIXELS + x] = colour;
                }
            }
        }
    }
    let mut bytes = format!("P6 {PIXELS} {} 255\n", PIXELS + small).into_bytes();
    bytes.extend(picture.iter().flatten());
    std::fs::write(&out, bytes).expect("the picture can be written");
    println!("{out}");
}
