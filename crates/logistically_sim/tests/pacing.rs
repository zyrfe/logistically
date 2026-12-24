//! How long trains stand at their calls: station work takes its time, a mixed train
//! waits for freight only so long, and a train with nothing to carry does not shuttle
//! back and forth without a pause.
mod common;

use common::{build_line_to, new_game, site_at, terminal_near};
use logistically_core::{Money, Span, TrainId};
use logistically_economy::Category;
use logistically_rail::TrainStatus;
use logistically_sim::{PLAYER, Simulation, Stop};

/// Runs for `hours`, looking every half minute, and returns how long the train stood at
/// each call it left, in seconds.
fn calls(sim: &mut Simulation, train: TrainId, hours: i64) -> Vec<i64> {
    const LOOK: i64 = 30;
    let mut stood = Vec::new();
    let mut since: Option<i64> = None;
    let mut bound = sim.train_view(train).unwrap().next_stop;
    for look in 0..hours * 3600 / LOOK {
        sim.run_for(Span::seconds(LOOK));
        let now = look * LOOK;
        let standing = sim.line.railway.train_status(train) == Some(TrainStatus::WaitingForRelease);
        if standing && since.is_none() {
            since = Some(now);
        }
        let next = sim.train_view(train).unwrap().next_stop;
        if next != bound {
            bound = next;
            if let Some(from) = since.take() {
                stood.push(now - from);
            }
        }
    }
    stood
}

#[test]
fn a_train_with_nothing_to_carry_still_stands_a_while_at_each_call() {
    let mut sim = new_game();
    let camp_at = site_at(&sim, sim.works_sites("logging_camp")[0]);
    build_line_to(&mut sim, camp_at);
    let at_camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let at_home = terminal_near(&mut sim, home_at);
    let train = sim.line.works_train.unwrap();
    sim.set_service(train, vec![Stop::unload_at(at_home), Stop::unload_at(at_camp)]).unwrap();

    let stood = calls(&mut sim, train, 12);
    let dwell = sim.rules.stop_dwell as i64;
    assert!(stood.len() >= 6, "the train kept running: {stood:?}");
    // Looked at every half minute, so a call can seem that much shorter than it was.
    assert!(stood.iter().all(|s| *s >= dwell - 60), "a call was cut short of {dwell} s: {stood:?}");
    // Six and a half kilometres each way: nowhere near a call every few minutes.
    assert!(stood.len() <= 12 * 3600 / dwell as usize, "too many calls in twelve hours: {}", stood.len());
}

#[test]
fn a_mixed_train_waits_for_freight_only_so_long() {
    let mut sim = new_game();
    let camp = sim.works_sites("logging_camp")[0];
    let camp_at = site_at(&sim, camp);
    build_line_to(&mut sim, camp_at);
    let at_camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let at_home = terminal_near(&mut sim, home_at);
    let train = sim.line.works_train.unwrap();

    // The camp's terminal is also a town's station, so the plan takes people as well as
    // logs there, and the wait for logs has a limit.
    let stops = sim.plan_service(&[at_camp, at_home]).unwrap();
    let longest = Span::seconds((sim.rules.mixed_train_wait_hours * 3600.0) as i64);
    assert!(stops[0].wait_for_full, "{:?}", stops[0]);
    assert_eq!(stops[0].longest_wait, Some(longest), "{:?}", stops[0]);
    assert!(!stops[1].wait_for_full, "nothing but people and mail is loaded at home: {:?}", stops[1]);

    // Nobody has agreed to carry the camp's logs, so it cuts none: the train waits its
    // limit at the camp and then goes on, rather than standing there for ever.
    sim.set_service(train, stops).unwrap();
    let stood = calls(&mut sim, train, 60);
    let longest_stood = stood.iter().copied().max().unwrap_or(0);
    assert!(stood.len() >= 4, "the train stood for ever: {stood:?}");
    assert!((longest_stood - longest.0).abs() <= 900, "it waited {longest_stood} s, not {} s: {stood:?}", longest.0);
}

#[test]
fn travellers_get_off_at_a_platform_crowded_with_people_waiting_to_leave() {
    let mut sim = new_game();
    let camp_at = site_at(&sim, sim.works_sites("logging_camp")[0]);
    build_line_to(&mut sim, camp_at);
    let at_camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let at_home = terminal_near(&mut sim, home_at);
    let train = sim.line.works_train.unwrap();

    // A passenger service with no coach yet: for months people gather on both
    // platforms and nobody is carried.
    let stops = sim.plan_service(&[at_camp, at_home]).unwrap();
    let people = sim.commodity("passengers").unwrap();
    assert!(stops.iter().all(|stop| stop.load.contains(&people)), "{stops:?}");
    sim.set_service(train, stops).unwrap();
    sim.run_for(Span::days(120));

    // Then a coach. Its first load must be able to get off at the far end, however
    // many are waiting there to board.
    common::plans::lengthen(&mut sim, train, &["coach"]);
    sim.run_for(Span::days(20));
    let fares: Money = sim
        .economy
        .ledger()
        .entries()
        .iter()
        .filter(|e| e.to == Some(PLAYER) && e.category == Category::Fares)
        .map(|e| e.amount)
        .sum();
    // It still waits its limit for logs at the camp each round, but it goes round.
    let calls = calls(&mut sim, train, 60);
    assert!(calls.len() >= 4, "the train stood at a platform it could not unload on: {calls:?}");
    assert!(fares > Money::dollars(sim.rules.fare * 200.0), "only {fares} of fares in twenty days");
}
