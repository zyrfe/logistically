//! Which way the open country's valleys and its rivers run: by bearing from the nearest of
//! the eight compass points, which are the ways of any grid behind them. Then a picture of
//! each whole country, if a folder is given.
//! `cargo run --release -p logistically_sim --example bearings -- [FOLDER [SUFFIX]]`
use glam::DVec2;
use logistically_land::watercourses::Watercourses;
use logistically_land::{Terrain, WORLD_HALF, relief};
use logistically_region::hydrology::{Hydrology, Rules};
use logistically_sim::country::surveyed_water;

/// Metres of line whose bearing is taken at once.
const CHORD: f64 = 500.0;

/// The line's points this far apart along it.
fn chords(line: &[DVec2]) -> Vec<DVec2> {
    let mut out = vec![line[0]];
    let mut due = CHORD;
    for pair in line.windows(2) {
        let long = pair[0].distance(pair[1]);
        let mut done = 0.0;
        while long - done >= due {
            done += due;
            out.push(pair[0].lerp(pair[1], done / long));
            due = CHORD;
        }
        due -= long - done;
    }
    out
}

fn tell(name: &str, lines: &[Vec<DVec2>]) {
    let mut bins = [0usize; 9];
    let mut runs: Vec<(f64, DVec2)> = Vec::new();
    for line in lines.iter().filter(|l| l.len() > 1) {
        let mut run = (0i32, 0.0);
        for pair in chords(line).windows(2) {
            let bearing = (pair[1] - pair[0]).to_angle().to_degrees().rem_euclid(360.0);
            let point = (bearing / 45.0).round();
            let off = (bearing - point * 45.0).abs();
            bins[((off / 2.5) as usize).min(8)] += 1;
            let same = off <= 2.0 && (run.1 == 0.0 || run.0 == point as i32 % 8);
            run = if same { (point as i32 % 8, run.1 + CHORD) } else { (point as i32 % 8, if off <= 2.0 { CHORD } else { 0.0 }) };
            if run.1 > CHORD {
                if same && runs.last().is_some_and(|r| r.0 + CHORD == run.1) {
                    runs.pop();
                }
                runs.push((run.1, pair[1]));
            }
        }
    }
    let all: usize = bins.iter().sum();
    let shares: Vec<String> = bins.iter().map(|b| format!("{:.1}", 100.0 * *b as f64 / all as f64)).collect();
    runs.sort_by(|a, b| b.0.total_cmp(&a.0));
    let longest: Vec<String> = runs.iter().take(4).map(|r| format!("{:.1} km at {:.0} {:.0}", r.0 / 1e3, r.1.x / 1e3, r.1.y / 1e3)).collect();
    println!("  {name}, {:.0} km: {} %; longest {}", all as f64 * CHORD / 1e3, shares.join(" "), longest.join(", "));
}

fn main() {
    let folder = std::env::args().nth(1);
    let suffix = std::env::args().nth(2).unwrap_or_default();
    for seed in [1870, 7, 42] {
        println!("seed {seed}");
        for least in [40.0, 400.0, 4_000.0] {
            tell(&format!("valley floors draining over {least} square km"), &relief::valley_floors(seed, least));
        }
        let open = Terrain::open(seed);
        let sim = logistically_sim::Simulation::new(seed, 1870);
        let (rivers, lakes) = surveyed_water(&Hydrology::survey(&open, sim.climate(), WORLD_HALF, &Rules::default()));
        let surveyed: Vec<Vec<DVec2>> = rivers.iter().map(|r| r.points.iter().map(|p| p.at).collect()).collect();
        tell("surveyed rivers", &surveyed);
        let waters = Watercourses::fit(seed, WORLD_HALF, &rivers, &lakes);
        let line = |r: &logistically_land::watercourses::River| r.points.iter().map(|p| p.at).collect::<Vec<_>>();
        tell("fitted rivers", &waters.rivers().iter().map(line).collect::<Vec<_>>());
        for (name, low, high) in [("  under 20 m wide", 0.0, 20.0), ("  20 to 80 m", 20.0, 80.0), ("  over 80 m", 80.0, f32::MAX)] {
            let part = waters.rivers().iter().flat_map(|r| {
                let of = |p: &logistically_land::watercourses::RiverPoint| (low..high).contains(&p.width);
                r.points.chunk_by(move |a, b| of(a) == of(b)).filter(move |c| of(&c[0])).map(|c| c.iter().map(|p| p.at).collect())
            });
            tell(name, &part.collect::<Vec<Vec<DVec2>>>());
        }
        if let Some(folder) = &folder {
            picture(&open, &format!("{folder}/whole-{seed}{suffix}.ppm"));
        }
    }
}

/// The whole map from above, lit from the north-west.
fn picture(land: &Terrain, path: &str) {
    const SIDE: usize = 1_024;
    let step = 2.0 * WORLD_HALF / SIDE as f64;
    let at = |i: usize, j: usize| land.height_at((i as f64 + 0.5) * step - WORLD_HALF, (j as f64 + 0.5) * step - WORLD_HALF);
    let mut out = format!("P6 {SIDE} {SIDE} 255\n").into_bytes();
    let heights: Vec<f32> = (0..(SIDE + 1) * (SIDE + 1)).map(|k| at(k % (SIDE + 1), k / (SIDE + 1))).collect();
    for k in 0..SIDE * SIDE {
        let h = |i: usize, j: usize| heights[(k / SIDE + j) * (SIDE + 1) + k % SIDE + i];
        let slope = ((h(1, 0) - h(0, 0)) + (h(0, 1) - h(0, 0))) / step as f32;
        let light = (0.62 + 5.0 * slope).clamp(0.1, 1.2);
        let t = (h(0, 0) / 1_500.0).clamp(0.0, 1.0).sqrt();
        let colour = if h(0, 0) < 0.0 { [60.0, 95.0, 140.0] } else { [120.0 + 110.0 * t, 160.0 + 40.0 * t, 100.0 + 90.0 * t].map(|c| c * light) };
        out.extend(colour.map(|c| c.clamp(0.0, 255.0) as u8));
    }
    std::fs::write(path, out).expect("the picture can be written");
}
