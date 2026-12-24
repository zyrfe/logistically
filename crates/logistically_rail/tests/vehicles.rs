//! Vehicles are conserved: delivered in place, coupled and uncoupled without loss,
//! reordering or teleporting.
mod common;
use common::*;
use logistically_core::{GameTime, Span, VehicleId};
use logistically_rail::*;

fn yard() -> (Railway, EdgeId) {
    let mut rw = railway();
    let a = rw.add_node();
    let b = rw.add_node();
    let e = rw.add_edge(spec((a, Side::B), (b, Side::A), 2000.0)).unwrap();
    (rw, e)
}

fn all_vehicles(rw: &Railway) -> Vec<VehicleId> {
    let mut v: Vec<VehicleId> = rw.trains().flat_map(|t| rw.train_vehicles(t).unwrap().to_vec()).collect();
    v.extend(rw.cuts().flat_map(|(_, c)| c.vehicles.clone()));
    v.sort();
    v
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

fn same_places(a: &[VehiclePlace], b: &[VehiclePlace], tolerance: f64) {
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(b) {
        assert_eq!(x.vehicle, y.vehicle);
        assert_eq!(x.edge, y.edge);
        assert!((x.offset - y.offset).abs() <= tolerance, "{x:?} moved to {y:?}");
    }
}

#[test]
fn delivered_vehicles_stand_where_they_were_put() {
    let (mut rw, e) = yard();
    let cut = rw.deliver(&[LOCO, WAGON], TrackPos { edge: e, offset: 500.0 }, Dir::Forward).unwrap();
    let ext = &rw.cut(cut).unwrap().extent;
    assert!((ext.length() - 35.0).abs() < 1e-9);
    let p = places(&rw);
    assert!((p[0].offset - 490.0).abs() < 1e-9, "loco centre: {p:?}");
    assert!((p[1].offset - 472.5).abs() < 1e-9, "wagon centre: {p:?}");
}

#[test]
fn vehicles_cannot_be_delivered_onto_others_or_off_the_track() {
    let (mut rw, e) = yard();
    rw.deliver(&[WAGON, WAGON], TrackPos { edge: e, offset: 500.0 }, Dir::Forward).unwrap();
    let clash = rw.deliver(&[WAGON], TrackPos { edge: e, offset: 480.0 }, Dir::Forward);
    assert_eq!(clash, Err(RailError::Occupied));
    let off = rw.deliver(&[WAGON], TrackPos { edge: e, offset: 5.0 }, Dir::Forward);
    assert_eq!(off, Err(RailError::DoesNotFit));
    // Touching end to end is fine.
    rw.deliver(&[WAGON], TrackPos { edge: e, offset: 470.0 }, Dir::Forward).unwrap();
}

#[test]
fn coupling_and_uncoupling_conserve_vehicles_order_and_places() {
    let (mut rw, e) = yard();
    let loco = rw.deliver(&[LOCO], TrackPos { edge: e, offset: 500.0 }, Dir::Forward).unwrap();
    // A rake standing just ahead of the loco, and another just behind it.
    let ahead = rw.deliver(&[WAGON, WAGON], TrackPos { edge: e, offset: 532.0 }, Dir::Forward).unwrap();
    let behind = rw.deliver(&[WAGON, WAGON, WAGON], TrackPos { edge: e, offset: 479.0 }, Dir::Forward).unwrap();
    let ahead_vs = rw.cut(ahead).unwrap().vehicles.clone();
    let behind_vs = rw.cut(behind).unwrap().vehicles.clone();
    let train = rw.form_train(loco).unwrap();
    let loco_v = rw.train_vehicles(train).unwrap()[0];
    let before = all_vehicles(&rw);
    let places_before = places(&rw);

    rw.couple(train, ahead).unwrap();
    rw.couple(train, behind).unwrap();
    let mut expected = ahead_vs.clone();
    expected.push(loco_v);
    expected.extend(behind_vs.iter().copied());
    assert_eq!(rw.train_vehicles(train).unwrap(), expected.as_slice());
    assert_eq!(all_vehicles(&rw), before);
    assert_eq!(rw.cuts().count(), 0);
    // The train closed gaps of up to a few metres; nothing jumped further.
    same_places(&places_before, &places(&rw), rw.rules().couple_reach);
    for v in &expected {
        assert_eq!(rw.vehicle(*v).unwrap().whereabouts, Whereabouts::Train(train));
    }

    let places_coupled = places(&rw);
    let cut = rw.uncouple(train, 3, Keep::Front).unwrap();
    assert_eq!(rw.train_vehicles(train).unwrap(), &expected[..3]);
    assert_eq!(rw.cut(cut).unwrap().vehicles, &expected[3..]);
    assert_eq!(all_vehicles(&rw), before);
    same_places(&places_coupled, &places(&rw), 1e-9);

    let cut2 = rw.uncouple(train, 1, Keep::Rear).unwrap();
    assert_eq!(rw.cut(cut2).unwrap().vehicles, &expected[..1]);
    assert_eq!(rw.train_vehicles(train).unwrap(), &expected[1..3]);
    same_places(&places_coupled, &places(&rw), 1e-9);
    assert_no_overlap(&rw);
}

#[test]
fn coupling_needs_the_ends_to_be_close() {
    let (mut rw, e) = yard();
    let loco = rw.deliver(&[LOCO], TrackPos { edge: e, offset: 500.0 }, Dir::Forward).unwrap();
    let far = rw.deliver(&[WAGON], TrackPos { edge: e, offset: 700.0 }, Dir::Forward).unwrap();
    let train = rw.form_train(loco).unwrap();
    assert_eq!(rw.couple(train, far), Err(RailError::NotAdjacent));
    assert!(rw.cut(far).is_some());
}

#[test]
fn a_train_sent_to_couple_runs_up_to_the_cut_and_takes_it() {
    let (mut rw, e) = yard();
    let loco = rw.deliver(&[LOCO], TrackPos { edge: e, offset: 300.0 }, Dir::Forward).unwrap();
    let rake = rw.deliver(&[WAGON, WAGON], TrackPos { edge: e, offset: 1500.0 }, Dir::Forward).unwrap();
    let rake_vs = rw.cut(rake).unwrap().vehicles.clone();
    let rake_places = {
        let mut out = Vec::new();
        rw.cut_vehicle_places(&[rake], &mut out);
        out
    };
    let train = rw.form_train(loco).unwrap();
    rw.set_orders(train, vec![Order::GoTo(Destination::Couple(rake))], false).unwrap();
    let mut events = Vec::new();
    for m in 1..=30 {
        rw.advance(GameTime(m * 60));
        assert_no_overlap(&rw);
        events.extend(rw.drain_events());
    }
    assert!(
        events.iter().any(|e| matches!(e.event, Event::Coupled { train: t, cut, vehicles: 2 } if t == train && cut == rake)),
        "{events:?}"
    );
    assert_eq!(&rw.train_vehicles(train).unwrap()[..2], rake_vs.as_slice());
    let mut now = Vec::new();
    rw.train_vehicle_places(&[train], &mut now);
    for (a, b) in rake_places.iter().zip(&now) {
        assert_eq!(a.vehicle, b.vehicle);
        assert!((a.offset - b.offset).abs() < 1e-6, "the rake did not move when coupled");
    }
    assert_eq!(rw.train_status(train), Some(TrainStatus::Idle));
}

#[test]
fn a_dissolved_train_becomes_a_cut_in_the_same_place() {
    let (mut rw, e) = yard();
    let t = train_at(&mut rw, TrackPos { edge: e, offset: 600.0 }, Dir::Backward, 3);
    let vs = rw.train_vehicles(t).unwrap().to_vec();
    let before = places(&rw);
    let cut = rw.dissolve_train(t).unwrap();
    assert_eq!(rw.cut(cut).unwrap().vehicles, vs);
    same_places(&before, &places(&rw), 1e-9);
    assert_eq!(rw.trains().count(), 0);
}

#[test]
fn a_moving_train_cannot_be_split() {
    let (mut rw, e) = yard();
    let t = train_at(&mut rw, TrackPos { edge: e, offset: 300.0 }, Dir::Forward, 3);
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(TrackPos { edge: e, offset: 1900.0 }))], false).unwrap();
    rw.advance(GameTime(30));
    assert!(rw.train_speed(t).unwrap() > 0.0);
    assert_eq!(rw.uncouple(t, 1, Keep::Front), Err(RailError::NotStopped));
    rw.advance(GameTime(0) + Span::hours(1));
    assert!(rw.uncouple(t, 1, Keep::Front).is_ok());
}

