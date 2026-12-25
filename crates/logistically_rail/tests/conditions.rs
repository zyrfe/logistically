//! Snow, ice and closures set on edges from outside, with trains running.
mod common;
use common::period::*;
use logistically_core::{GameTime, Rng, Span, TrainId};
use logistically_rail::*;

fn limit(v: f64) -> EdgeCondition {
    EdgeCondition { speed_limit: Some(v), ..EdgeCondition::default() }
}

fn shut() -> EdgeCondition {
    EdgeCondition { closed: true, ..EdgeCondition::default() }
}

/// Twelve level edges of 500 m, and a train of four loaded cars bound for the last.
fn twelve(rules: Rules) -> (Railway, Vec<EdgeId>, TrainId) {
    let mut rw = Railway::new(rules, common::catalog(), kinds()).unwrap();
    let line = profile(&mut rw, &[(500.0, 0.0); 12]);
    let t = train(&mut rw, TrackPos { edge: line[0], offset: 200.0 }, &[GONDOLA; 4]);
    go(&mut rw, t, line[11], 400.0);
    (rw, line, t)
}

fn head(rw: &Railway, t: TrainId) -> (EdgeId, f64) {
    let (de, pos) = rw.train_extent(t).unwrap().head().unwrap();
    (de.edge, pos)
}

#[test]
fn a_running_train_is_down_to_a_new_limit_ahead_of_it_and_picks_up_again_beyond() {
    for rules in [Rules::default(), Rules::period()] {
        let (mut rw, line, t) = twelve(rules);
        rw.advance(GameTime(200));
        rw.set_condition(line[6], limit(3.0)).unwrap();
        let mut seen = false;
        let mut after: f64 = 0.0;
        for s in 201..=1500 {
            rw.advance(GameTime(s));
            let v = rw.train_speed(t).unwrap();
            let on = rw.train_extent(t).unwrap().pieces.iter().any(|p| p.de.edge == line[6]);
            if on {
                assert!(v <= 3.0 + 0.1, "{v} m/s on the slow edge at {s} s");
                seen = true;
            } else if seen {
                after = after.max(v);
            }
        }
        assert!(seen && after > 8.0, "{seen} {after}");
    }
}

#[test]
fn a_limit_put_on_under_a_train_is_braked_for_at_the_ordinary_rate() {
    let (mut rw, line, t) = twelve(Rules::period());
    rw.advance(GameTime(300));
    let before = rw.train_speed(t).unwrap();
    rw.set_conditions(line.iter().map(|&e| (e, limit(2.0)))).unwrap();
    rw.advance(GameTime(302));
    let soon = rw.train_speed(t).unwrap();
    assert!(soon < before, "it takes notice at once");
    assert!(soon > before - 1.0, "but does not stop dead: {before} to {soon}");
    rw.advance(GameTime(400));
    assert!((rw.train_speed(t).unwrap() - 2.0).abs() < 0.05);
    // And runs up again when the limit is lifted.
    rw.set_conditions(line.iter().map(|&e| (e, EdgeCondition::default()))).unwrap();
    rw.advance(GameTime(460));
    assert!(rw.train_speed(t).unwrap() > 6.0);
}

#[test]
fn a_train_stops_short_of_a_closed_edge_and_goes_on_when_it_opens() {
    let (mut rw, line, t) = twelve(Rules::period());
    rw.advance(GameTime(200));
    rw.set_condition(line[7], shut()).unwrap();
    let mut events = Vec::new();
    for s in 201..=7200 {
        rw.advance(GameTime(s));
        assert!(rw.train_extent(t).unwrap().pieces.iter().all(|p| p.de.edge != line[7]), "ran into the drift");
        events.extend(rw.drain_events());
    }
    assert_eq!(rw.train_speed(t), Some(0.0));
    let (edge, pos) = head(&rw, t);
    assert!(edge == line[6] && pos > 499.0, "it comes right up to it: {pos} m along {edge:?}");
    let told = events.iter().filter(|e| matches!(e.event, Event::NoRoute { .. })).count();
    assert_eq!(told, 1, "said once, not every two minutes: {events:?}");
    rw.set_condition(line[7], EdgeCondition::default()).unwrap();
    rw.advance(GameTime(7210));
    assert!(rw.train_speed(t).unwrap() > 0.0, "off at once");
    rw.advance(GameTime(9000));
    assert_eq!(head(&rw, t).0, line[11]);
}

