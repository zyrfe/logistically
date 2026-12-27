//! How well a country's surveyed rivers fit the fine ground, before and after they are led
//! through it, and what the cutting costs.
//! `cargo run --release -p logistically_sim --example watercourses`
use glam::DVec2;
use logistically_land::watercourses::{RiverMouth, RiverPoint, Watercourses, tuning};
use logistically_land::{Terrain, WORLD_HALF};
use logistically_region::hydrology::{Hydrology, Rules};
use logistically_sim::country::surveyed_water;
use std::{sync::Arc, time::Instant};

fn spread(mut v: Vec<f32>) -> String {
    v.sort_by(f32::total_cmp);
    let at = |q: f64| v[((v.len() - 1) as f64 * q) as usize];
    let list: Vec<String> = [0.0, 0.01, 0.1, 0.25, 0.5, 0.75, 0.9, 0.99, 0.999, 1.0].map(|q| format!("{:.1}", at(q))).into();
    format!("{} (least, 1%, 10%, 25%, half, 75%, 90%, 99%, 99.9%, most)", list.join(" / "))
}

fn main() {
    // With "preview", as surveyed for a quick look at a map.
    let rules = if std::env::args().any(|a| a == "preview") { Rules::preview() } else { Rules::default() };
    for seed in if std::env::args().any(|a| a == "worst") { vec![1870] } else { vec![1870, 7, 42] } {
        let sim = logistically_sim::Simulation::new(seed, 1870);
        let open = Terrain::open(seed);
        open.height_at(0.0, 0.0);
        let start = Instant::now();
        let survey = Hydrology::survey(&open, sim.climate(), WORLD_HALF, &rules);
        let surveyed = start.elapsed().as_secs_f64();
        let (rivers, lakes) = surveyed_water(&survey);
        let start = Instant::now();
        let waters = Arc::new(Watercourses::fit(seed, WORLD_HALF, &rivers, &lakes));
        println!("seed {seed}: surveyed in {surveyed:.1} s, fitted in {:.1} s", start.elapsed().as_secs_f64());
        let points = || waters.rivers().iter().flat_map(|r| &r.points);
        println!("  {} rivers, {} points, {:.0} km, {} lakes", waters.rivers().len(), points().count(), waters.rivers().iter().map(|r| r.points.last().unwrap().along).sum::<f64>() / 1000.0, waters.lakes().len());
        let heads: Vec<f64> = waters.rivers().iter().map(|r| r.points[0].surveyed).filter(|s| *s > 500.0).collect();
        println!("  {} rise below a crest the survey did not see, {:.0} km in all, {:.1} km at most", heads.len(), heads.iter().sum::<f64>() / 1000.0, heads.iter().copied().fold(0.0, f64::max) / 1000.0);
        let off_line = |at: DVec2, line: &[RiverPoint]| {
            line.windows(2).map(|w| {
                let run = w[1].at - w[0].at;
                at.distance(w[0].at + run * ((at - w[0].at).dot(run) / run.length_squared()).clamp(0.0, 1.0))
            }).fold(f64::MAX, f64::min)
        };
        for (n, (river, surveyed)) in waters.rivers().iter().zip(&rivers).enumerate() {
            let RiverMouth::River(parent) = surveyed.mouth else { continue };
            let (end, into) = (river.points.last().unwrap(), &waters.rivers()[parent]);
            let off = off_line(end.at, &into.points);
            if off > 1.0 {
                println!("  river {n} ends {off:.0} m from river {parent}, in {:?}, on ground at {:.1} m; that one in {:?}, {:.0} m from its own mouth", river.mouth, end.ground, into.mouth, end.at.distance(into.points.last().unwrap().at));
            }
        }
        println!("  before: {}", spread(rivers.iter().flat_map(|r| &r.points).map(|p| open.height_at(p.at.x, p.at.y) - (p.bank - p.depth + p.usual)).collect()));
        println!("  after:  {}", spread(points().map(|p| p.cut()).collect()));
        let deep: Vec<_> = points().filter(|p| p.cut() > tuning::GORGE).collect();
        println!("  {} points cut deeper than {} m", deep.len(), tuning::GORGE);
        // What sort of country each is in: the relief within 1.5 km, before cutting.
        let relief = |at: DVec2| {
            let round: Vec<f32> = (0..64).map(|i| open.height_at(at.x + f64::from(i % 8 - 4) * 400.0, at.y + f64::from(i / 8 - 4) * 400.0)).collect();
            round.iter().copied().fold(f32::MIN, f32::max) - round.iter().copied().fold(f32::MAX, f32::min)
        };
        let mut kinds = [0; 4];
        deep.iter().for_each(|p| kinds[match relief(p.at) { r if r < 60.0 => 0, r if r < 150.0 => 1, r if r < 400.0 => 2, _ => 3 }] += 1);
        println!("    where the ground within 1.6 km differs by under 60 m, 150 m, 400 m, more: {kinds:?}");
        let mut worst = deep.clone();
        worst.sort_by(|a, b| b.cut().total_cmp(&a.cut()));
        for p in worst.iter().take(4) {
            println!("    {:.0} m at {:.0} {:.0}, relief {:.0} m", p.cut(), p.at.x, p.at.y, relief(p.at));
        }
        if std::env::args().any(|a| a == "worst") {
            let mut all: Vec<(usize, usize)> = waters.rivers().iter().enumerate().flat_map(|(r, river)| (0..river.points.len()).map(move |k| (r, k))).collect();
            all.sort_by(|a, b| waters.rivers()[b.0].points[b.1].cut().abs().total_cmp(&waters.rivers()[a.0].points[a.1].cut().abs()));
            let mut seen = Vec::new();
            for (r, k) in all {
                if seen.contains(&r) || seen.len() > 14 { continue; }
                seen.push(r);
                let river = &waters.rivers()[r];
                println!("    river {r} {:?} from {:?}, point {k} of {}", river.mouth, river.from, river.points.len());
                for p in &river.points[k.saturating_sub(4)..(k + 5).min(river.points.len())] {
                    println!("      {:.0} m ({:.0}): ground {:.0} bank {:.0} width {:.0} at {:.0}", p.along, p.surveyed, p.ground, p.bank, p.width, p.at);
                }
            }
        }
        println!("  widest {:.0} m", points().map(|p| p.width).fold(0.0, f32::max));
        println!("  cut banks above the survey's at the like place: {}", spread(waters.rivers().iter().zip(survey.rivers()).flat_map(|(r, s)| {
            r.points.iter().step_by(5).map(|p| p.bank - s.at(p.surveyed).bank).collect::<Vec<_>>()
        }).collect()));
        println!("  water above the ground by over 3 m at {}, over 10 m at {}", points().filter(|p| p.cut() < -3.0).count(), points().filter(|p| p.cut() < -10.0).count());
        println!("  led away from the surveyed line: {}", spread(waters.rivers().iter().zip(&rivers).flat_map(|(r, s)| {
            r.points.iter().step_by(5).map(|p| s.points.windows(2).map(|w| {
                let run = w[1].at - w[0].at;
                let t = ((p.at - w[0].at).dot(run) / run.length_squared()).clamp(0.0, 1.0);
                p.at.distance(w[0].at + run * t) as f32
            }).fold(f32::MAX, f32::min)).collect::<Vec<_>>()
        }).collect()));
        let land = Terrain::carved(waters.clone());
        let mut apart = Vec::new();
        let mut under = Vec::new();
        for (r, river) in waters.rivers().iter().enumerate() {
            for (k, p) in river.points.iter().enumerate() {
                let off = land.height_at(p.at.x, p.at.y) - p.bed;
                apart.push(off);
                if off.abs() > 3.0 && under.last().is_none_or(|u: &(usize, usize, f32)| u.0 != r) {
                    under.push((r, k, off));
                }
            }
        }
        println!("  {} of {} points with the ground over 1 m off the bed, on {} rivers", apart.iter().filter(|a| a.abs() > 1.0).count(), apart.len(), under.len());
        for (r, k, off) in under.iter().take(8) {
            let river = &waters.rivers()[*r];
            let p = &river.points[*k];
            let near: Vec<(usize, f64, f32)> = waters.rivers().iter().enumerate().filter(|(o, _)| o != r).flat_map(|(o, other)| other.points.iter().map(move |q| (o, q.at.distance(p.at), q.bed))).filter(|n| n.1 < 300.0).collect();
            println!("    river {r} {:?} point {k} of {}: {off:.1} at {:.0}, bed {:.0}; near {:?}", river.mouth, river.points.len(), p.at, p.bed, near.first());
        }
        println!("  ground at the centre line above the bed: {}", spread(apart));
        // Cost, over 64 by 64 samples.
        let time = |at: DVec2, land: &Terrain| {
            let (x, z) = ((at.x / 2.0) as i32 - 32, (at.y / 2.0) as i32 - 32);
            // The quickest of many, for whatever else the machine is doing.
            let once = |_| {
                let start = Instant::now();
                let sum: f32 = (0..64 * 64).map(|i| land.untouched_sample(x + i % 64, z + i / 64)).sum();
                assert!(sum.is_finite());
                start.elapsed().as_nanos() as f64 / 4096.0
            };
            (0..200).map(once).fold(f64::MAX, f64::min)
        };
        let dry = (0..).map(|k| DVec2::new(f64::from(k) * 3_000.0, 40_000.0)).find(|at| !waters.touches(*at, 100.0) && open.height_at(at.x, at.y) > 0.0).unwrap();
        let wide = |low: f32, high: f32| points().find(|p| p.width > low && p.width < high).map(|p| p.at);
        for (name, at) in [("away from water", Some(dry)), ("beside a river 20 m wide", wide(18.0, 22.0)), ("beside one 100 m wide", wide(95.0, 105.0)), ("beside one 500 m wide", wide(480.0, 520.0)), ("in a lake", lakes.iter().zip(waters.lakes()).find_map(|(_, l)| l.shore.first().map(|s| (s[0] + s[s.len() / 2]) * 0.5)))] {
            if let Some(at) = at {
                println!("  {name}: {:.0} ns a sample, {:.0} before", time(at, &land), time(at, &open));
            }
        }
    }
}
