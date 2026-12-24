//! Splitting an edge in two, as the land does when a branch leaves part-way along it:
//! nothing on the track may notice.
mod common;
use common::*;
use logistically_core::{GameTime, Span};
use logistically_rail::*;

/// Edges in a row, each running from one node's B side to the next node's A side.
fn row(rw: &mut Railway, lengths: &[f64]) -> Vec<EdgeId> {
    let n: Vec<NodeId> = (0..=lengths.len()).map(|_| rw.add_node()).collect();
    lengths
        .iter()
        .enumerate()
        .map(|(i, &len)| rw.add_edge(spec((n[i], Side::B), (n[i + 1], Side::A), len)).unwrap())
        .collect()
}

/// Where a point is on the ground, as an offset on the edge before the split.
fn ground(edge: EdgeId, offset: f64, split: Option<(EdgeId, f64, EdgeId)>) -> (EdgeId, f64) {
    match split {
        Some((old, at, rest)) if edge == rest => (old, offset + at),
        _ => (edge, offset),
    }
}

fn places(rw: &Railway) -> Vec<VehiclePlace> {
    let mut out = Vec::new();
    let trains: Vec<_> = rw.trains().collect();
    rw.train_vehicle_places(&trains, &mut out);
    let cuts: Vec<_> = rw.cuts().map(|(c, _)| c).collect();
    rw.cut_vehicle_places(&cuts, &mut out);
    out.sort_by_key(|p| p.vehicle);
    out
}

/// Every vehicle stands where it stood, on the ground.
fn same_ground(before: &[VehiclePlace], after: &[VehiclePlace], split: (EdgeId, f64, EdgeId)) {
    assert_eq!(before.len(), after.len());
    for (b, a) in before.iter().zip(after) {
        assert_eq!(b.vehicle, a.vehicle);
        let (edge, offset) = ground(a.edge, a.offset, Some(split));
        assert_eq!(edge, b.edge, "{b:?} became {a:?}");
        assert!((offset - b.offset).abs() < 1e-6, "{b:?} became {a:?}");
        assert_eq!(a.dir, b.dir);
    }
}

#[test]
fn splitting_under_a_standing_cut_moves_no_vehicle() {
    let mut rw = railway();
    let e = row(&mut rw, &[2000.0])[0];
    let cut = rw.deliver(&[WAGON, WAGON, WAGON, WAGON], TrackPos { edge: e, offset: 1030.0 }, Dir::Forward).unwrap();
    let before = places(&rw);
    let (node, rest) = rw.split_edge(e, 1000.0).unwrap();
    same_ground(&before, &places(&rw), (e, 1000.0, rest));
    assert_eq!(rw.network().edge(e).unwrap().length(), 1000.0);
    assert_eq!(rw.network().edge(rest).unwrap().length(), 1000.0);
    assert_eq!(rw.network().edge(e).unwrap().spec.to, (node, Side::B));
    assert_eq!(rw.network().edge(rest).unwrap().spec.from, (node, Side::A));
    // The cut still blocks both halves: nothing can be put on top of it.
    assert_eq!(rw.cut(cut).unwrap().extent.length(), 60.0);
    for (edge, offset) in [(e, 990.0), (rest, 20.0)] {
        let clash = rw.deliver(&[WAGON], TrackPos { edge, offset }, Dir::Forward);
        assert_eq!(clash, Err(RailError::Occupied));
    }
    // And a train can still couple to it.
    let t = train_at(&mut rw, TrackPos { edge: e, offset: 600.0 }, Dir::Forward, 0);
    rw.set_orders(t, vec![Order::GoTo(Destination::Couple(cut))], false).unwrap();
    rw.advance(GameTime(0) + Span::hours(1));
    let events: Vec<Timed> = rw.drain_events().collect();
    assert!(events.iter().any(|e| matches!(e.event, Event::Coupled { .. })), "{events:?}");
    assert_eq!(rw.train_vehicles(t).unwrap().len(), 5);
}

#[test]
fn splitting_under_a_standing_train_moves_no_vehicle_and_it_can_still_go() {
    let mut rw = railway();
    let [a, b] = row(&mut rw, &[2000.0, 2000.0])[..] else { unreachable!() };
    let t = train_at(&mut rw, TrackPos { edge: a, offset: 1040.0 }, Dir::Forward, 4);
    let before = places(&rw);
    let (_, rest) = rw.split_edge(a, 1000.0).unwrap();
    same_ground(&before, &places(&rw), (a, 1000.0, rest));
    // The train holds both halves and the node between: no one else may stand there.
    assert!(rw.holders_of(a).contains(&Holder::Train(t)));
    assert!(rw.holders_of(rest).contains(&Holder::Train(t)));
    assert_eq!(rw.deliver(&[WAGON], TrackPos { edge: a, offset: 995.0 }, Dir::Forward), Err(RailError::Occupied));

    // Back over the split and out the other way, then forward over it again.
    let west = TrackPos { edge: a, offset: 300.0 };
    let east = TrackPos { edge: b, offset: 1500.0 };
    let orders = vec![Order::GoTo(Destination::Track(west)), Order::GoTo(Destination::Track(east))];
    rw.set_orders(t, orders, false).unwrap();
    rw.advance(GameTime(0) + Span::hours(2));
    let events: Vec<Timed> = rw.drain_events().collect();
    assert_eq!(arrivals(&events, t).len(), 2, "{events:?}");
    let (de, pos) = rw.train_extent(t).unwrap().head().unwrap();
    assert_eq!(de.edge, b);
    assert!((pos - 1500.0).abs() < 0.5);
}