#[test]
fn a_train_too_close_to_stop_runs_through_and_one_standing_on_the_edge_may_leave() {
    let (mut rw, line, t) = twelve(Rules::period());
    let mut s = 0;
    while head(&rw, t).0 != line[4] || head(&rw, t).1 < 440.0 {
        s += 1;
        rw.advance(GameTime(s));
    }
    rw.set_condition(line[5], shut()).unwrap();
    rw.advance(GameTime(s + 1800));
    assert_eq!(head(&rw, t).0, line[11]);

    // Shut the edge it stands on: it can still go back the way it came.
    rw.set_condition(line[11], shut()).unwrap();
    go(&mut rw, t, line[8], 250.0);
    rw.advance(GameTime(s + 3600));
    assert_eq!(head(&rw, t).0, line[8]);
    // But not come again.
    go(&mut rw, t, line[11], 250.0);
    rw.advance(GameTime(s + 5400));
    assert_eq!(rw.train_status(t), Some(TrainStatus::NoRoute));
    assert_eq!(head(&rw, t).0, line[8]);
}

#[test]
fn a_running_train_takes_the_other_track_when_its_own_is_closed() {
    use common::{Section, auto_line};
    let mut rw = common::railway();
    let line = auto_line(&mut rw, &[Section::Single(3000.0), Section::Loop(600.0, 700.0), Section::Single(3000.0)]);
    let t = common::train_at(&mut rw, TrackPos { edge: line.sections[0][0], offset: 400.0 }, Dir::Forward, 2);
    rw.set_orders(t, vec![Order::GoTo(Destination::Location(line.east))], false).unwrap();
    rw.advance(GameTime(30));
    assert!(rw.train_speed(t).unwrap() > 0.0);
    rw.set_condition(line.sections[1][0], shut()).unwrap();
    let mut by_the_loop = false;
    for s in 31..=1200 {
        rw.advance(GameTime(s));
        let edges: Vec<EdgeId> = rw.train_extent(t).unwrap().pieces.iter().map(|p| p.de.edge).collect();
        assert!(!edges.contains(&line.sections[1][0]));
        by_the_loop |= edges.contains(&line.sections[1][1]);
    }
    assert!(by_the_loop);
    assert_eq!(rw.train_status(t), Some(TrainStatus::Idle));
}

#[test]
fn a_train_stalled_on_ice_goes_on_as_soon_as_it_thaws() {
    let mut rw = railway();
    let line = profile(&mut rw, &[&[(500.0, 0.0); 2][..], &[(500.0, 0.01); 6]].concat());
    let t = train(&mut rw, TrackPos { edge: line[0], offset: 200.0 }, &[GONDOLA; 8]);
    let ice = EdgeCondition { adhesion: 0.4, ..EdgeCondition::default() };
    rw.set_conditions(line[4..].iter().map(|&e| (e, ice))).unwrap();
    go(&mut rw, t, line[7], 400.0);
    rw.advance(GameTime(3000));
    assert_eq!(rw.train_status(t), Some(TrainStatus::Stalled));
    let at = head(&rw, t);
    rw.advance(GameTime(6000));
    assert_eq!(head(&rw, t), at, "it stands on its brakes and does not run back");
    rw.set_conditions(line[4..].iter().map(|&e| (e, EdgeCondition::default()))).unwrap();
    rw.advance(GameTime(6060));
    assert!(rw.train_speed(t).unwrap() > 0.0);
    rw.advance(GameTime(9000));
    assert_eq!(rw.train_status(t), Some(TrainStatus::Idle));
}

#[test]
fn bad_conditions_are_refused_and_change_nothing() {
    let (mut rw, line, _) = twelve(Rules::period());
    let bad = [
        limit(0.0),
        EdgeCondition { adhesion: 0.0, ..EdgeCondition::default() },
        EdgeCondition { resistance: f64::NAN, ..EdgeCondition::default() },
    ];
    for c in bad {
        assert_eq!(
            rw.set_conditions([(line[0], shut()), (line[1], c)]),
            Err(RailError::Network(NetworkError::BadMeasure))
        );
        assert_eq!(rw.network().condition(line[0]), EdgeCondition::default());
    }
    assert!(rw.set_condition(EdgeId(999), shut()).is_err());
}

#[test]
fn splitting_an_edge_leaves_its_condition_on_both_halves() {
    let (mut rw, line, _) = twelve(Rules::period());
    let c = EdgeCondition { speed_limit: Some(4.0), adhesion: 0.8, ..EdgeCondition::default() };
    rw.set_condition(line[5], c).unwrap();
    let (_, rest) = rw.split_edge(line[5], 200.0).unwrap();
    assert_eq!((rw.network().condition(line[5]), rw.network().condition(rest)), (c, c));
}

