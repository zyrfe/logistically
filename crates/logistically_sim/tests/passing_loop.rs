//! A single line with a passing loop laid part-way along it: two trains working between
//! its ends in opposite directions pass at the loop, with no signal placed by hand.
mod common;

use common::*;
use glam::DVec2;
use logistically_core::{Span, TrainId};
use logistically_land::{Attach, EdgeId, End};
use logistically_rail::TrainStatus;
use logistically_sim::{Simulation, Stop};

/// Lays a passing loop beside open line: out from part-way along a long piece of track,
/// a few metres aside, and back in further on. Tries a few places and sizes until one
/// surveys with no problems; returns the loop's pieces.
fn lay_loop(sim: &mut Simulation) -> Vec<EdgeId> {
    let home = sim.land.home;
    let mut pieces: Vec<(EdgeId, f64)> = sim
        .land
        .track
        .edges()
        .filter(|(_, e)| e.is_open() && e.segment.length > 1200.0)
        .map(|(id, e)| (id, e.segment.length))
        .collect();
    // Well away from home, so the loop is out on the line.
    pieces.sort_by(|a, b| {
        let far = |id: EdgeId| sim.land.track.edge(id).unwrap().segment.point(0.0).distance(home);
        far(b.0).total_cmp(&far(a.0))
    });
    for (edge, length) in pieces {
        let segment = sim.land.track.edge(edge).unwrap().segment;
        for share in [0.3, 0.2, 0.4] {
            let at = length * share;
            let along = DVec2::from_angle(segment.heading_at(at));
            for aside in [8.0, -8.0, 10.0, -10.0] {
                for lift in [0.0f32, 1.0, -1.0, 2.0, -2.0] {
                    let from = Attach::Along { edge, at, toward: End::B };
                    let target = segment.point(at) + along * 200.0 + along.perp() * aside;
                    let Some(first) = sim.land.propose_from(from, target, lift) else { continue };
                    if !first.problems.is_empty() {
                        continue;
                    }
                    // The way out is sound: lay it, then find a way back in.
                    let built = sim.land.commit_proposal(&first).expect("a clean survey can be ordered");
                    let free = built.end.expect("the way out ends free");
                    let start = sim.land.track.node(free.node).unwrap().position;
                    for back in [450.0, 550.0, 650.0, 800.0] {
                        let Some(rejoin) = sim.land.track_near(segment.point(at + back), 1.0) else { continue };
                        let Some(join) = sim.land.propose_join(Attach::Node(free), rejoin.arriving_from(start)) else {
                            continue;
                        };
                        if join.problems.is_empty()
                            && let Some(closed) = sim.land.commit_proposal(&join)
                        {
                            return built.edges.into_iter().chain(closed.edges).collect();
                        }
                    }
                    panic!("a way out to a loop was laid but no way back in surveyed");
                }
            }
        }
    }
    panic!("no passing loop could be surveyed anywhere along the line");
}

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