/// A train run from one end of a line to a place on it, with the line split at `split`
/// seconds after it sets off (if given). Returns when it arrived, and where its head
/// stopped on the ground.
fn run_with_split(split: Option<(f64, usize, f64)>) -> (i64, (EdgeId, f64)) {
    let mut rw = railway();
    let edges = row(&mut rw, &[1500.0, 3000.0, 3000.0, 1500.0]);
    // Block signals part-way along, so the reservation is taken a block at a time.
    for &(i, offset) in &[(1usize, 1200.0), (1, 2400.0), (2, 1000.0), (2, 2200.0)] {
        let signal = Signal { edge: edges[i], offset, facing: Dir::Forward, kind: SignalKind::Block };
        rw.add_signal(signal).unwrap();
    }
    let t = train_at(&mut rw, TrackPos { edge: edges[0], offset: 400.0 }, Dir::Forward, 6);
    let to = TrackPos { edge: edges[3], offset: 1000.0 };
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(to))], false).unwrap();
    let mut done = None;
    let mut parts = None;
    for s in 1..=4000i64 {
        if let Some((at, i, offset)) = split
            && parts.is_none()
            && s as f64 > at
        {
            rw.advance_to(at);
            let (_, rest) = rw.split_edge(edges[i], offset).unwrap();
            parts = Some((edges[i], offset, rest));
            assert_no_overlap(&rw);
        }
        rw.advance(GameTime(s));
        if rw.drain_events().any(|e| matches!(e.event, Event::Arrived { train, .. } if train == t)) {
            done = Some(s);
            break;
        }
    }
    let (de, pos) = rw.train_extent(t).unwrap().head().unwrap();
    let offset = rw.network().edge(de.edge).unwrap().offset(de.dir, pos);
    (done.expect("the train arrives"), ground(de.edge, offset, parts))
}

#[test]
fn a_moving_train_arrives_where_and_when_it_would_have_when_track_is_split_under_it() {
    let (when, place) = run_with_split(None);
    // Split under the tail, under the head, in the reservation ahead, beyond it, and in
    // a block the train has not reached, at several moments of the run.
    for split in [
        (20.0, 0, 700.0),
        (45.0, 1, 300.0),
        (45.0, 1, 1800.0),
        (90.0, 1, 2600.0),
        (90.0, 2, 500.0),
        (150.0, 2, 1500.0),
        (200.0, 2, 2900.0),
        (300.0, 3, 800.0),
        (330.0, 3, 1200.0),
        (5.0, 3, 999.5),
    ] {
        let (w, p) = run_with_split(Some(split));
        assert!((w - when).abs() <= 2, "split {split:?}: arrived at {w} s, not {when} s");
        assert_eq!(p.0, place.0, "split {split:?}");
        assert!((p.1 - place.1).abs() < 0.5, "split {split:?}: stopped at {p:?}, not {place:?}");
    }
}

#[test]
fn a_reservation_split_in_two_still_keeps_other_trains_out() {
    let mut rw = railway();
    let [a, b, c] = row(&mut rw, &[1000.0, 3000.0, 1000.0])[..] else { unreachable!() };
    let t = train_at(&mut rw, TrackPos { edge: a, offset: 500.0 }, Dir::Forward, 2);
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(TrackPos { edge: c, offset: 900.0 }))], false).unwrap();
    rw.advance(GameTime(20));
    // Unsignalled: the whole way is reserved, so the far half of the middle edge is too.
    let (node, rest) = rw.split_edge(b, 2000.0).unwrap();
    assert!(rw.holders_of(b).contains(&Holder::Train(t)));
    assert!(rw.holders_of(rest).contains(&Holder::Train(t)));
    for (edge, offset) in [(b, 1500.0), (b, 1999.0), (rest, 1.0), (rest, 500.0)] {
        let wagon = rw.deliver(&[WAGON], TrackPos { edge, offset }, Dir::Forward);
        assert_eq!(wagon, Err(RailError::Occupied), "{edge:?} {offset}");
    }
    // Once the train has passed, the track it held is free again, both halves of it.
    rw.advance(GameTime(0) + Span::hours(1));
    let events: Vec<Timed> = rw.drain_events().collect();
    assert_eq!(arrivals(&events, t).len(), 1, "{events:?}");
    // Two wagons standing across the new node.
    let cut = rw.deliver(&[WAGON, WAGON], TrackPos { edge: rest, offset: 10.0 }, Dir::Forward).unwrap();
    let pieces = &rw.cut(cut).unwrap().extent.pieces;
    assert_eq!(pieces.iter().map(|p| p.de.edge).collect::<Vec<_>>(), vec![b, rest]);
    assert_eq!(rw.network().edge(b).unwrap().spec.to.0, node);
}

