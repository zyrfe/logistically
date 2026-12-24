//! A passing loop laid round a station, the commonest place for one: a train working
//! at the platform and a train running through pass each other there, and neither is
//! sent back and forth out of the other's way without end.
mod common;

use common::plans::*;
use common::*;
use glam::DVec2;
use logistically_core::{Span, TrainId};
use logistically_land::Attach;
use logistically_sim::{Bought, Simulation, Stop, TerminalId};

/// Lays a loop round the point `at` on open track: out `reach` metres before it, `aside`
/// metres to one side abreast of it, and back in `reach` metres beyond.
fn lay_loop_round(sim: &mut Simulation, at: DVec2, reach: f64, aside: f64) {
    let middle = sim.land.track_near(at, 50.0).expect("there is track at the station");
    let along = DVec2::from_angle(middle.heading);
    let out = sim.land.track_near(middle.position - along * reach, 60.0).expect("track before the station");
    let back = sim.land.track_near(middle.position + along * reach, 60.0).expect("track beyond the station");
    let target = middle.position + along.perp() * aside;
    let first = sim.land.propose_from(out.arriving_from(out.position - along), target, 0.0).expect("a way out surveys");
    assert!(first.problems.is_empty(), "{:?}", first.problems);
    let built = sim.land.commit_proposal(&first).expect("a clean survey can be ordered");
    let free = built.end.expect("the way out ends free");
    let start = sim.land.track.node(free.node).unwrap().position;
    let join = sim.land.propose_join(Attach::Node(free), back.arriving_from(start)).expect("a way back in surveys");
    assert!(join.problems.is_empty(), "{:?}", join.problems);
    sim.land.commit_proposal(&join).expect("a clean survey can be ordered");
}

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

/// The scene of the first test, with the second train running `second` (by terminal: 0
/// camp, 1 home, 2 market) for `days`.
fn play(second: &[usize], days: usize) -> Played {
    let mut sim = new_game();
    sensible_opening(&mut sim);
    let (camp, home, market) = (TerminalId(0), TerminalId(1), TerminalId(2));
    let home_at = sim.land.home;
    lay_loop_round(&mut sim, home_at, 260.0, 18.0);
    finish_track_on_credit(&mut sim, logistically_core::Money::dollars(15_000.0));

    let first = sim.line.works_train.unwrap();
    let stops = sim.plan_service(&[camp, home, market, home]).unwrap();
    sim.set_service(first, stops).unwrap();
    keep_afloat(&mut sim, logistically_core::Money::dollars(30_000.0));
    let Bought::Train(other) = sim.buy_vehicles(&["loco_4_4_0", "tender_4_4_0", "coach"]).unwrap() else {
        panic!("a locomotive at the head makes a train");
    };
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

#[test]
fn two_trains_pass_at_a_station_loop_without_setting_back_for_ever() {
    let mut sim = new_game();
    sensible_opening(&mut sim);
    let (camp, home, market) = (TerminalId(0), TerminalId(1), TerminalId(2));
    let home_at = sim.land.home;
    lay_loop_round(&mut sim, home_at, 260.0, 18.0);
    finish_track_on_credit(&mut sim, logistically_core::Money::dollars(15_000.0));

    // The mixed train works the whole line and calls at home; a second, short train
    // runs end to end through home without calling.
    let first = sim.line.works_train.unwrap();
    let stops = sim.plan_service(&[camp, home, market, home]).unwrap();
    sim.set_service(first, stops).unwrap();
    keep_afloat(&mut sim, logistically_core::Money::dollars(30_000.0));
    let Bought::Train(second) = sim.buy_vehicles(&["loco_4_4_0", "tender_4_4_0", "coach"]).unwrap() else {
        panic!("a locomotive at the head makes a train");
    };
    sim.set_service(second, vec![Stop::unload_at(camp), Stop::unload_at(market)]).unwrap();

    let trains = [first, second];
    let (mut last, mut calls) = ([None, None], [0usize, 0]);
    let mut halves = [[0usize; 2]; 2];
    let before = giving_way(&sim);
    let days = 20;
    for quarter in 0..days * 24 * 4 {
        sim.run_for(Span::minutes(15));
        calls_made(&sim, &trains, &mut last, &mut calls);
        halves[usize::from(quarter >= days * 24 * 2)] = calls;
    }
    let gave_way = giving_way(&sim) - before;
    let log: Vec<String> = sim.log().iter().rev().take(8).map(|l| l.text.clone()).collect();
    eprintln!("calls {calls:?}, halves {halves:?}, gave way {gave_way}");
    assert!(!sim.log().iter().any(|l| l.text.contains("stuck")), "{log:?}");
    // A train may now and then have to set back; not several times a day.
    assert!(gave_way <= days * 2, "trains set back {gave_way} times in {days} days; {log:?}");
    for i in 0..2 {
        assert!(calls[i] >= days * 2, "train {} made only {} calls in {days} days; {log:?}", i + 1, calls[i]);
        assert!(halves[1][i] > halves[0][i], "train {} stopped making calls: {halves:?}; {log:?}", i + 1);
    }
}

#[test]
fn two_trains_both_calling_at_a_station_loop_take_turns_at_the_platform() {
    // Both call at home, which has its platform on one track of the loop only, and they
    // meet there from opposite ends: one must wait on the other track, and may have to
    // set back into the platform; but each meeting is one event, not a stream of them.
    let days = 20;
    let Played { calls, halves, gave_way, log, stuck } = play(&[2, 1, 0, 1], days);
    eprintln!("both calling: calls {calls:?}, halves {halves:?}, gave way {gave_way}");
    assert!(!stuck, "{log:?}");
    assert!(gave_way <= days * 2, "trains set back {gave_way} times in {days} days; {log:?}");
    for i in 0..2 {
        assert!(calls[i] >= days * 2, "train {} made only {} calls in {days} days; {log:?}", i + 1, calls[i]);
        assert!(halves[1][i] > halves[0][i], "train {} stopped making calls: {halves:?}; {log:?}", i + 1);
    }
}
