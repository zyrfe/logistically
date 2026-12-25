//! Plan a run, then run it, and compare.
mod common;
use common::period::*;
use logistically_core::{GameTime, Rng, Span};
use logistically_rail::*;

/// The worst difference, in seconds, between when a plan has a train entering and clearing
/// each edge, arriving and leaving, and when it does, with how long the run took.
fn compare(rw: &mut Railway, t: logistically_core::TrainId, calls: &[Call]) -> (f64, f64) {
    let plan = rw.plan_train_run(t, calls).expect("can be planned");
    let begin = rw.now().0 as f64;
    let orders = calls.iter().flat_map(|c| [Order::GoTo(c.to), Order::Wait(c.stand)]).collect();
    rw.set_orders(t, orders, false).unwrap();
    // Occupation of edges as it happens, looked at every quarter second.
    let step = 0.25;
    let mut real: Vec<EdgePass> = Vec::new();
    let mut arrivals = Vec::new();
    let mut now = 0.0;
    while now < plan.calls.last().unwrap().depart + 600.0 {
        rw.advance_to(begin + now);
        arrivals.extend(rw.drain_events().filter(|e| matches!(e.event, Event::Arrived { .. })).map(|e| e.time));
        let on = rw.train_extent(t).unwrap();
        for p in &on.pieces {
            if !real.iter().any(|r| r.edge == p.de.edge && r.clear.is_none()) {
                real.push(EdgePass { edge: p.de.edge, dir: p.de.dir, enter: now, clear: None });
            }
        }
        for r in real.iter_mut().filter(|r| r.clear.is_none()) {
            if !on.pieces.iter().any(|p| p.de.edge == r.edge) {
                r.clear = Some(now);
            }
        }
        now += step;
    }
    let edges = |passes: &[EdgePass]| passes.iter().map(|p| (p.edge, p.dir)).collect::<Vec<_>>();
    assert_eq!(edges(&plan.passes), edges(&real), "the same track in the same order");
    let mut worst: f64 = 0.0;
    for (p, r) in plan.passes.iter().zip(&real) {
        worst = worst.max((p.enter - r.enter).abs());
        match (p.clear, r.clear) {
            (Some(a), Some(b)) => worst = worst.max((a - b).abs()),
            (a, b) => assert_eq!(a, b, "{p:?} {r:?}"),
        }
    }
    assert_eq!(arrivals.len(), calls.len());
    for (c, a) in plan.calls.iter().zip(&arrivals) {
        worst = worst.max((c.arrive + begin - a.0 as f64).abs());
    }
    (worst, plan.duration())
}

fn random_line(rw: &mut Railway, rng: &mut Rng) -> Vec<EdgeId> {
    let shape: Vec<(f64, f64)> = (0..30).map(|_| (rng.range(60.0, 1500.0), rng.range(-0.012, 0.012))).collect();
    let line = profile(rw, &shape);
    let conditions: Vec<_> = line
        .iter()
        .map(|&e| {
            let speed_limit = rng.chance(0.5).then(|| rng.range(3.0, 20.0));
            let adhesion = if rng.chance(0.2) { 0.8 } else { 1.0 };
            (e, EdgeCondition { speed_limit, adhesion, ..EdgeCondition::default() })
        })
        .collect();
    rw.set_conditions(conditions).unwrap();
    line
}

#[test]
fn a_lone_train_keeps_to_its_plan_over_hills_limits_stops_and_turns() {
    let mut overall: f64 = 0.0;
    for seed in 1..=40 {
        let mut rng = Rng::new(seed);
        let mut rw = railway();
        let line = random_line(&mut rw, &mut rng);
        let cars = if rng.chance(0.3) { vec![COACH; 3] } else { vec![GONDOLA; 1 + rng.below(7)] };
        let first = 3 + rng.below(3);
        let begin = TrackPos { edge: line[first], offset: rw.network().edge(line[first]).unwrap().length() / 2.0 };
        let t = train(&mut rw, begin, &cars);
        // Out, back, out again: turning at each.
        let call = |rw: &Railway, k: usize, stand: i64| {
            let offset = rw.network().edge(line[k]).unwrap().length() * 0.4;
            Call { to: Destination::Track(TrackPos { edge: line[k], offset }), stand: Span::seconds(stand) }
        };
        let calls = [call(&rw, 14, 120), call(&rw, 24, 600), call(&rw, 8, 60), call(&rw, 20, 0)];
        let (worst, took) = compare(&mut rw, t, &calls);
        overall = overall.max(worst);
        // The run is looked at every quarter second and arrivals are told in whole ones.
        assert!(worst <= 2.0, "seed {seed}: {worst} s out in a run of {took} s");
    }
    println!("worst difference in 40 period runs: {overall:.2} s");
}

