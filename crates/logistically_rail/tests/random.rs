//! Seeded random runs: whatever the trains are told to do, and wherever the track is
//! split under them, no two trains or cuts ever stand on the same track, and no vehicle
//! is lost.
mod common;
use common::*;
use logistically_core::{GameTime, Rng, Span, TrainId};
use logistically_rail::*;

/// Splits a random edge at a random point, as the land does when a branch is laid from
/// part-way along it. Returns whether it split (a split on a signal is refused).
fn random_split(rw: &mut Railway, rng: &mut Rng) -> bool {
    let edges: Vec<(EdgeId, f64)> = rw.network().edges().map(|(id, e)| (id, e.length())).collect();
    let (edge, length) = edges[rng.below(edges.len())];
    if length < 2.0 {
        return false;
    }
    let at = rng.range(0.5, length - 0.5);
    match rw.split_edge(edge, at) {
        Ok(_) => true,
        Err(RailError::Network(NetworkError::AtSignal)) => false,
        Err(e) => panic!("splitting {edge:?} at {at} of {length}: {e}"),
    }
}

/// Returns how many arrivals there were, so the caller can check the runs did something.
fn random_run(seed: u64) -> usize {
    let mut rng = Rng::new(seed);
    let mut rw = railway();
    let kind = if rng.chance(0.5) { SignalKind::Path } else { SignalKind::Block };
    let mut sections = vec![Section::Single(rng.range(800.0, 1500.0))];
    for _ in 0..2 + rng.below(3) {
        sections.push(Section::Single(rng.range(500.0, 3000.0)));
        sections.push(if rng.chance(0.5) {
            Section::Loop(rng.range(150.0, 900.0), rng.range(150.0, 900.0))
        } else {
            Section::Loop3(rng.range(150.0, 900.0), rng.range(150.0, 900.0), rng.range(150.0, 900.0))
        });
    }
    sections.push(Section::Single(rng.range(500.0, 3000.0)));
    sections.push(Section::Single(rng.range(800.0, 1500.0)));
    let line = line(&mut rw, &sections, kind);
    if std::env::var("RAIL_DEBUG").is_ok() {
        eprintln!("{kind:?} {sections:?}");
    }

    let mut places: Vec<LocationId> = vec![line.west, line.east];
    places.extend(line.loop_tracks.iter().map(|l| l.2));
    // Put trains on some loop tracks and at the terminals, and a few loose wagons.
    let mut trains: Vec<TrainId> = Vec::new();
    let mut starts: Vec<(TrackPos, Dir)> = vec![
        (TrackPos { edge: line.sections[0][0], offset: 400.0 }, Dir::Forward),
    ];
    let last = *line.sections.last().unwrap().first().unwrap();
    let last_len = rw.network().edge(last).unwrap().length();
    starts.push((TrackPos { edge: last, offset: last_len - 400.0 }, Dir::Backward));
    for (s, _, _) in &line.loop_tracks {
        for &e in &line.sections[*s] {
            let len = rw.network().edge(e).unwrap().length();
            if rng.chance(0.4) {
                let dir = if rng.chance(0.5) { Dir::Forward } else { Dir::Backward };
                let off = if dir == Dir::Forward { len - 30.0 } else { 30.0 };
                starts.push((TrackPos { edge: e, offset: off }, dir));
            }
        }
    }
    for (pos, dir) in starts {
        let wagons = rng.below(6);
        let mut kinds = vec![LOCO];
        kinds.extend(std::iter::repeat_n(WAGON, wagons));
        if let Ok(cut) = rw.deliver(&kinds, pos, dir) {
            if rng.chance(0.15) {
                continue; // Left standing as a cut.
            }
            trains.push(rw.form_train(cut).unwrap());
        }
    }
    let vehicle_count = |rw: &Railway| -> usize {
        rw.trains().map(|t| rw.train_vehicles(t).unwrap().len()).sum::<usize>()
            + rw.cuts().map(|(_, c)| c.vehicles.len()).sum::<usize>()
    };
    let vehicles = vehicle_count(&rw);
    for &t in &trains {
        let mut orders = Vec::new();
        for _ in 0..2 + rng.below(3) {
            orders.push(Order::GoTo(Destination::Location(places[rng.below(places.len())])));
            orders.push(Order::Wait(Span::seconds(rng.below(900) as i64)));
        }
        if std::env::var("RAIL_DEBUG").is_ok() {
            eprintln!("{t:?} {:?} {orders:?}", rw.train_extent(t));
        }
        rw.set_orders(t, orders, true).unwrap();
    }
    let mut now = GameTime(0);
    let end = GameTime(0) + Span::hours(12);
    let mut arrived = 0;
    let mut splits = 0;
    while now < end {
        now += Span::seconds(1 + rng.below(240) as i64);
        rw.advance(now);
        assert_no_overlap(&rw);
        if rng.chance(0.15) && random_split(&mut rw, &mut rng) {
            splits += 1;
            assert_no_overlap(&rw);
            assert_eq!(vehicle_count(&rw), vehicles, "seed {seed}, after a split");
        }
        let evs: Vec<Timed> = rw.drain_events().collect();
        arrived += evs.iter().filter(|e| matches!(e.event, Event::Arrived { .. })).count();
        if std::env::var("RAIL_DEBUG").is_ok() {
            for e in evs {
                eprintln!("{e:?}");
            }
        }
    }
    if std::env::var("RAIL_DEBUG").is_ok() {
        for &t in &trains {
            eprintln!("{t:?} {:?} {:?}", rw.train_status(t), rw.train_extent(t));
            eprintln!("  {}", rw.describe_train(t));
        }
    }
    assert_eq!(vehicle_count(&rw), vehicles, "seed {seed}");
    assert!(splits > 5, "seed {seed}: only {splits} splits");
    arrived
}

