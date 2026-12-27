//! Where the company of a country game begins, for some seeds: the town, the ground beside
//! it, the simulated towns about it and the businesses that want a line.
//!
//! `cargo run --release -p logistically_sim --example homes -- [seeds...] [preview]`
#[path = "../tests/common/mod.rs"]
mod common;

use glam::DVec2;
use logistically_core::Span;
use logistically_sim::{Commission, Grain, Simulation};
use std::time::Instant;

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let seeds: Vec<u32> = words.iter().filter_map(|w| w.parse().ok()).collect();
    let seeds = if seeds.is_empty() { vec![1870, 7, 42] } else { seeds };
    let grain = if words.iter().any(|w| w == "preview") { Grain::Preview } else { Grain::Full };
    for seed in seeds {
        let start = Instant::now();
        let ground = Commission::of(seed, 1870, grain).groundwork(&mut |_| {});
        let half = start.elapsed().as_secs_f64();
        let start = Instant::now();
        let Some(home) = ground.home() else {
            println!("Seed {seed}: nowhere to begin.");
            continue;
        };
        println!("Seed {seed}, {grain:?}: {home:#?}");
        println!("Groundwork {half:.1} s, home chosen in {:.2} s", start.elapsed().as_secs_f64());
        let start = Instant::now();
        let mut sim = match Simulation::in_country(ground, &mut |_| {}) {
            Ok(sim) => sim,
            Err(refusal) => {
                println!("{refusal}");
                continue;
            }
        };
        println!("The rest and the game in {:.1} s", start.elapsed().as_secs_f64());
        for (stage, seconds) in sim.country().expect("it is in one").timings() {
            println!("  {:28} {seconds:6.2} s", stage.words());
        }
        for (part, digest) in common::founding_digest(&sim) {
            println!("  digest {digest:016x} {part}");
        }
        let at = sim.home().at;
        let steps = [200.0, 500.0, 1_000.0, 2_000.0];
        for out in steps {
            let heights: Vec<f32> = (0..8)
                .map(|k| at + DVec2::from_angle(f64::from(k) * 0.785) * out)
                .map(|p| sim.land.terrain.height_at(p.x, p.y))
                .collect();
            println!("  ground {out} m out: {heights:.0?}");
        }
        let view = sim.country_view().expect("it is in one");
        let count = |n: usize, what: &str| println!("  {n} points in {what}");
        count(view.rivers.iter().map(|r| r.points.len()).sum(), "the map's rivers");
        let all = DVec2::splat(view.half);
        count(sim.country().expect("it is in one").rivers_within(-all, all).iter().map(|r| r.points.len()).sum(), "the rivers whole");
        count(view.borders.iter().map(|b| b.line.len()).sum(), "the map's borders");
        let place = view.settlements.iter().find(|s| s.id == home.town).expect("home is one");
        println!("  {:?}: {:?}", place.rank, place.reasons);
        let river = view.rivers.iter().flat_map(|r| r.points.iter().zip(&r.widths)).min_by(|a, b| a.0.distance(at).total_cmp(&b.0.distance(at)));
        if let Some((p, width)) = river {
            println!("  nearest river {:.1} km off, {width:.0} m wide", p.distance(at) / 1e3);
        }
        let mut towns: Vec<_> = view.settlements.iter().filter(|s| s.own).collect();
        towns.sort_by(|a, b| a.at.distance(at).total_cmp(&b.at.distance(at)));
        println!("  {} of {} settlements simulated:", towns.len(), view.settlements.len());
        for t in &towns {
            let town = sim.towns.town(t.id).expect("it is simulated");
            println!("    {:5.1} km {:12} {:6.0} people, {:4} lots", t.at.distance(at) / 1e3, t.name, t.people, town.plots.len());
        }
        println!("  businesses that want a line:");
        for w in sim.sites().into_iter().filter(|s| s.business.is_some()) {
            println!("    {:5.1} km {} ({}: {})", w.at.distance(at) / 1e3, w.name, w.state, w.why.join("; "));
        }
        for days in [3, 30] {
            let start = Instant::now();
            sim.run_for(Span::days(days));
            println!("  {days} days in {:.0} ms", start.elapsed().as_secs_f64() * 1e3);
        }
    }
}
