//! What a timetable does for the opening line: the same fortnight run as often as the
//! train can go and then to a timetable, for a mixed train over the whole line and for a
//! passenger train from end to end of it. Prints a table.
//!
//! `cargo run --release -p logistically_sim --example two_a_day`
#[path = "../tests/common/mod.rs"]
mod common;

use common::plans::{TOWN_LINE_GRADE, finish_track_on_credit, lengthen, sensible_opening};
use common::{hire_gangs, new_game, pay_off, site_at, survey_line, terminal_near};
use logistically_core::{Money, Span, TimeOfDay, TrainId, Weekdays};
use logistically_sim::{Frequency, PLAYER, Simulation, Stop, TerminalId};
use std::collections::BTreeMap;

const SETTLE: i64 = 45;
const DAYS: i64 = 14;

/// The sensible plan's log train, from the camp to home and back.
fn mixed() -> (Simulation, TrainId) {
    let mut sim = new_game();
    let train = sensible_opening(&mut sim).log_train;
    let stops = sim.plan_service(&[0, 1].map(TerminalId)).unwrap();
    sim.set_service(train, stops).unwrap();
    (sim, train)
}

/// The same line with the works train and one coach on it, running end to end for
/// people and nothing else.
fn passenger() -> (Simulation, TrainId) {
    let mut sim = new_game();
    let floor = Money::dollars(15_000.0);
    let camp = sim.works_sites("logging_camp")[0];
    let sawmill = sim.works_sites("sawmill")[0];
    let market = sim.site_view(sawmill).unwrap().needs.iter().find(|n| !n.inbound).unwrap().other_end;
    let hired = hire_gangs(&mut sim, 4);
    let ends = [site_at(&sim, camp), site_at(&sim, market)].map(|at| {
        assert!(survey_line(&mut sim.land, at, TOWN_LINE_GRADE), "a way can be surveyed");
        finish_track_on_credit(&mut sim, floor);
        terminal_near(&mut sim, at)
    });
    pay_off(&mut sim, hired);
    let train = sim.line.works_train.unwrap();
    lengthen(&mut sim, train, &["coach"]);
    let people = sim.commodity("passengers").unwrap();
    sim.set_service(train, ends.map(|end| Stop::load_at(end, &[people], false)).to_vec()).unwrap();
    (sim, train)
}

fn report(what: &str, wanted: Option<u32>, (mut sim, train): (Simulation, TrainId)) {
    sim.run_for(Span::days(SETTLE / 3));
    let mut name = "as often as it can".to_string();
    if let Some(n) = wanted {
        let hours = sim.rules.running_hours();
        match sim.propose_timetable(train, Frequency::Daily(n), Weekdays::EVERY_DAY, hours) {
            Ok(p) => {
                name = p.timetable.words();
                sim.set_timetable(train, p.timetable).unwrap();
            }
            Err(refusal) => {
                println!("{what}, {n} a day: {refusal}\n");
                return;
            }
        }
    }
    sim.run_for(Span::days(SETTLE - SETTLE / 3));
    let midnight = sim.calendar().next_at(sim.now(), TimeOfDay::MIDNIGHT);
    sim.advance(midnight.0 as f64);

    let entries = sim.economy.ledger().entries().len();
    let loaded_before = sim.cargo_accounts();
    let mut km = 0.0;
    while sim.now() < midnight + Span::days(DAYS) {
        sim.run_for(Span::seconds(30));
        km += sim.line.railway.train_speed(train).unwrap().abs() * 30.0 / 1000.0;
    }
    let days = DAYS as f64;
    let run = sim.graph_run(train).unwrap();
    let graph = sim.train_graph(&run, midnight, sim.now()).unwrap();
    let calls = graph.calls.iter().filter(|c| c.arrived >= midnight).count();
    let mut income: BTreeMap<String, f64> = BTreeMap::new();
    for e in &sim.economy.ledger().entries()[entries..] {
        let kind = format!("{:?}", e.category);
        if e.to == Some(PLAYER) && (kind == "Freight" || kind == "Fares") {
            *income.entry(kind).or_default() += e.amount.0 as f64 / 100.0;
        }
    }
    let r = &sim.rules;
    let wagons = sim.train_view(train).unwrap().vehicles.len() as f64 - 1.0;
    println!("{what}, {name}");
    println!("  length {:.1} km, turn {:?}", graph.length / 1000.0, sim.turn_time(train).unwrap());
    println!("  a day: {:.1} calls, {:.0} km, fuel ${:.2}, repairs ${:.2}, income {:?}", calls as f64 / days, km / days,
        km / days * r.fuel_per_train_km, km / days * (r.repairs_per_locomotive_km + r.repairs_per_wagon_km * wagons),
        income.iter().map(|(k, v)| format!("{k} ${:.2}", v / days)).collect::<Vec<_>>());
    for a in sim.cargo_accounts() {
        let before = loaded_before.iter().find(|b| b.commodity == a.commodity).map_or(0.0, |b| b.went);
        println!("    {} delivered or used a day: {:.1}", a.name, (a.went - before) / days);
    }
    let view = sim.service_view(train).unwrap();
    let mut aboard: BTreeMap<String, f64> = BTreeMap::new();
    let in_time = |t: &&logistically_sim::TurnView| t.calls.first().and_then(|c| c.left).is_some_and(|l| l >= midnight);
    let turns: Vec<_> = view.turns.iter().filter(in_time).collect();
    for a in turns.iter().flat_map(|t| &t.carried) {
        *aboard.entry(a.name.clone()).or_default() += a.quantity / days;
    }
    println!("  {} turns; put aboard a day: {aboard:.1?}", turns.len());
    if let Some(p) = view.punctuality {
        println!("  {}", p.words);
    }
    println!();
}

fn main() {
    for wanted in [None, Some(1), Some(2), Some(3)] {
        report("Log train", wanted, mixed());
    }
    for wanted in [None, Some(2), Some(4)] {
        report("Passenger train", wanted, passenger());
    }
}
