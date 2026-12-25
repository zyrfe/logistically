//! A single line with a passing loop laid part-way along it: two trains working between
//! its ends in opposite directions pass at the loop, with no signal placed by hand.
mod common;

use common::*;
use logistically_core::{Span, TrainId};
use logistically_rail::TrainStatus;
use logistically_sim::{Simulation, Stop};

/// How many times a train has moved on to its next stop.
fn count_stops(sim: &Simulation, trains: &[TrainId], last: &mut [Option<usize>], trips: &mut [usize]) {
    for (i, &t) in trains.iter().enumerate() {
        let next = sim.train_view(t).unwrap().next_stop;
        if next != last[i] {
            if last[i].is_some() {
                trips[i] += 1;
            }
            last[i] = next;
        }
    }
}

#[test]
fn two_trains_working_opposite_ways_pass_at_a_loop_and_keep_making_trips() {
    let mut sim = new_game();
    let camp = sim.works_sites("logging_camp")[0];
    let camp_at = site_at(&sim, camp);
    build_line_to(&mut sim, camp_at);
    let loop_pieces = lay_loop(&mut sim);
    finish_track(&mut sim);
    sim.take_up_track();
    assert!(loop_pieces.iter().all(|e| sim.line.rail_edge(*e).is_some()), "the loop is open to trains");

    // The railway signalled the two switches of the loop itself: a signal on each loop
    // track and on the line, facing each switch.
    let automatic = sim.line.signals(&sim.land).into_iter().filter(|s| s.automatic).count();
    assert!(automatic >= 4, "only {automatic} junction signals");

    let at_camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let at_home = terminal_near(&mut sim, home_at);
    let works = sim.line.works_train.unwrap();
    let logistically_sim::Bought::Train(second) = sim.buy_vehicles(&["loco_4_4_0", "tender_4_4_0", "flatcar"]).unwrap() else {
        panic!("a locomotive at the head makes a train");
    };
    sim.set_service(works, vec![Stop::unload_at(at_camp), Stop::unload_at(at_home)]).unwrap();
    sim.set_service(second, vec![Stop::unload_at(at_home), Stop::unload_at(at_camp)]).unwrap();
    // Let the second train go out first, so they meet out on the line.
    sim.run_for(Span::HOUR);
    // The loop's two tracks: every rail edge with both ends on the loop.
    let net = sim.line.railway.network();
    let mut ends = Vec::new();
    for e in &loop_pieces {
        let spec = &net.edge(sim.line.rail_edge(*e).unwrap()).unwrap().spec;
        ends.extend([spec.from.0, spec.to.0]);
    }
    let loop_tracks: Vec<_> =
        net.edges().filter(|(_, e)| ends.contains(&e.spec.from.0) && ends.contains(&e.spec.to.0)).map(|(id, _)| id).collect();

    let trains = [works, second];
    let mut last = [None, None];
    let mut trips = [0, 0];
    let mut halves = [[0usize; 2]; 2];
    let mut waited_in_loop = 0;
    // Looked at every minute: a round trip takes well under an hour.
    let days = 4;
    for minute in 0..days * 24 * 60 {
        sim.run_for(Span::minutes(1));
        count_stops(&sim, &trains, &mut last, &mut trips);
        halves[usize::from(minute >= days * 24 * 30)] = [trips[0], trips[1]];
        for &t in &trains {
            let held = sim.line.railway.train_status(t) == Some(TrainStatus::Held);
            let extent = sim.line.railway.train_extent(t).unwrap();
            if held && extent.pieces.iter().all(|p| loop_tracks.contains(&p.de.edge)) {
                waited_in_loop += 1;
            }
        }
    }
    // They met: one stood in the loop while the other went by.
    assert!(waited_in_loop > 0, "neither train ever waited in the loop");
    let log: Vec<String> = sim.log().iter().rev().take(12).map(|l| l.text.clone()).collect();
    assert!(!sim.log().iter().any(|l| l.text.contains("stuck")), "{log:?}");
    for i in 0..2 {
        // Out and back at least a few times, and still going in the second half.
        assert!(trips[i] >= 40, "train {i} made {trips:?} stops; {log:?}");
        assert!(halves[1][i] > halves[0][i], "train {i} stopped making trips: {halves:?}; {log:?}");
    }
}