#[test]
fn randomised_runs_never_put_two_trains_on_the_same_track() {
    let only = std::env::var("RAIL_SEED").ok().and_then(|s| s.parse().ok());
    let mut arrivals = Vec::new();
    for seed in 0..40 {
        if only.is_some_and(|o: u64| o != seed) {
            continue;
        }
        arrivals.push(random_run(seed));
    }
    // Random orders with wagons left on loop tracks often gridlock for real (each train
    // sent to where another stands, every loop track taken, a loop track blocked by
    // wagons): no dispatcher can untangle those, and the railway reports them. This
    // test is about safety. It must still have exercised plenty of movement.
    eprintln!("arrivals per run: {arrivals:?}");
    assert!(only.is_some() || arrivals.iter().sum::<usize>() > 500, "{arrivals:?}");
}

/// Two trains shuttling end to end over a randomly shaped line with passing loops,
/// starting from random places, with the track split under them now and then: the case
/// the signalling must keep moving. Signals are placed by hand here; see below for the
/// same with the railway's own junction signals and more trains.
#[test]
fn seeded_shuttles_through_passing_loops_never_gridlock() {
    for seed in 0..24 {
        let mut rng = Rng::new(1000 + seed);
        let mut rw = railway();
        let kind = if seed % 2 == 0 { SignalKind::Path } else { SignalKind::Block };
        let mut sections = vec![Section::Single(1200.0)];
        for _ in 0..1 + rng.below(3) {
            sections.push(Section::Single(rng.range(500.0, 4000.0)));
            sections.push(Section::Loop(rng.range(300.0, 900.0), rng.range(300.0, 900.0)));
        }
        sections.push(Section::Single(rng.range(500.0, 4000.0)));
        sections.push(Section::Single(1200.0));
        let line = line(&mut rw, &sections, kind);
        let last = *line.sections.last().unwrap().first().unwrap();
        // Candidate starting places: both terminals and every loop track, either way.
        let mut spots = vec![
            (TrackPos { edge: line.sections[0][0], offset: 400.0 }, Dir::Forward),
            (TrackPos { edge: last, offset: 800.0 }, Dir::Backward),
        ];
        for (s, t, _) in &line.loop_tracks {
            let dir = if rng.chance(0.5) { Dir::Forward } else { Dir::Backward };
            let e = line.sections[*s][*t];
            let len = rw.network().edge(e).unwrap().length();
            let off = if dir == Dir::Forward { len - 20.0 } else { 20.0 };
            spots.push((TrackPos { edge: e, offset: off }, dir));
        }
        let mut trains = Vec::new();
        while trains.len() < 2 {
            let (pos, dir) = spots.swap_remove(rng.below(spots.len()));
            let Ok(cut) = rw.deliver(&{
                let mut k = vec![LOCO];
                k.extend(std::iter::repeat_n(WAGON, 1 + rng.below(8)));
                k
            }, pos, dir) else {
                continue;
            };
            let t = rw.form_train(cut).unwrap();
            let (a, b) = if rng.chance(0.5) { (line.east, line.west) } else { (line.west, line.east) };
            let wait = |rng: &mut Rng| Order::Wait(Span::seconds(60 + rng.below(600) as i64));
            let orders = vec![
                Order::GoTo(Destination::Location(a)),
                wait(&mut rng),
                Order::GoTo(Destination::Location(b)),
                wait(&mut rng),
            ];
            rw.set_orders(t, orders, true).unwrap();
            trains.push(t);
        }
        let mut events = Vec::new();
        let mut now = GameTime(0);
        while now < GameTime(0) + Span::days(1) {
            now += Span::seconds(1 + rng.below(120) as i64);
            rw.advance(now);
            assert_no_overlap(&rw);
            // Splitting track must not change how the trains get on.
            if rng.chance(0.02) {
                random_split(&mut rw, &mut rng);
                assert_no_overlap(&rw);
            }
            events.extend(rw.drain_events());
        }
        for &t in &trains {
            let n = arrivals(&events, t).len();
            if n < 8 {
                for &u in &trains {
                    eprintln!("{u:?} {:?}\n  {}", rw.train_extent(u), rw.describe_train(u));
                }
                let tail: Vec<_> = events.iter().rev().take(12).collect();
                eprintln!("{sections:?}\n{tail:?}");
            }
            assert!(n >= 8, "seed {seed}: {t:?} made only {n} trips");
        }
    }
}

