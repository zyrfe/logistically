//! A passing loop laid round a station, the commonest place for one: a train working
//! at the platform and a train running through pass each other there, and neither is
//! sent back and forth out of the other's way without end.
mod common;

use common::plans::*;
use common::*;
use logistically_core::{Span, TrainId};
use logistically_sim::{Simulation, Stop, TerminalId};

fn giving_way(sim: &Simulation) -> usize {
    sim.log().iter().filter(|line| line.text.contains("setting back")).count()
}

fn calls_made(sim: &Simulation, trains: &[TrainId], last: &mut [Option<usize>], calls: &mut [usize]) {
    for (i, &t) in trains.iter().enumerate() {
        let next = sim.train_view(t).unwrap().next_stop;
        if next != last[i] {
            calls[i] += usize::from(last[i].is_some());
            last[i] = next;
        }
    }
}

/// What a run of two trains on the station loop came to.
struct Played {
    calls: [usize; 2],
    halves: [[usize; 2]; 2],
    gave_way: usize,
    log: Vec<String>,
    stuck: bool,
}

/// The whole line from the camp through home to the market town, with a loop laid round
/// home. A mixed train works all of it and calls at home, the first train with a coach and
/// no log cars, which is as much as gets over the hills to the town; a second train of one
/// coach runs `second` (by terminal: 0 camp, 1 home, 2 market), for `days`.
fn play(second: &[usize], days: usize) -> Played {
    let mut sim = new_game();
    let floor = logistically_core::Money::dollars(15_000.0);
    let camp_site = sim.works_sites("logging_camp")[0];
    let mill = sim.works_sites("sawmill")[0];
    let market_site = sim.site_view(mill).unwrap().needs.iter().find(|n| !n.inbound).unwrap().other_end;
    let (camp_at, home_at, market_at) = (site_at(&sim, camp_site), sim.land.home, site_at(&sim, market_site));
    let hired = hire_gangs(&mut sim, 4);
    order_line_to(&mut sim, camp_at);
    assert!(survey_line(&mut sim.land, market_at, TOWN_LINE_GRADE));
    finish_track_on_credit(&mut sim, floor);
    let [camp, home, market] = [camp_at, home_at, market_at].map(|at| terminal_near(&mut sim, at));
    agree_rate(&mut sim, camp_site, 0);
    let first = sim.line.works_train.unwrap();
    lengthen(&mut sim, first, &["coach"]);
    lay_loop_round(&mut sim, home_at, 260.0, 18.0);
    finish_track_on_credit(&mut sim, floor);
    pay_off(&mut sim, hired);

    let stops = sim.plan_service(&[camp, home, market, home]).unwrap();
    sim.set_service(first, stops).unwrap();
    let other = buy_train(&mut sim, &["loco_4_4_0", "tender_4_4_0", "coach"]);
    sim.set_service(other, second.iter().map(|&t| Stop::unload_at(TerminalId(t as u32))).collect()).unwrap();

    let trains = [first, other];
    let (mut last, mut calls) = ([None, None], [0usize, 0]);
    let mut halves = [[0usize; 2]; 2];
    let before = giving_way(&sim);
    for quarter in 0..days * 24 * 4 {
        sim.run_for(Span::minutes(15));
        calls_made(&sim, &trains, &mut last, &mut calls);
        halves[usize::from(quarter >= days * 24 * 2)] = calls;
    }
    let gave_way = giving_way(&sim) - before;
    let log = sim.log().iter().rev().take(8).map(|l| l.text.clone()).collect();
    let stuck = sim.log().iter().any(|l| l.text.contains("stuck"));
    Played { calls, halves, gave_way, log, stuck }
}

fn assert_they_pass(played: &Played, days: usize) {
    let Played { calls, halves, gave_way, log, stuck } = played;
    eprintln!("calls {calls:?}, halves {halves:?}, gave way {gave_way}");
    assert!(!stuck, "{log:?}");
    // A train may now and then have to set back; not several times a day.
    assert!(*gave_way <= days * 2, "trains set back {gave_way} times in {days} days; {log:?}");
    for i in 0..2 {
        assert!(calls[i] >= days * 2, "train {} made only {} calls in {days} days; {log:?}", i + 1, calls[i]);
        assert!(halves[1][i] > halves[0][i], "train {} stopped making calls: {halves:?}; {log:?}", i + 1);
    }
}

#[test]
fn two_trains_pass_at_a_station_loop_without_setting_back_for_ever() {
    // The mixed train calls at home; the coach runs end to end through it without calling.
    assert_they_pass(&play(&[0, 2], 20), 20);
}

#[test]
fn two_trains_both_calling_at_a_station_loop_take_turns_at_the_platform() {
    // Both call at home, which has its platform on one track of the loop only, and they
    // meet there from opposite ends: one must wait on the other track, and may have to
    // set back into the platform; but each meeting is one event, not a stream of them.
    assert_they_pass(&play(&[2, 1, 0, 1], 20), 20);
}
