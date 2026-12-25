//! A day's bookings for two trains on the opening line, with one loop part-way along it,
//! and what then happened: the sections, what is proposed for the second train once the
//! first is booked, each train's track by the clock, and the turns as they ran.
//!
//! `cargo run --release -p logistically_sim --example meets`
#[path = "../tests/common/mod.rs"]
mod common;

use common::{build_line_to, finish_track, lay_loop, new_game, site_at, terminal_near};
use logistically_core::{GameTime, Span, TimeOfDay, TrainId, Weekdays};
use logistically_sim::{Bought, Frequency, Hours, Simulation, Stop, Timetable};

fn main() {
    let mut sim = new_game();
    let camp_at = site_at(&sim, sim.works_sites("logging_camp")[0]);
    build_line_to(&mut sim, camp_at);
    lay_loop(&mut sim);
    finish_track(&mut sim);
    sim.take_up_track();
    let camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let home = terminal_near(&mut sim, home_at);
    println!("SECTIONS");
    for s in sim.sections() {
        println!("  {:>5.0} m  {}", s.length, s.name);
    }

    let first = sim.line.works_train.unwrap();
    sim.set_service(first, vec![Stop::unload_at(camp), Stop::unload_at(home)]).unwrap();
    sim.run_for(Span::minutes(20));
    let Bought::Train(second) = sim.buy_vehicles(&["loco_4_4_0", "tender_4_4_0", "flatcar"]).unwrap() else {
        panic!("a locomotive at the head makes a train");
    };
    sim.set_service(second, vec![Stop::unload_at(home), Stop::unload_at(camp)]).unwrap();

    // Out at seven, and back from the camp not before twenty to eight.
    let table = Timetable::at(&[TimeOfDay::hm(7, 0)], Weekdays::EVERY_DAY).hold(1, Span::minutes(40));
    sim.set_timetable(second, table).unwrap();
    let hours = Hours::between(TimeOfDay::hm(6, 30), TimeOfDay::hm(20, 0));
    let started = std::time::Instant::now();
    let proposal = sim.propose_timetable(first, Frequency::Daily(1), Weekdays::EVERY_DAY, hours).unwrap();
    println!("\nPROPOSED for Train {}: {} ({:.1} ms)", first.0 + 1, proposal.timetable.words(), started.elapsed().as_secs_f64() * 1e3);
    for words in proposal.words.iter().cloned().chain(proposal.conflicts.iter().map(|c| c.words.clone())) {
        println!("  {words}");
    }
    let same = Timetable::at(&[TimeOfDay::hm(7, 0)], Weekdays::EVERY_DAY);
    println!("\nASKED for 07:00 instead:");
    match sim.set_timetable(first, same) {
        Ok(()) => println!("  it can be done"),
        Err(why) => println!("  {why}"),
    }
    sim.set_timetable(first, proposal.timetable).unwrap();

    for train in [second, first] {
        println!("\nBOOKED for Train {}", train.0 + 1);
        for b in sim.train_bookings(train).unwrap().bookings {
            println!("  {}", b.words);
        }
    }
    // Two days to get to where they begin from.
    let midnight = sim.calendar().next_at(sim.now(), TimeOfDay::MIDNIGHT) + Span::days(2);
    sim.advance((midnight + Span::DAY).0 as f64);
    for train in [second, first] {
        ran(&sim, train, midnight);
    }
}

fn ran(sim: &Simulation, train: TrainId, since: GameTime) {
    let clock = |time: Option<GameTime>| time.map_or_else(|| "-".into(), |t| sim.calendar().time_of_day(t).to_string());
    println!("\nRAN, Train {} (booked / as it was)", train.0 + 1);
    for turn in sim.service_view(train).unwrap().turns.iter().filter(|t| t.booked.is_some_and(|b| b >= since)) {
        for c in &turn.calls {
            println!(
                "  {:<12} arrive {:>5} / {:>5}   leave {:>5} / {:>5}",
                c.name,
                clock(c.booked_arrival),
                clock(c.arrived),
                clock(c.booked_departure),
                clock(c.left)
            );
        }
    }
}
