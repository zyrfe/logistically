//! A branch put in part-way along open line: the track under it is split in two, and
//! nothing on it may notice.
mod common;

use common::*;
use glam::DVec2;
use std::collections::HashMap;
use logistically_core::{Span, TrainId, VehicleId};
use logistically_land::{Attach, End, EdgeId, Event};
use logistically_rail::{Destination, Order, TrackPos, TrainStatus, VehiclePlace};
use logistically_sim::{Simulation, Stop};

fn head_of(sim: &Simulation, train: TrainId) -> VehiclePlace {
    let first = sim.line.railway.train_vehicles(train).unwrap()[0];
    let mut places = Vec::new();
    sim.line.railway.train_vehicle_places(&[train], &mut places);
    places.into_iter().find(|p| p.vehicle == first).unwrap()
}

fn where_everything_is(sim: &Simulation) -> HashMap<VehicleId, glam::DVec3> {
    sim.line.vehicles(&sim.land).into_iter().map(|(v, at, _)| (v, at)).collect()
}

/// Surveys a branch leaving `edge` at `at` towards its B end and swinging off to one
/// side, trying a few aims until one has no problems, and orders it built.
fn branch_off(sim: &mut Simulation, edge: EdgeId, at: f64) -> Vec<EdgeId> {
    let segment = sim.land.track.edge(edge).unwrap().segment;
    let heading = segment.heading_at(at);
    let along = DVec2::from_angle(heading);
    let across = along.perp();
    let from = Attach::Along { edge, at, toward: End::B };
    for ahead in [500.0, 700.0, 350.0, 900.0] {
        for aside in [250.0, -250.0, 400.0, -400.0, 150.0, -150.0] {
            for lift in [0.0f32, 3.0, -3.0, 6.0] {
                let target = segment.point(at) + along * ahead + across * aside;
                if let Some(p) = sim.land.propose_from(from, target, lift)
                    && p.problems.is_empty()
                    && let Some(built) = sim.land.commit_proposal(&p)
                {
                    return built.edges;
                }
            }
        }
    }
    panic!("no branch could be surveyed from {at:.0} m along {edge:?}");
}

#[test]
fn a_branch_part_way_along_open_line_moves_nothing_and_trains_run_on_and_onto_it() {
    let mut sim = new_game();
    let camp = sim.works_sites("logging_camp")[0];
    let camp_at = site_at(&sim, camp);
    build_line_to(&mut sim, camp_at);
    let at_camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let at_home = terminal_near(&mut sim, home_at);
    let train = sim.line.works_train.unwrap();
    sim.set_service(train, vec![Stop::unload_at(at_home), Stop::unload_at(at_camp)]).unwrap();

    // Wait until the train is out on the line bound for the camp, on a long piece of
    // track well away from home, and put the switch right where it is running.
    // Looked for every few minutes: a train that calls at stations for a set time can
    // keep to a round of exactly an hour, and be in the same place at every hour.
    let mut looks = 0;
    let (edge, at) = loop {
        sim.run_for(Span::seconds(420));
        looks += 1;
        assert!(looks < 24 * 20 * 9, "the train never got going");
        if sim.train_view(train).unwrap().next_stop != Some(1) {
            continue;
        }
        let head = head_of(&sim, train);
        let edge = sim.line.land_edge(head.edge).unwrap();
        let segment = sim.land.track.edge(edge).unwrap().segment;
        let here = segment.point(head.offset);
        if segment.length > 400.0 && here.distance(home_at) > 1000.0 && here.distance(camp_at) > 1000.0 {
            break (edge, head.offset.clamp(100.0, segment.length - 100.0));
        }
    };
    let before = where_everything_is(&sim);
    let rail_before = sim.line.rail_edge(edge).unwrap();
    let branch = branch_off(&mut sim, edge, at);
    sim.take_up_track();

    // The land split the edge; the railway followed, and nothing moved.
    let second = sim
        .land_events
        .iter()
        .find_map(|e| match *e {
            Event::Split { edge: e, second, .. } if e == edge => Some(second),
            _ => None,
        })
        .expect("the open line was split for the switch");
    assert_eq!(sim.line.rail_edge(edge), Some(rail_before), "the first part keeps its rail edge");
    let rail_second = sim.line.rail_edge(second).expect("the rest of the line is still open to trains");
    assert_eq!(sim.line.land_edge(rail_second), Some(second));
    let after = where_everything_is(&sim);
    assert_eq!(before.len(), after.len());
    for (vehicle, at) in &before {
        let moved = after[vehicle].distance(*at);
        assert!(moved < 1e-3, "{vehicle:?} moved {moved} m when the switch went in");
    }
    assert!(!sim.log().iter().any(|l| l.text.contains("could not")), "{:?}", sim.log().last());

    // The train runs on through to the camp's terminal and back to home.
    let mut hours = 0;
    while sim.train_view(train).unwrap().next_stop == Some(1) {
        sim.run_for(Span::HOUR);
        hours += 1;
        assert!(hours < 24 * 3, "the train never reached the camp: {}", sim.train_view(train).unwrap().status);
    }

    // Once the branch is built, trains can be sent to the end of it.
    let mut days = 0;
    while branch.iter().any(|e| !sim.land.track.edge(*e).unwrap().is_open()) {
        sim.run_for(Span::DAY);
        days += 1;
        assert!(days < 120, "the branch was never finished");
    }
    sim.take_up_track();
    let last = *branch.last().unwrap();
    let rail_last = sim.line.rail_edge(last).expect("open track is open to trains");
    let length = sim.land.track.edge(last).unwrap().segment.length;
    sim.end_service(train).unwrap();
    sim.line
        .order(train, vec![Order::GoTo(Destination::Track(TrackPos { edge: rail_last, offset: length - 20.0 }))], false)
        .unwrap();
    let mut hours = 0;
    loop {
        sim.run_for(Span::HOUR);
        hours += 1;
        let status = sim.line.railway.train_status(train).unwrap();
        assert_ne!(status, TrainStatus::NoRoute, "no way onto the branch");
        if status == TrainStatus::Idle && !sim.line.has_pending_orders(train) {
            break;
        }
        assert!(hours < 24 * 3, "the train never reached the branch: {status:?}");
    }
    assert_eq!(head_of(&sim, train).edge, rail_last, "the train stands on the branch");
}
