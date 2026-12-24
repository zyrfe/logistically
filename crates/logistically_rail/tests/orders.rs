//! New orders given to trains on the move: whatever they are and wherever they send the
//! train, it keeps hold of the track it stands on, never stops dead or turns round at
//! speed, and goes where it was last sent.
mod common;
use common::*;
use logistically_core::{GameTime, Rng, Span, TrainId};
use logistically_rail::*;

/// A junction: a line from the west end W to the junction J, and two lines on from J,
/// to E and to B, both leaving J on its far side. Every piece of track is reversible.
/// Returns [W-J, J-E, J-B].
fn junction(rw: &mut Railway, lengths: [f64; 3]) -> [EdgeId; 3] {
    let w = rw.add_node();
    let j = rw.add_node();
    let e = rw.add_node();
    let b = rw.add_node();
    let reversible = |s: EdgeSpec| EdgeSpec { reversible: true, ..s };
    [((w, Side::B), (j, Side::A)), ((j, Side::B), (e, Side::A)), ((j, Side::B), (b, Side::A))]
        .into_iter()
        .zip(lengths)
        .map(|((from, to), len)| rw.add_edge(reversible(spec(from, to, len))).unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}

/// Advances a second at a time, checking the train never loses hold of its track and
/// never slows faster than its brakes could manage. Returns the events.
fn run_watching(rw: &mut Railway, train: TrainId, seconds: i64) -> Vec<Timed> {
    let mut events = Vec::new();
    let start = rw.now().0;
    for s in 1..=seconds {
        let before = rw.train_speed(train).unwrap();
        rw.advance(GameTime(start + s));
        assert_no_overlap(rw);
        let after = rw.train_speed(train).unwrap();
        assert!(before - after < 1.0, "{train:?} slowed from {before} to {after} m/s in a second at {:?}", rw.now());
        if rw.train_status(train) == Some(TrainStatus::Idle) {
            assert_eq!(after, 0.0, "{train:?} has no orders but is still moving");
        }
        events.extend(rw.drain_events());
    }
    events
}

#[test]
fn a_train_sent_back_up_another_line_while_running_turns_and_gets_there() {
    let mut rw = railway();
    let [w, e, b] = junction(&mut rw, [1500.0, 2300.0, 1500.0]);
    let t = train_at(&mut rw, TrackPos { edge: e, offset: 300.0 }, Dir::Forward, 2);
    // Running out toward the end of one line...
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(TrackPos { edge: e, offset: 2200.0 }))], false).unwrap();
    run_watching(&mut rw, t, 60);
    assert!(rw.train_speed(t).unwrap() > 10.0);
    // ...it is sent to the far end of the other, which is behind it.
    let far = TrackPos { edge: b, offset: 1400.0 };
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(far))], false).unwrap();
    let events = run_watching(&mut rw, t, 3600);
    assert_eq!(arrivals(&events, t), vec![Destination::Track(far)], "{}", rw.describe_train(t));
    // And can be sent anywhere again from there.
    let back = TrackPos { edge: w, offset: 200.0 };
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(back))], false).unwrap();
    let events = run_watching(&mut rw, t, 3600);
    assert_eq!(arrivals(&events, t), vec![Destination::Track(back)], "{}", rw.describe_train(t));
}

#[test]
fn a_train_turned_round_where_it_stands_keeps_hold_of_the_track_it_runs_over() {
    // Turning round puts the train afresh on the track it stands on; its new
    // reservation starts inside a unit it already holds, and that unit must stay held
    // until the tail has run right through it.
    let mut rw = railway();
    let [w, e, _] = junction(&mut rw, [1500.0, 2300.0, 1500.0]);
    let t = train_at(&mut rw, TrackPos { edge: e, offset: 1500.0 }, Dir::Forward, 0);
    let to = TrackPos { edge: w, offset: 300.0 };
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(to))], false).unwrap();
    let events = run_watching(&mut rw, t, 3600);
    assert_eq!(arrivals(&events, t), vec![Destination::Track(to)], "{}", rw.describe_train(t));
}

