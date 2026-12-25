//! What the open country is like: how far it differs from the country round the old home,
//! what its middle is like, and what a height costs.
//! `cargo run --release -p logistically_land --example open_country`
use logistically_land::{Terrain, WORLD_HALF};
use std::{cmp::Reverse, collections::BinaryHeap, time::Instant};

fn spread(mut v: Vec<f32>) -> String {
    v.sort_by(f32::total_cmp);
    let at = |q: f64| v[((v.len() - 1) as f64 * q) as usize];
    format!("{:.1} / {:.1} / {:.1} / {:.1} / {:.1}", at(0.0), at(0.1), at(0.5), at(0.9), at(1.0))
}

fn main() {
    for seed in [1870, 7, 42] {
        let (old, open) = (Terrain::new(seed), Terrain::open(seed));
        println!("seed {seed}");
        for (near, far) in [(0.0, 48.0), (48.0, 100.0), (100.0, 200.0), (200.0, 350.0), (350.0, 800.0)] {
            let (mut all, mut same, mut apart, mut coast) = (0, 0, Vec::new(), 0);
            let step = 3_000.0;
            let n = (WORLD_HALF / step) as i32;
            for (i, j) in (-n..=n).flat_map(|i| (-n..=n).map(move |j| (i, j))) {
                let (x, z) = (f64::from(i) * step, f64::from(j) * step);
                let r = x.hypot(z) / 1000.0;
                if r < near || r >= far {
                    continue;
                }
                let (a, b) = (old.height_at(x, z), open.height_at(x, z));
                all += 1;
                same += usize::from(a.to_bits() == b.to_bits());
                coast += usize::from((a < 0.0) != (b < 0.0));
                apart.push((a - b).abs());
            }
            println!("  {near}-{far} km: {:.1}% the same bit for bit, {:.2}% sea in one only, apart {}", 100.0 * same as f64 / all as f64, 100.0 * coast as f64 / all as f64, spread(apart));
        }
        for (name, land) in [("old", &old), ("open", &open)] {
            // Heights every 200 m, and what fills if every hollow is filled to its brim.
            const STEP: f64 = 200.0;
            let n = 400i32;
            let side = (2 * n + 1) as usize;
            let at = |k: usize| ((k % side) as f64 - f64::from(n), (k / side) as f64 - f64::from(n));
            let heights: Vec<f32> = (0..side * side).map(|k| land.height_at(at(k).0 * STEP, at(k).1 * STEP)).collect();
            let mut level = vec![f32::INFINITY; side * side];
            let mut queue = BinaryHeap::new();
            let key = |h: f32| ((h + 1000.0) * 1000.0) as i64;
            for k in 0..side * side {
                let (x, z) = (k % side, k / side);
                if x == 0 || z == 0 || x == side - 1 || z == side - 1 || heights[k] < 0.0 {
                    level[k] = heights[k];
                    queue.push(Reverse((key(level[k]), k)));
                }
            }
            while let Some(Reverse((_, k))) = queue.pop() {
                let (x, z) = ((k % side) as i32, (k / side) as i32);
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                    let (nx, nz) = (x + dx, z + dz);
                    if nx < 0 || nz < 0 || nx >= side as i32 || nz >= side as i32 {
                        continue;
                    }
                    let j = nz as usize * side + nx as usize;
                    if level[j].is_infinite() {
                        level[j] = heights[j].max(level[k]);
                        queue.push(Reverse((key(level[j]), j)));
                    }
                }
            }
            let mid: Vec<usize> = (0..side * side).filter(|&k| at(k).0.hypot(at(k).1) * STEP < 60_000.0).collect();
            let share = |f: &dyn Fn(usize) -> bool| 100.0 * mid.iter().filter(|&&k| f(k)).count() as f64 / mid.len() as f64;
            let slope = |k: usize| {
                let (x, z) = (at(k).0 * STEP, at(k).1 * STEP);
                ((land.height_at(x + 50.0, z) - land.height_at(x - 50.0, z)) / 100.0).hypot((land.height_at(x, z + 50.0) - land.height_at(x, z - 50.0)) / 100.0)
            };
            println!(
                "  {name}, within 60 km: heights {}, flatter than 2% {:.0}%, over 10% {:.0}%, sea {:.1}%, in hollows over 1 m deep {:.1}%, over 5 m {:.1}%, over 20 m {:.1}%, deepest {:.0} m",
                spread(mid.iter().map(|&k| heights[k]).collect()),
                share(&|k| slope(k) < 0.02), share(&|k| slope(k) > 0.1), share(&|k| heights[k] < 0.0),
                share(&|k| level[k] > heights[k] + 1.0), share(&|k| level[k] > heights[k] + 5.0), share(&|k| level[k] > heights[k] + 20.0),
                mid.iter().map(|&k| level[k] - heights[k]).fold(0.0, f32::max),
            );
        }
        for (name, land, x) in [("old home", &old, 0), ("old country", &old, 125_000), ("open middle", &open, 0), ("open country", &open, 125_000)] {
            let (start, mut sum) = (Instant::now(), 0.0);
            for i in 0..256 * 256 {
                sum += land.sample(x + i % 256, i / 256);
            }
            println!("  {name}: {:.0} ns a sample ({sum:.0})", start.elapsed().as_nanos() as f64 / 65_536.0);
        }
    }
}
