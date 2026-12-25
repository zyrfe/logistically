//! What the first year of a new game holds, from its opening day: the ground, the weather
//! and what the company's gang can do each month, then the dates the sensible plan
//! reaches. Prints them; checks nothing.
//!
//! `cargo run --release -p logistically_sim --example opening`
#[path = "../tests/common/mod.rs"]
mod common;

use common::plans::{run_sensibly_to, sensible_opening};
use common::{new_game, site_at, try_order_line_to};
use logistically_core::Span;
use logistically_core::Sky;
use logistically_land::JobStatus;
use logistically_sim::Simulation;
use std::collections::BTreeMap;

/// The first winter of games from different seeds: how much of it the ground is frozen.
fn first_winters() {
    println!("The ground at home in the first winter, by seed");
    let mut frozen_days = Vec::new();
    for seed in 1865..1885 {
        let sim = Simulation::new(seed, 1870);
        let home = sim.land.home;
        let height = f64::from(sim.land.terrain.height_at(home.x, home.y));
        let (mut frozen, mut snowy, mut mean, mut last) = (0, 0, 0.0, None);
        for day in 0..90 {
            let noon = sim.now() + Span::days(day) + Span::hours(12);
            let c = sim.climate().conditions(noon, home.x, home.y, height);
            mean += c.temperature / 90.0;
            snowy += u32::from(c.snow_depth > 0.025);
            if c.frozen {
                frozen += 1;
                last = Some(sim.calendar().date(noon));
            }
        }
        let last = last.map_or("never".into(), |d| d.to_string());
        println!("  seed {seed}: {height:.0} m, frozen {frozen} days of 90, last {last}; snow lying {snowy}; noons average {mean:.1} C");
        frozen_days.push(frozen);
    }
    println!("  on average {:.0} days", f64::from(frozen_days.iter().sum::<u32>()) / frozen_days.len() as f64);
}

/// The line to the first camp, built by the company's gang from the opening day, and how
/// the gang spent its hours.
fn first_line(seed: u32) {
    println!("\nThe first line, seed {seed}");
    let mut sim = Simulation::new(seed, 1870);
    let camp_at = site_at(&sim, sim.works_sites("logging_camp")[0]);
    println!("The camp is {:.1} km off. {}", sim.land.home.distance(camp_at) / 1000.0, sim.outlook_at(camp_at).words);
    if !try_order_line_to(&mut sim, camp_at) {
        println!("No way on could be surveyed the whole way; what was ordered is built.");
    }
    if let Some(done) = sim.construction_forecast(sim.now() + Span::days(700)).finishes {
        println!("Ordered on {}, forecast to finish on {}", sim.date(), sim.calendar().date(done));
    }
    // By half month: working hours by what the first job was at, and what was done.
    let mut told = String::new();
    let mut hours: BTreeMap<String, u32> = BTreeMap::new();
    let (mut frozen, mut snowy, mut looked) = (0, 0, 0);
    while sim.land.track.edges().any(|(_, e)| !e.is_open()) && sim.now() < logistically_core::GameTime(0) + Span::days(400) {
        let date = sim.calendar().date(sim.now());
        let half = format!("{} {}", date.month_name(), if date.day < 16 { "1-15" } else { "16-" });
        if half != told {
            if !told.is_empty() {
                let (planned, building, open) = sim.land.track.lengths();
                let moved: f64 = sim.land.track.edges().map(|(_, e)| e.moved.total()).sum();
                println!(
                    "{told}: frozen {frozen} of {looked} hours, snow lying {snowy}; {hours:?}; {moved:.0} m3 moved, {open:.0} m open, {building:.0} building, {planned:.0} planned, {} in hand",
                    sim.cash()
                );
            }
            (told, hours, frozen, snowy, looked) = (half, BTreeMap::new(), 0, 0, 0);
        }
        sim.run_for(Span::HOUR);
        let sky = sim.weather_at(camp_at);
        looked += 1;
        frozen += u32::from(sky.frozen);
        snowy += u32::from(sky.snow > 2.5);
        let status = sim.land.jobs.first().map(|j| j.status);
        if let Some(status) = status.filter(|s| !matches!(s, JobStatus::OffShift | JobStatus::RestDay)) {
            *hours.entry(format!("{status:?}")).or_default() += 1;
        }
    }
    println!("The line is done, or given up, on {}, {} in hand", sim.date(), sim.cash());

}

fn main() {
    first_winters();
    // A mild winter, a usual one and a hard one.
    for seed in [1870, 1876, 1867] {
        first_line(seed);
    }

    println!("\nThe sensible plan");
    let mut sim = new_game();
    sensible_opening(&mut sim);
    let year = sim.calendar().date(sim.now()).year;
    run_sensibly_to(&mut sim, year + 1, |sim| {
        let s = sim.statements();
        if let Some(s) = s.last() {
            println!("{}: trading {}, {} in hand", s.period, s.trading_profit, s.closing_cash);
        }
    });
    run_sensibly_to(&mut sim, 1872, |_| {});
    for (seen, line) in sim.log().iter().enumerate() {
        let noise = ["Delivered", "Sold lot", "is asking for a railway"].iter().any(|w| line.text.contains(w));
        let first = !sim.log()[..seen].iter().any(|l| l.text.starts_with("Delivered"));
        if !noise || (first && line.text.starts_with("Delivered")) {
            println!("{:>11}  {}", sim.calendar().date(line.time).to_string(), line.text);
        }
    }
    for y in sim.yearly_statements() {
        println!("{}: trading {}, closing cash {}", y.period, y.trading_profit, y.closing_cash);
    }
}
