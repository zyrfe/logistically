//! The opening line, camp to home, under period running: what the first train can take,
//! how long a turn takes, and what the winters do to it. Run with
//! `cargo run --release -p logistically_sim --example winter [latitude]`.
#[path = "../tests/common/mod.rs"]
mod common;
use common::*;
use logistically_sim::*;
use logistically_core::Span;

fn main() {
    let mut sim = new_game();
    let camp = sim.works_sites("logging_camp")[0];
    let camp_at = site_at(&sim, camp);
    println!("{}: {}", sim.date(), sim.outlook_at(camp_at).words);
    println!("Outlook: {:?}", sim.outlook_at(camp_at));
    let days = build_line_to(&mut sim, camp_at);
    println!("Line open after {days} days");
    let at_camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let at_home = terminal_near(&mut sim, home_at);
    agree_rate(&mut sim, camp, 0);
    let (logs, people) = (sim.commodity("logs").unwrap(), sim.commodity("passengers").unwrap());
    let train = sim.line.works_train.unwrap();
    let stops = vec![
        Stop::load_at(at_camp, &[logs, people], true).at_most(Span::hours(12)),
        Stop::load_at(at_home, &[people], false),
    ];
    let quiet = std::env::args().any(|a| a == "none");
    if !quiet {
        sim.set_service(train, stops).unwrap();
        plans::lengthen(&mut sim, train, &["log_car", "log_car", "log_car", "log_car", "coach"]);
    }
    if let Some(r) = sim.tonnage_rating(train) {
        println!("{}", r.words);
        for leg in &r.legs {
            println!("  {:?} to {:?}: {:.2}% {:.0} t, {:.0} t of load", leg.from, leg.to, leg.grade * 100.0, leg.tonnes, leg.payload);
        }
        println!("Before running: {:?}", sim.turn_time(train));
    }
    // By month: hours slowed, shut and iced, what digging cost, turns made.
    let mut month = String::new();
    let mut row = [0.0f64; 5];
    let (mut turns, mut last) = (0, None);
    while sim.calendar().date(sim.now()).year < 1873 {
        sim.run_for(Span::HOUR);
        let date = sim.calendar().date(sim.now());
        let named = format!("{} {}", date.month_name(), date.year);
        if named != month {
            if row[..3].iter().any(|n| *n > 0.0) || month.starts_with("Jul") {
                println!("{month}: slowed {} h, shut {} h, iced {} h; deepest on rails {:.0} cm; {turns} turns", row[0], row[1], row[2], row[3]);
            }
            (month, row, turns) = (named, [0.0; 5], 0);
        }
        let w = sim.line_weather();
        row[0] += f64::from(w.slowed > 0.0);
        row[1] += f64::from(w.shut > 0.0);
        row[2] += f64::from(w.iced > 0.0);
        row[3] = row[3].max(w.deepest);
        let next = sim.train_view(train).and_then(|t| t.next_stop);
        turns += u32::from(next == Some(1) && last != Some(1));
        last = next;
    }
    println!("After running: {:?}", sim.turn_time(train));
    for line in sim.log() {
        let t = &line.text;
        if ["now", "nail", "stall", "no way", "open again", "too long"].iter().any(|w| t.contains(w)) {
            println!("{} {}", sim.calendar().date(line.time), t);
        }
    }
    let line = sim.line_account();
    println!("{line:?}");
}