/// Two to four trains shuttling end to end over randomly shaped lines, signalled only by
/// the railway itself at its junctions, with the track split under them now and then.
/// With at least one loop fewer than there are trains, the dispatcher must keep every
/// one of them moving: no gridlock, and nobody left waiting while the others run. (Five
/// trains on such lines still gridlock now and then; see the notes in `dispatch.rs`.)
#[test]
fn seeded_shuttles_on_junction_signals_all_keep_moving() {
    let only = std::env::var("RAIL_SEED").ok().and_then(|s| s.parse().ok());
    for seed in 0..40 {
        if only.is_some_and(|o: u64| o != seed) {
            continue;
        }
        let mut rng = Rng::new(5000 + seed);
        let mut rw = railway();
        let count = 2 + rng.below(3);
        let mut sections = vec![Section::Single(1200.0)];
        for _ in 0..count - 1 + rng.below(2) {
            sections.push(Section::Single(rng.range(500.0, 4000.0)));
            sections.push(if rng.chance(0.7) {
                Section::Loop(rng.range(300.0, 900.0), rng.range(300.0, 900.0))
            } else {
                Section::Loop3(rng.range(300.0, 900.0), rng.range(300.0, 900.0), rng.range(300.0, 900.0))
            });
        }
        sections.push(Section::Single(rng.range(500.0, 4000.0)));
        sections.push(Section::Single(1200.0));
        let line = auto_line(&mut rw, &sections);
        let last = *line.sections.last().unwrap().first().unwrap();
        let mut spots = vec![
            (TrackPos { edge: line.sections[0][0], offset: 400.0 }, Dir::Forward),
            (TrackPos { edge: last, offset: 800.0 }, Dir::Backward),
        ];
        for (s, t, _) in &line.loop_tracks {
            let dir = if rng.chance(0.5) { Dir::Forward } else { Dir::Backward };
            let e = line.sections[*s][*t];
            let len = rw.network().edge(e).unwrap().length();
            let off = if dir == Dir::Forward { len - 20.0 } else { 20.0 };
            spots.push((TrackPos { edge: e, offset: off }, dir));
        }
        let mut trains = Vec::new();
        while trains.len() < count {
            let (pos, dir) = spots.swap_remove(rng.below(spots.len()));
            let mut kinds = vec![LOCO];
            kinds.extend(std::iter::repeat_n(WAGON, 1 + rng.below(8)));
            let Ok(cut) = rw.deliver(&kinds, pos, dir) else {
                continue;
            };
            let t = rw.form_train(cut).unwrap();
            let (a, b) = if dir == Dir::Forward { (line.east, line.west) } else { (line.west, line.east) };
            let wait = |rng: &mut Rng| Order::Wait(Span::seconds(60 + rng.below(600) as i64));
            let orders = vec![
                Order::GoTo(Destination::Location(a)),
                wait(&mut rng),
                Order::GoTo(Destination::Location(b)),
                wait(&mut rng),
            ];
            rw.set_orders(t, orders, true).unwrap();
            trains.push(t);
        }
        let mut events = Vec::new();
        let mut now = GameTime(0);
        while now < GameTime(0) + Span::days(1) {
            now += Span::seconds(1 + rng.below(120) as i64);
            rw.advance(now);
            assert_no_overlap(&rw);
            if rng.chance(0.02) {
                random_split(&mut rw, &mut rng);
                rw.signal_junctions();
                assert_no_overlap(&rw);
            }
            events.extend(rw.drain_events());
        }
        let trips: Vec<usize> = trains.iter().map(|&t| arrivals(&events, t).len()).collect();
        let gridlocks = events.iter().filter(|e| matches!(e.event, Event::Gridlock { .. })).count();
        if trips.iter().any(|&n| n < 6) || gridlocks > 0 || only.is_some() {
            for &u in &trains {
                eprintln!("{u:?} {:?}\n  {}", rw.train_extent(u), rw.describe_train(u));
            }
            let tail: Vec<_> = events.iter().rev().take(12).collect();
            eprintln!("{sections:?}\n{tail:?}");
        }
        assert_eq!(gridlocks, 0, "seed {seed}: trips {trips:?}");
        assert!(trips.iter().all(|&n| n >= 6), "seed {seed}: trips {trips:?}");
    }
}
