//! Building and changing the network under running trains, routing, and grades.
mod common;
use common::*;
use logistically_core::{GameTime, Span};
use logistically_rail::*;

/// Three edges in a row: a - b - c - d.
fn three(rw: &mut Railway) -> [EdgeId; 3] {
    let n: Vec<NodeId> = (0..4).map(|_| rw.add_node()).collect();
    [0, 1, 2].map(|i| rw.add_edge(spec((n[i], Side::B), (n[i + 1], Side::A), 1000.0)).unwrap())
}

#[test]
fn removing_an_edge_with_a_train_on_it_is_refused() {
    let mut rw = railway();
    let [a, b, _] = three(&mut rw);
    let t = train_at(&mut rw, TrackPos { edge: b, offset: 500.0 }, Dir::Forward, 2);
    assert_eq!(rw.remove_edge(b), Err(RailError::Network(NetworkError::InUse)));
    assert_eq!(rw.remove_edge(a), Ok(()));
    let _ = t;
}

#[test]
fn removing_an_edge_with_standing_wagons_on_it_is_refused() {
    let mut rw = railway();
    let [a, _, _] = three(&mut rw);
    rw.deliver(&[WAGON], TrackPos { edge: a, offset: 500.0 }, Dir::Forward).unwrap();
    assert_eq!(rw.remove_edge(a), Err(RailError::Network(NetworkError::InUse)));
}

#[test]
fn removing_an_edge_a_train_is_routed_over_is_refused_until_it_has_passed() {
    let mut rw = railway();
    let [a, b, c] = three(&mut rw);
    let t = train_at(&mut rw, TrackPos { edge: a, offset: 300.0 }, Dir::Forward, 2);
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(TrackPos { edge: c, offset: 900.0 }))], false).unwrap();
    rw.advance(GameTime(1));
    assert_eq!(rw.remove_edge(b), Err(RailError::Network(NetworkError::InUse)));
    rw.advance(GameTime(0) + Span::hours(1));
    let mut events: Vec<Timed> = rw.drain_events().collect();
    assert_eq!(arrivals(&events, t).len(), 1, "{events:?}");
    assert_eq!(rw.remove_edge(b), Ok(()));
    events.clear();
    // With the middle gone, there is no way back.
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(TrackPos { edge: a, offset: 100.0 }))], false).unwrap();
    rw.advance(GameTime(0) + Span::hours(2));
    events.extend(rw.drain_events());
    assert!(events.iter().any(|e| matches!(e.event, Event::NoRoute { .. })), "{events:?}");
    assert_eq!(rw.train_status(t), Some(TrainStatus::NoRoute));
}

#[test]
fn a_signal_put_under_trains_and_wagons_leaves_them_holding_their_track() {
    let mut rw = railway();
    let [a, b, c] = three(&mut rw);
    let t = train_at(&mut rw, TrackPos { edge: a, offset: 500.0 }, Dir::Forward, 2);
    let wagons = rw.deliver(&[WAGON, WAGON], TrackPos { edge: c, offset: 520.0 }, Dir::Forward).unwrap();
    // Under the standing train, and under the wagons.
    rw.add_signal(Signal { edge: a, offset: 480.0, facing: Dir::Forward, kind: SignalKind::Block }).unwrap();
    rw.add_signal(Signal { edge: c, offset: 505.0, facing: Dir::Backward, kind: SignalKind::Path }).unwrap();
    assert_no_overlap(&rw);
    assert_eq!(rw.deliver(&[WAGON], TrackPos { edge: c, offset: 510.0 }, Dir::Forward), Err(RailError::Occupied));
    // Under the train's reservation as it runs, ahead of it and behind it.
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(TrackPos { edge: b, offset: 900.0 }))], false).unwrap();
    rw.advance(GameTime(30));
    for (edge, offset) in [(b, 700.0), (a, 900.0), (a, 100.0)] {
        rw.add_signal(Signal { edge, offset, facing: Dir::Forward, kind: SignalKind::Path }).unwrap();
        assert_no_overlap(&rw);
    }
    for s in 31..=3600 {
        rw.advance(GameTime(s));
        assert_no_overlap(&rw);
    }
    let events: Vec<Timed> = rw.drain_events().collect();
    assert_eq!(arrivals(&events, t).len(), 1, "{events:?}");
    let _ = wagons;
}