#[test]
fn signals_and_locations_stay_where_they_are_on_the_ground() {
    let mut rw = railway();
    let [a, b] = row(&mut rw, &[3000.0, 1000.0])[..] else { unreachable!() };
    let near = rw.add_signal(Signal { edge: a, offset: 800.0, facing: Dir::Forward, kind: SignalKind::Block }).unwrap();
    let far = rw.add_signal(Signal { edge: a, offset: 2200.0, facing: Dir::Backward, kind: SignalKind::Path }).unwrap();
    let platform = rw.add_location(Location { name: "platform".into(), stretches: vec![(a, 1200.0, 1900.0)] }).unwrap();
    let t = train_at(&mut rw, TrackPos { edge: a, offset: 300.0 }, Dir::Forward, 3);

    // Splitting on a signal is refused.
    assert_eq!(rw.split_edge(a, 800.0), Err(RailError::Network(NetworkError::AtSignal)));
    let (_, rest) = rw.split_edge(a, 1500.0).unwrap();
    assert_eq!(rw.network().signal(near).unwrap(), &Signal { edge: a, offset: 800.0, facing: Dir::Forward, kind: SignalKind::Block });
    assert_eq!(rw.network().signal(far).unwrap(), &Signal { edge: rest, offset: 700.0, facing: Dir::Backward, kind: SignalKind::Path });
    assert_eq!(rw.network().edge(a).unwrap().signals(), &[near]);
    assert_eq!(rw.network().edge(rest).unwrap().signals(), &[far]);
    assert_eq!(rw.network().location(platform).unwrap().stretches, vec![(a, 1200.0, 1500.0), (rest, 0.0, 400.0)]);
    assert_eq!(rw.aspect(near), Some(Aspect::Clear));

    // A train sent to the platform still stops at its far end, past the split.
    rw.set_orders(t, vec![Order::GoTo(Destination::Location(platform))], false).unwrap();
    rw.advance(GameTime(0) + Span::hours(1));
    let events: Vec<Timed> = rw.drain_events().collect();
    assert_eq!(arrivals(&events, t).len(), 1, "{events:?}");
    let (de, pos) = rw.train_extent(t).unwrap().head().unwrap();
    assert_eq!((de.edge, de.dir), (rest, Dir::Forward));
    assert!((pos - 400.0).abs() < 0.5, "stopped at {pos}");
    assert_eq!(rw.stopped_at(t), Some(platform));

    // And coming the other way, at its other end, before the split.
    let beyond = TrackPos { edge: b, offset: 500.0 };
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(beyond)), Order::GoTo(Destination::Location(platform))], false).unwrap();
    rw.advance(GameTime(0) + Span::hours(3));
    let events: Vec<Timed> = rw.drain_events().collect();
    assert_eq!(arrivals(&events, t).len(), 2, "{events:?}");
    let (de, pos) = rw.train_extent(t).unwrap().head().unwrap();
    assert_eq!((de.edge, de.dir), (a, Dir::Backward));
    assert!((pos - (1500.0 - 1200.0)).abs() < 0.5, "stopped at {pos}");
}

#[test]
fn a_track_order_beyond_the_split_follows_it() {
    let mut rw = railway();
    let a = row(&mut rw, &[4000.0])[0];
    let t = train_at(&mut rw, TrackPos { edge: a, offset: 300.0 }, Dir::Forward, 1);
    let to = TrackPos { edge: a, offset: 3500.0 };
    rw.set_orders(t, vec![Order::Wait(Span::seconds(60)), Order::GoTo(Destination::Track(to))], false).unwrap();
    rw.advance(GameTime(10));
    let (_, rest) = rw.split_edge(a, 2000.0).unwrap();
    rw.advance(GameTime(0) + Span::hours(1));
    let events: Vec<Timed> = rw.drain_events().collect();
    let got = arrivals(&events, t);
    assert_eq!(got, vec![Destination::Track(TrackPos { edge: rest, offset: 1500.0 })], "{events:?}");
}

#[test]
fn splits_too_near_an_end_are_refused() {
    let mut rw = railway();
    let a = row(&mut rw, &[100.0])[0];
    for at in [0.0, 1e-4, 100.0, 120.0, f64::NAN] {
        assert!(rw.split_edge(a, at).is_err(), "{at}");
    }
    assert!(rw.split_edge(EdgeId(99), 50.0).is_err());
}
