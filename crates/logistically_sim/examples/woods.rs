//! The forest of a new country in numbers: how much of the land people have opened, where
//! the logging camps would be and what stands round them, how far a camp's cut reaches, and
//! what the towns and farms clear in twenty years. Prints it all; checks nothing.
//!
//! `cargo run --release -p logistically_sim --example woods -- [seed] [preview] [years]`
use logistically_land::{Biome, Want};
use logistically_sim::{Commission, Grain, Simulation};
use std::f64::consts::PI;
use std::time::Instant;

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let numbers: Vec<u32> = words.iter().filter_map(|w| w.parse().ok()).collect();
    let (seed, years) = (numbers.first().copied().unwrap_or(1870), numbers.get(1).copied().unwrap_or(0));
    let grain = if words.iter().any(|w| w == "preview") { Grain::Preview } else { Grain::Full };
    let begun = Instant::now();
    let mut sim = Simulation::in_country(Commission::of(seed, 1870, grain).groundwork(&mut |_| {}), &mut |_| {}).expect("there is somewhere to begin");
    println!("Seed {seed}, {grain:?}, founded in {:.0} s.", begun.elapsed().as_secs_f64());
    open(&sim);
    report(&sim);

    // A camp of 1870 fells some 26,000 cubic metres in a year with all its hands.
    const A_YEAR: f64 = 26_000.0;
    let camps: Vec<_> = sim.woods_view().expect("it is in a country").places.into_iter().filter(|p| p.town.is_none()).collect();
    for camp in camps {
        let (mut cover, mut hectares, mut said) = (sim.land.cover.clone(), 0.0, Vec::new());
        for year in 1..=20 {
            hectares += cover.fell(&sim.land.terrain, camp.at, camp.reach, Want::Timber(A_YEAR), 1869 + year, false).hectares;
            if [1, 5, 20].contains(&year) {
                // As far as the furthest block cut, by looking out in rings.
                let gone = |r: f64| (0..72).any(|i| {
                    let at = camp.at + glam::DVec2::from_angle(f64::from(i) * PI / 36.0) * r;
                    let of = |c: &logistically_land::Cover| c.timber_within(&sim.land.terrain, at, 45.0);
                    of(&cover) < of(&sim.land.cover)
                });
                let far = (1..=(camp.reach / 60.0) as i32).rev().map(|i| f64::from(i) * 60.0).find(|r| gone(*r)).unwrap_or(0.0);
                said.push(format!("{year} years: {hectares:.0} hectares, to {far:.0} m"));
            }
        }
        println!("  {} at full work: {}", camp.name, said.join("; "));
    }
    if years > 0 {
        let begun = Instant::now();
        let until = 1870 + years as i32;
        while sim.calendar().date(sim.now()).year < until {
            sim.run_for(logistically_core::Span::DAY);
        }
        println!("\n{years} years on, in {:.0} s:", begun.elapsed().as_secs_f64());
        open(&sim);
        report(&sim);
    }
}

/// How much of the land is cleared, all over and round home.
fn open(sim: &Simulation) {
    let woodland = sim.land.cover.woodland();
    for (words, reach, step) in [("the country", 500_000.0f64, 5_000.0), ("the 40 km round home", 40_000.0, 1_000.0)] {
        let about = if reach > 100_000.0 { glam::DVec2::ZERO } else { sim.land.home };
        let n = (reach / step) as i32;
        let (mut land, mut cleared, mut wooded, mut was) = (0.0, 0.0, 0.0, 0.0);
        let mut mix = [0.0; Biome::COUNT];
        for (i, j) in (-n..=n).flat_map(|i| (-n..=n).map(move |j| (i, j))) {
            let at = about + glam::DVec2::new(f64::from(i), f64::from(j)) * step;
            let height = sim.land.terrain.untouched_height_at(at.x, at.y);
            if height <= logistically_core::SEA_LEVEL || sim.land.terrain.water_over(at.x, at.y, height).is_some() {
                continue;
            }
            let natural = woodland.natural_on(at.x, at.y, height, 0.0);
            let share = f64::from(woodland.share_open(at.x, at.y));
            land += 1.0;
            cleared += share;
            mix[natural.biome as usize] += 1.0;
            if natural.canopy >= 0.1 {
                was += 1.0;
                wooded += 1.0 - share;
            }
        }
        println!("Of {words}, {:.1}% is open land by people; {:.0}% grew forest, of which {:.1}% is opened.",
            100.0 * cleared / land, 100.0 * was / land, 100.0 * (1.0 - wooded / f64::max(was, 1.0)));
        let kinds = Biome::ALL.iter().filter(|b| mix[**b as usize] > 0.0).map(|b| format!("{} {:.0}%", b.name(), 100.0 * mix[*b as usize] / land));
        println!("  {}", kinds.collect::<Vec<_>>().join(", "));
    }
}

fn report(sim: &Simulation) {
    let begun = Instant::now();
    let view = sim.woods_view().expect("it is in a country");
    println!("The report took {:.2} s.", begun.elapsed().as_secs_f64());
    for p in &view.places {
        let disc = sim.land.cover.openings().iter().find(|o| p.town.is_some() && o.middle.distance(p.at) < 1.0);
        let kept = disc.map_or(String::new(), |o| format!(", keeps {:.0} hectares open ({:.0} m round)", PI * o.radius * o.radius / 1e4, o.radius));
        println!("  {}: {:.0} hectares and {:.0} m³ within {:.0} km{kept}; has cut {:.0} hectares, {:.0} m³",
            p.name, p.standing.hectares, p.standing.timber, p.reach / 1e3, p.cut_ever.hectares, p.cut_ever.timber);
    }
    for (who, cut) in view.ever {
        println!("  {} so far: {:.0} hectares, {:.0} m³", who.name(), cut.hectares, cut.timber);
    }
    for site in sim.sites().iter().filter(|s| s.business.is_some()) {
        println!("  Prospect: {} ({}), {:.1} km from home", site.name, site.what, site.at.distance(sim.land.home) / 1e3);
    }
}