#[test]
fn track_opened_at_runtime_can_be_used_at_once() {
    let mut rw = railway();
    let [_, _, c] = three(&mut rw);
    let t = train_at(&mut rw, TrackPos { edge: c, offset: 500.0 }, Dir::Forward, 2);
    let end = rw.network().edge(c).unwrap().spec.to.0;
    let beyond = rw.add_node();
    let new = rw.add_edge(spec((end, Side::B), (beyond, Side::A), 2000.0)).unwrap();
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(TrackPos { edge: new, offset: 1500.0 }))], false).unwrap();
    rw.advance(GameTime(0) + Span::hours(1));
    let events: Vec<Timed> = rw.drain_events().collect();
    assert_eq!(arrivals(&events, t).len(), 1, "{events:?}");
}

#[test]
fn a_train_runs_at_about_the_line_speed() {
    let mut rw = railway();
    let n: Vec<NodeId> = (0..2).map(|_| rw.add_node()).collect();
    let e = rw.add_edge(spec((n[0], Side::B), (n[1], Side::A), 20_000.0)).unwrap();
    let t = train_at(&mut rw, TrackPos { edge: e, offset: 200.0 }, Dir::Forward, 5);
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(TrackPos { edge: e, offset: 19_800.0 }))], false).unwrap();
    let mut arrived = None;
    for s in 1..=3600 {
        rw.advance(GameTime(s));
        if rw.drain_events().any(|e| matches!(e.event, Event::Arrived { .. })) {
            arrived = Some(s);
            break;
        }
    }
    // 19.6 km at 25 m/s is 784 s; acceleration and braking add a little.
    let s = arrived.expect("arrives");
    assert!((784..1100).contains(&s), "took {s} s");
    let ext = rw.train_extent(t).unwrap();
    let (_, head) = ext.head().unwrap();
    assert!((head - 19_800.0).abs() < 0.5, "stopped at {head}");
}

#[test]
fn a_train_too_heavy_for_a_grade_stalls_and_says_so() {
    let mut rw = railway();
    let n: Vec<NodeId> = (0..3).map(|_| rw.add_node()).collect();
    let flat = rw.add_edge(spec((n[0], Side::B), (n[1], Side::A), 2000.0)).unwrap();
    // 2% up.
    let steep = rw
        .add_edge(EdgeSpec { height_to: 100.0 + 40.0, ..spec((n[1], Side::B), (n[2], Side::A), 2000.0) })
        .unwrap();
    let mut kinds = vec![WEAK_LOCO];
    kinds.extend(std::iter::repeat_n(WAGON, 10));
    let cut = rw.deliver(&kinds, TrackPos { edge: flat, offset: 1000.0 }, Dir::Forward).unwrap();
    let t = rw.form_train(cut).unwrap();
    let coal = rw.catalog().id("coal").unwrap();
    let catalog = rw.catalog().clone();
    for (_, hold) in rw.train_holds_mut(t).unwrap() {
        hold.put(coal, 60.0, &catalog);
    }
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(TrackPos { edge: steep, offset: 1900.0 }))], false).unwrap();
    rw.advance(GameTime(0) + Span::hours(2));
    let events: Vec<Timed> = rw.drain_events().collect();
    assert!(
        events.iter().any(|e| matches!(e.event, Event::Stalled { train, edge } if train == t && edge == steep)),
        "{events:?}"
    );
    assert_eq!(rw.train_status(t), Some(TrainStatus::Stalled));
    assert!(arrivals(&events, t).is_empty());

    // Empty, the same engine manages the climb.
    for (_, hold) in rw.train_holds_mut(t).unwrap() {
        hold.take(coal, 60.0);
    }
    rw.advance(GameTime(0) + Span::hours(4));
    let events: Vec<Timed> = rw.drain_events().collect();
    assert_eq!(arrivals(&events, t).len(), 1, "{events:?}");
}