#[test]
fn a_moving_train_told_to_wait_or_given_no_orders_brakes_to_a_stand() {
    let mut rw = railway();
    let [_, e, _] = junction(&mut rw, [1500.0, 5000.0, 1500.0]);
    let t = train_at(&mut rw, TrackPos { edge: e, offset: 300.0 }, Dir::Forward, 4);
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(TrackPos { edge: e, offset: 4900.0 }))], false).unwrap();
    run_watching(&mut rw, t, 90);
    rw.set_orders(t, vec![Order::Wait(Span::minutes(5))], false).unwrap();
    run_watching(&mut rw, t, 120);
    assert_eq!(rw.train_speed(t), Some(0.0));
    assert_eq!(rw.train_status(t), Some(TrainStatus::Waiting));
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(TrackPos { edge: e, offset: 4900.0 }))], false).unwrap();
    run_watching(&mut rw, t, 60);
    rw.set_orders(t, Vec::new(), false).unwrap();
    run_watching(&mut rw, t, 120);
    assert_eq!(rw.train_status(t), Some(TrainStatus::Idle));
}

#[test]
fn a_moving_train_sent_on_ahead_runs_on_without_stopping() {
    let mut rw = railway();
    let [_, e, _] = junction(&mut rw, [1500.0, 8000.0, 1500.0]);
    let t = train_at(&mut rw, TrackPos { edge: e, offset: 300.0 }, Dir::Forward, 4);
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(TrackPos { edge: e, offset: 4000.0 }))], false).unwrap();
    run_watching(&mut rw, t, 90);
    let speed = rw.train_speed(t).unwrap();
    rw.set_orders(t, vec![Order::GoTo(Destination::Track(TrackPos { edge: e, offset: 7900.0 }))], false).unwrap();
    for _ in 0..60 {
        run_watching(&mut rw, t, 1);
        assert!(rw.train_speed(t).unwrap() >= speed - 0.5, "it slowed for new orders that send it on");
    }
}

/// Trains on a junction given new orders at random moments, moving or not, to random
/// places, waits and nothing at all: each always gets to the last place it was sent.
#[test]
fn trains_given_orders_at_random_moments_always_get_where_they_were_last_sent() {
    for seed in 0..400u64 {
        let mut rng = Rng::new(seed);
        let mut rw = railway();
        let lengths = [rng.range(300.0, 3000.0), rng.range(300.0, 3000.0), rng.range(300.0, 3000.0)];
        let edges = junction(&mut rw, lengths);
        let e0 = edges[rng.below(3)];
        let len0 = rw.network().edge(e0).unwrap().length();
        let dir = if rng.chance(0.5) { Dir::Forward } else { Dir::Backward };
        let head = TrackPos { edge: e0, offset: rng.range(150.0, len0 - 150.0) };
        let mut kinds = vec![LOCO];
        kinds.extend(std::iter::repeat_n(WAGON, rng.below(8)));
        let Ok(cut) = rw.deliver(&kinds, head, dir) else { continue };
        let t = rw.form_train(cut).unwrap();
        let mut last = None;
        for _ in 0..6 {
            let e = edges[rng.below(3)];
            let len = rw.network().edge(e).unwrap().length();
            let to = TrackPos { edge: e, offset: rng.range(5.0, len - 5.0) };
            let orders = match rng.below(4) {
                0 => vec![Order::Wait(Span::seconds(30)), Order::GoTo(Destination::Track(to))],
                1 => Vec::new(),
                _ => vec![Order::GoTo(Destination::Track(to))],
            };
            last = (!orders.is_empty()).then_some(to);
            rw.set_orders(t, orders, false).unwrap();
            run_watching(&mut rw, t, 1 + rng.below(200) as i64);
        }
        let _ = rw.drain_events().count();
        let end = rw.now() + Span::hours(3);
        rw.advance(end);
        assert_no_overlap(&rw);
        let events: Vec<Timed> = rw.drain_events().collect();
        assert_eq!(rw.train_status(t), Some(TrainStatus::Idle), "seed {seed}: {}", rw.describe_train(t));
        if let Some(to) = last {
            let got = arrivals(&events, t);
            let there = got.last() == Some(&Destination::Track(to)) || {
                // It may have arrived before the last check began.
                let (de, pos) = rw.train_extent(t).unwrap().head().unwrap();
                de.edge == to.edge && (rw.network().edge(de.edge).unwrap().offset(de.dir, pos) - to.offset).abs() < 0.5
            };
            assert!(there, "seed {seed}: not at {to:?}: {}", rw.describe_train(t));
        }
    }
}