/// Period trains shuttling over a hilly line with loops while the weather does as it likes.
fn stormy_run(seed: u64) -> usize {
    use common::assert_no_overlap;
    let mut rng = Rng::new(seed);
    let mut rw = railway();
    let mut nodes = vec![rw.add_node()];
    let mut height = 300.0;
    let (mut mains, mut places, mut all) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..15 {
        let (a, b) = (nodes[i], rw.add_node());
        nodes.push(b);
        let length = rng.range(300.0, 1500.0);
        let rise = length * rng.range(-0.012, 0.012);
        let spec = EdgeSpec {
            from: (a, Side::B),
            to: (b, Side::A),
            length,
            height_from: height,
            height_to: height + rise,
            min_radius: rng.range(300.0, 3000.0),
            speed_limit: rng.range(6.0, 20.0),
            reversible: false,
        };
        height += rise;
        let main = rw.add_edge(spec.clone()).unwrap();
        mains.push(main);
        all.push(main);
        if i % 7 == 0 {
            let mut stretches = vec![(main, 15.0, length - 15.0)];
            if i == 7 {
                let side = rw.add_edge(spec).unwrap();
                all.push(side);
                stretches.push((side, 15.0, length - 15.0));
            }
            places.push(rw.add_location(Location { name: format!("{i}"), stretches }).unwrap());
        }
    }
    rw.signal_junctions();
    let mut trains = Vec::new();
    for (k, cars) in [(0, 1 + rng.below(6)), (14, 1 + rng.below(6))] {
        let length = rw.network().edge(mains[k]).unwrap().length();
        let t = train(&mut rw, TrackPos { edge: mains[k], offset: length - 20.0 }, &vec![GONDOLA; cars]);
        let to = |p: usize| [Order::GoTo(Destination::Location(places[p])), Order::Wait(Span::minutes(5))];
        let orders = if k == 0 { [to(2), to(0)] } else { [to(0), to(2)] };
        rw.set_orders(t, orders.concat(), true).unwrap();
        trains.push(t);
    }
    let hardest = trains
        .iter()
        .map(|&t| rw.train_consist(t).unwrap())
        .map(|c| c.all_brakes / c.mass + 0.012 * 9.81 + 0.12)
        .fold(0.0, f64::max);
    let mut arrived = 0;
    let mut last = vec![0.0; trains.len()];
    for s in 1..=12 * 3600 {
        if rng.below(400) == 0 {
            let edge = all[rng.below(all.len())];
            let condition = match rng.below(6) {
                0 => shut(),
                1 => limit(rng.range(1.0, 8.0)),
                2 => EdgeCondition { adhesion: rng.range(0.4, 1.0), resistance: 1.4, ..EdgeCondition::default() },
                _ => EdgeCondition::default(),
            };
            rw.set_condition(edge, condition).unwrap();
        }
        rw.advance(GameTime(s));
        for (last, &t) in last.iter_mut().zip(&trains) {
            let v = rw.train_speed(t).unwrap();
            assert!(*last - v <= hardest, "seed {seed} at {s} s: {t:?} went from {last} to {v} m/s in a second");
            *last = v;
        }
        if s % 10 == 0 {
            assert_no_overlap(&rw);
        }
        arrived += rw.drain_events().filter(|e| matches!(e.event, Event::Arrived { .. })).count();
    }
    // The weather clears, and both get going again.
    rw.set_conditions(all.iter().map(|&e| (e, EdgeCondition::default()))).unwrap();
    rw.advance(GameTime(24 * 3600));
    let events: Vec<Timed> = rw.drain_events().collect();
    for &t in &trains {
        let n = common::arrivals(&events, t).len();
        if n < 3 {
            println!("seed {seed}: {n} arrivals since it cleared, {:?} {}", rw.train_status(t), rw.describe_train(t));
            for e in events.iter().take(12) {
                println!("  {e:?}");
            }
        }
        assert!(n >= 3, "seed {seed}: {t:?} arrived {n} times in half a day of fair weather");
    }
    arrived
}

#[test]
fn trains_never_meet_or_stop_dead_whatever_the_weather_does() {
    let arrived: Vec<usize> = (1..=30).map(stormy_run).collect();
    println!("{arrived:?}");
    assert!(arrived.iter().sum::<usize>() > 100, "{arrived:?}");
}