#[test]
fn routing_reverses_where_a_train_cannot_turn_through_a_switch() {
    // A main line west-east with a siding branching off eastward at the middle node; the
    // siding's far end is a dead end. A train east of the switch going into the siding
    // must run back past the switch onto the main line west of it, reverse, and go in.
    let mut rw = railway();
    let w = rw.add_node();
    let m = rw.add_node();
    let e = rw.add_node();
    let s = rw.add_node();
    let west = rw.add_edge(EdgeSpec { reversible: true, ..spec((w, Side::B), (m, Side::A), 1000.0) }).unwrap();
    let east = rw.add_edge(spec((m, Side::B), (e, Side::A), 1000.0)).unwrap();
    let siding = rw.add_edge(spec((m, Side::B), (s, Side::A), 500.0)).unwrap();
    let t = train_at(&mut rw, TrackPos { edge: east, offset: 500.0 }, Dir::Forward, 2);
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(TrackPos { edge: siding, offset: 400.0 }))], false).unwrap();
    rw.advance(GameTime(0) + Span::hours(1));
    let events: Vec<Timed> = rw.drain_events().collect();
    assert_eq!(arrivals(&events, t).len(), 1, "{events:?}");
    let ext = rw.train_extent(t).unwrap();
    assert_eq!(ext.head().unwrap().0, DirEdge::new(siding, Dir::Forward));
    let _ = west;
}

#[test]
fn a_block_signal_shows_danger_while_its_block_is_occupied() {
    let mut rw = railway();
    let [a, b, _] = three(&mut rw);
    let s = rw.add_signal(Signal { edge: a, offset: 900.0, facing: Dir::Forward, kind: SignalKind::Block }).unwrap();
    assert_eq!(rw.aspect(s), Some(Aspect::Clear));
    let t = train_at(&mut rw, TrackPos { edge: b, offset: 500.0 }, Dir::Forward, 1);
    assert_eq!(rw.aspect(s), Some(Aspect::Danger));
    let _ = t;
}

#[test]
fn a_path_signal_clears_for_a_train_whose_route_is_set_through_it() {
    let mut rw = railway();
    let [a, _, c] = three(&mut rw);
    let s = rw.add_signal(Signal { edge: a, offset: 900.0, facing: Dir::Forward, kind: SignalKind::Path }).unwrap();
    assert_eq!(rw.aspect(s), Some(Aspect::Danger));
    let t = train_at(&mut rw, TrackPos { edge: a, offset: 400.0 }, Dir::Forward, 1);
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(TrackPos { edge: c, offset: 900.0 }))], false).unwrap();
    rw.advance(GameTime(1));
    assert_eq!(rw.aspect(s), Some(Aspect::Clear));
}

#[test]
fn a_train_waits_at_its_location_until_released() {
    let mut rw = railway();
    let [a, _, c] = three(&mut rw);
    let platform = rw.add_location(Location { name: "platform".into(), stretches: vec![(c, 100.0, 800.0)] }).unwrap();
    let t = train_at(&mut rw, TrackPos { edge: a, offset: 400.0 }, Dir::Forward, 2);
    rw.set_orders(
        t,
        vec![
            Order::GoTo(Destination::Location(platform)),
            Order::WaitForRelease,
            Order::GoTo(Destination::Track(TrackPos { edge: a, offset: 300.0 })),
        ],
        false,
    )
    .unwrap();
    rw.advance(GameTime(0) + Span::hours(1));
    assert_eq!(rw.stopped_at(t), Some(platform));
    assert_eq!(rw.train_status(t), Some(TrainStatus::WaitingForRelease));
    rw.advance(GameTime(0) + Span::hours(2));
    assert_eq!(rw.stopped_at(t), Some(platform), "still there without a release");
    rw.release(t).unwrap();
    rw.advance(GameTime(0) + Span::hours(3));
    let events: Vec<Timed> = rw.drain_events().collect();
    assert_eq!(arrivals(&events, t).len(), 2, "{events:?}");
    assert_eq!(rw.stopped_at(t), None);
    let head = rw.train_extent(t).unwrap().head().unwrap();
    // It reversed out of the platform and came back.
    assert_eq!(head.0, DirEdge::new(a, Dir::Backward));
}

#[test]
fn bad_track_is_refused() {
    let mut rw = railway();
    let n = rw.add_node();
    let m = rw.add_node();
    assert!(rw.add_edge(spec((n, Side::B), (m, Side::A), 0.0)).is_err());
    assert!(rw.add_edge(spec((n, Side::B), (NodeId(99), Side::A), 10.0)).is_err());
    let e = rw.add_edge(spec((n, Side::B), (m, Side::A), 10.0)).unwrap();
    assert!(rw.add_signal(Signal { edge: e, offset: 50.0, facing: Dir::Forward, kind: SignalKind::Path }).is_err());
    assert_eq!(rw.remove_node(n), Err(RailError::Network(NetworkError::NodeInUse)));
}