#[test]
fn a_plan_under_the_first_rules_is_close_too() {
    let mut rw = common::railway();
    let sections: Vec<common::Section> = (0..20).map(|i| common::Section::Single(400.0 + 150.0 * f64::from(i))).collect();
    let line = common::auto_line(&mut rw, &sections);
    let t = common::train_at(&mut rw, TrackPos { edge: line.sections[0][0], offset: 300.0 }, Dir::Forward, 5);
    let calls = [Call { to: Destination::Location(line.east), stand: Span::seconds(0) }];
    let (worst, took) = compare(&mut rw, t, &calls);
    println!("first rules: {worst:.2} s out in {took:.0} s");
    assert!(worst <= 0.02 * took, "{worst} s in {took} s");
}

#[test]
fn a_plan_moves_nothing_and_can_be_made_for_a_train_that_does_not_exist() {
    let mut rw = railway();
    let line = profile(&mut rw, &[(500.0, 0.0); 20]);
    let c = rw.consist(&[(ENGINE, 0.0), (TENDER, 0.0), (GONDOLA, 18.0), (GONDOLA, 0.0)]).unwrap();
    let from = rw.standing_place(TrackPos { edge: line[0], offset: 100.0 }, Dir::Forward, c.length).unwrap();
    let to = |k: usize| Call {
        to: Destination::Track(TrackPos { edge: line[k], offset: 250.0 }),
        stand: Span::minutes(3),
    };
    let plan = rw.plan_run(&c, &from, &[to(10), to(19)]).unwrap();
    assert_eq!(rw.trains().count(), 0);
    assert_eq!(plan.passes.len(), 20);
    assert_eq!((plan.passes[0].enter, plan.passes[19].clear), (0.0, None));
    assert!(plan.passes.windows(2).all(|w| w[0].enter < w[1].enter));
    // The tail leaves an edge after the head has come on to the next.
    assert!(plan.passes.windows(2).all(|w| w[0].clear.unwrap() > w[1].enter));
    assert!((plan.calls[0].depart - plan.calls[0].arrive - 180.0).abs() < 1e-9);
    // The edge it calls on is not clear until after the stop.
    assert!(plan.passes[10].clear.unwrap() > plan.calls[0].depart);

    // Snow makes it slower, and a closure or a hill too steep makes it impossible.
    let slow = EdgeCondition { speed_limit: Some(3.0), ..EdgeCondition::default() };
    rw.set_condition(line[5], slow).unwrap();
    assert!(rw.plan_run(&c, &from, &[to(10)]).unwrap().duration() > plan.calls[0].arrive + 60.0);
    rw.set_condition(line[5], EdgeCondition { closed: true, ..slow }).unwrap();
    assert_eq!(rw.plan_run(&c, &from, &[to(3), to(10)]), Err(PlanError::NoRoute { call: 1 }));
}

#[test]
fn a_plan_says_where_a_train_would_stall() {
    let mut rw = railway();
    let line = profile(&mut rw, &[&[(500.0, 0.0); 4][..], &[(500.0, 0.025); 6]].concat());
    let t = train(&mut rw, TrackPos { edge: line[0], offset: 200.0 }, &[GONDOLA; 10]);
    let to = Destination::Track(TrackPos { edge: line[9], offset: 250.0 });
    let Err(PlanError::Stalls { edge, at }) = rw.plan_train_run(t, &[Call { to, stand: Span::seconds(0) }]) else {
        panic!("it cannot get up there")
    };
    rw.set_orders(t, vec![Order::GoTo(to)], false).unwrap();
    rw.advance(GameTime(3600));
    let stalled: Vec<Timed> =
        rw.drain_events().filter(|e| matches!(e.event, Event::Stalled { .. })).collect();
    assert_eq!(stalled[0].event, Event::Stalled { train: t, edge });
    assert!((stalled[0].time.0 as f64 - at).abs() <= 2.0, "{stalled:?} against {at}");
}

#[test]
fn a_plan_is_cheap() {
    let mut rw = railway();
    let mut rng = Rng::new(3);
    let line = random_line(&mut rw, &mut rng);
    let c = rw.consist(&[(ENGINE, 0.0), (TENDER, 0.0), (GONDOLA, 18.0), (GONDOLA, 18.0)]).unwrap();
    let from = rw.standing_place(TrackPos { edge: line[1], offset: 50.0 }, Dir::Forward, c.length).unwrap();
    let to = Call { to: Destination::Track(TrackPos { edge: line[29], offset: 30.0 }), stand: Span::seconds(0) };
    let begin = std::time::Instant::now();
    for _ in 0..100 {
        rw.plan_run(&c, &from, &[to]).unwrap();
    }
    let each = begin.elapsed().as_secs_f64() * 10.0;
    println!("one plan over 30 edges: {each:.3} ms");
    // Far above what it takes, so that a busy machine does not fail it.
    assert!(each < 50.0, "{each} ms");
}