#[test]
fn loading_a_train_makes_it_heavier() {
    let (mut rw, e) = yard();
    let t = train_at(&mut rw, TrackPos { edge: e, offset: 600.0 }, Dir::Forward, 2);
    let empty = rw.train_tonnes(t).unwrap();
    let coal = rw.catalog().id("coal").unwrap();
    let catalog = rw.catalog().clone();
    for (_, hold) in rw.train_holds_mut(t).unwrap() {
        hold.put(coal, 50.0, &catalog);
    }
    rw.set_orders(t, vec![], false).unwrap();
    rw.advance(GameTime(1));
    assert!((rw.train_tonnes(t).unwrap() - empty - 100.0).abs() < 1e-6);
}

#[test]
fn turning_back_leaves_every_vehicle_where_it_stood() {
    let (mut rw, e) = yard();
    let cut = rw.deliver(&[LOCO, WAGON, WAGON, WAGON], TrackPos { edge: e, offset: 1000.0 }, Dir::Forward).unwrap();
    let train = rw.form_train(cut).unwrap();
    let engine = rw.train_vehicles(train).unwrap()[0];
    let before = places(&rw);

    // The destination is behind the train, so it turns round before setting off.
    rw.set_orders(train, vec![Order::GoTo(Destination::Track(TrackPos { edge: e, offset: 200.0 }))], false).unwrap();
    rw.advance(GameTime(2));
    let after = places(&rw);
    assert_eq!(after[0].dir, Dir::Backward, "the train should have turned back");
    for (was, is) in before.iter().zip(&after) {
        assert_eq!(was.vehicle, is.vehicle);
        assert!((was.offset - is.offset).abs() < 5.0, "{:?} jumped from {} to {}", is.vehicle, was.offset, is.offset);
    }
    // The engine is now at the rear, pushing.
    assert_eq!(rw.train_vehicles(train).unwrap().last(), Some(&engine));
}
