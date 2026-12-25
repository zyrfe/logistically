//! Twenty years of what the mountains and the rivers do to a railway: founds a country,
//! lays a line under its snow slopes, one over a river and one into a plain that floods,
//! runs the years and tells what struck, against what was advised beforehand.
//!
//! `cargo run -p logistically_sim --example strikes -- [years] [--full] [--time]`
//!
//! `--full` founds the country at the grain games are played with, which has other rivers
//! (the lines were chosen on the preview). `--time` instead times a year of a 50 km line
//! with and without its hazards.
use glam::DVec2;
use logistically_core::{GameTime, Span};
use logistically_land::{EdgeState, Event, Segment, Side, Structure, StructureKind, Survey};
use logistically_sim::*;
use std::time::Instant;

const SEED: u32 = 1870;

const LINES: [(&str, [DVec2; 2]); 3] = [
    ("The mountain line", [DVec2::new(6_560.0, -55_354.0), DVec2::new(7_173.0, -60_317.0)]),
    ("The river line", [DVec2::new(-9_866.0, -71_780.0), DVec2::new(-12_360.0, -76_113.0)]),
    ("The plain line", [DVec2::new(31_896.0, -30_019.0), DVec2::new(36_391.0, -32_208.0)]),
];

/// Lays open track on the ground, with trestles between these distances along it.
fn lay(sim: &mut Simulation, [a, b]: [DVec2; 2], bridges: &[(f64, f64)]) {
    let pieces = (a.distance(b) / 500.0).ceil() as usize;
    let length = a.distance(b) / pieces as f64;
    let point = |k: usize| a.lerp(b, k as f64 / pieces as f64);
    let heights: Vec<f32> = (0..=pieces).map(|k| sim.land.terrain.height_at(point(k).x, point(k).y)).collect();
    let mut node = sim.land.track.add_node(a, heights[0], (b - a).to_angle());
    for k in 0..pieces {
        let segment = Segment::straight(point(k), point(k + 1)).with_heights(heights[k], heights[k + 1]);
        let track = &mut sim.land.track;
        let (edge, next) =
            track.extend(node, Side::Forward, segment, Survey::default(), EdgeState::Open).expect("the node is there");
        let starts = k as f64 * length;
        for (from, to) in bridges.iter().map(|(from, to)| ((from - starts).max(0.0), (to - starts).min(length))) {
            if to - from > 1.0 {
                let mut bridge = Structure::new(StructureKind::Trestle, (from, to), true);
                (bridge.height, bridge.mean_height, bridge.built) = (6.0, 5.0, Some(sim.land.now));
                track.edge_mut(edge).expect("just laid").structures.push(bridge);
            }
        }
        sim.land.events.push(Event::Opened(edge));
        node = next;
    }
    sim.take_up_track();
}

fn new_game() -> Simulation {
    let mut land = Simulation::opening_land(SEED, 1870);
    land.company.funds = Money::dollars(20_000_000.0);
    land.company.crews = 0;
    Simulation::on(land, SEED)
}

fn time_a_long_line(grain: Grain) {
    let long = [DVec2::new(1_200.0, -12_000.0), DVec2::new(11_000.0, -61_000.0)];
    let mut without = new_game();
    lay(&mut without, long, &[]);
    let mut with = new_game();
    with.lay_country_over(grain, &mut |_| {}).expect("a new game has none");
    let begun = Instant::now();
    lay(&mut with, long, &[]);
    println!("50 km looked over in {:.2} s, {} hazards", begun.elapsed().as_secs_f64(), hazards(&with));
    // The first year has the year before to ask the climate for besides.
    for year in 1..=3 {
        let [plain, struck] = [&mut without, &mut with].map(|sim| {
            let (begun, mut slowest) = (Instant::now(), 0.0f64);
            for _ in 0..365 * 24 {
                let hour = Instant::now();
                sim.run_for(Span::HOUR);
                slowest = slowest.max(hour.elapsed().as_secs_f64());
            }
            format!("{:.2} s (slowest hour {:.1} ms)", begun.elapsed().as_secs_f64(), slowest * 1000.0)
        });
        println!("Year {year}: {plain} with no country, {struck} with its hazards");
    }
    let begun = Instant::now();
    with.land.events.extend(with.land.track.edges().last().map(|(id, _)| Event::Opened(id)));
    with.take_up_track();
    println!("Looked over again, as when a piece opens, in {:.0} ms", begun.elapsed().as_secs_f64() * 1000.0);
    let begun = Instant::now();
    with.upkeep();
    println!("The upkeep view takes {:.2} ms", begun.elapsed().as_secs_f64() * 1000.0);
}

fn hazards(sim: &Simulation) -> usize {
    sim.open_line_hazards().iter().map(|l| l.hazards.len()).sum()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let years: i64 = args.iter().find_map(|a| a.parse().ok()).unwrap_or(20);
    let grain = if args.iter().any(|a| a == "--full") { Grain::Full } else { Grain::Preview };
    if args.iter().any(|a| a == "--time") {
        return time_a_long_line(grain);
    }

    let mut sim = new_game();
    let begun = Instant::now();
    sim.lay_country_over(grain, &mut |_| {}).expect("a new game has none");
    println!("The country was founded in {:.1} s.\n", begun.elapsed().as_secs_f64());
    for (name, ends) in LINES {
        let view = sim.hazards_along(&ends).expect("there is a country");
        println!("{name}, as advised before it was built:");
        for h in &view.hazards {
            println!("  {:>5.0} to {:>5.0} m  {:.3} a year  {}", h.from, h.to, h.a_year, h.advice);
        }
        let scoured = view.hazards.iter().filter(|h| h.kind == HazardKind::Scour);
        let bridges: Vec<(f64, f64)> = scoured.map(|h| (h.from - 5.0, h.to + 5.0)).collect();
        lay(&mut sim, ends, &bridges);
    }
    // The rest is what the hazards do, and not old bridges.
    sim.set_renew_as_due(true).expect("the company is sound");

    let (begun, cash) = (Instant::now(), sim.cash());
    sim.advance(GameTime(Span::days(years * 365).0).0 as f64);
    println!("\n{years} years took {:.1} s and {}.\n", begun.elapsed().as_secs_f64(), cash - sim.cash());

    println!("The company's log, hazards only:");
    let words = ["shut the line", "clear again", "held off", "drifted"];
    for line in sim.log().iter().filter(|l| words.iter().any(|w| l.text.contains(w))) {
        println!("  {}: {}", sim.calendar().date(line.time), line.text);
    }

    let record = sim.hazard_record();
    println!("\nThe hazard record: {} struck, {} held off, {:.0} hours, {}", record.struck, record.held, record.hours, record.cost);
    let mut kinds: Vec<(HazardKind, &str, f64, u32, f64, Money)> = Vec::new();
    for (_, l) in &record.stretches {
        println!(
            "  {:<22} {:<28} advised {:>5.2}, struck {:>2}, {:>5.0} h, {}",
            l.name, l.place, l.advised, l.struck, l.hours, l.cost
        );
        match kinds.iter_mut().find(|k| k.0 == l.kind) {
            Some(k) => (k.2, k.3, k.4, k.5) = (k.2 + l.advised, k.3 + l.struck, k.4 + l.hours, k.5 + l.cost),
            None => kinds.push((l.kind, l.name, l.advised, l.struck, l.hours, l.cost)),
        }
    }
    println!("\nBy kind:");
    for (_, name, advised, struck, hours, cost) in kinds {
        println!("  {name:<22} advised {advised:>5.1}, struck {struck:>3}, {hours:>5.0} h, {cost}");
    }
}
