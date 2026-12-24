//! Trains meeting on single track with passing loops.
mod common;
use common::*;
use logistically_core::{GameTime, Span, TrainId};
use logistically_rail::*;

fn west_head(rw: &Railway, line: &Line) -> TrackPos {
    let _ = rw;
    TrackPos { edge: line.sections[0][0], offset: 300.0 }
}

fn east_head(rw: &Railway, line: &Line) -> TrackPos {
    let e = *line.sections.last().unwrap().first().unwrap();
    TrackPos { edge: e, offset: rw.network().edge(e).unwrap().length() - 300.0 }
}

/// Runs until every train has arrived at its one destination, or the time runs out.
/// Checks for overlap every minute.
fn run_until_all_arrive(rw: &mut Railway, trains: &[TrainId], hours: i64) -> Vec<Timed> {
    let mut events = Vec::new();
    let mut t = rw.now();
    let end = t + Span::hours(hours);
    while t < end {
        t += Span::minutes(1);
        rw.advance(t);
        assert_no_overlap(rw);
        events.extend(rw.drain_events());
        if trains.iter().all(|&tr| !arrivals(&events, tr).is_empty()) {
            break;
        }
    }
    events
}

fn single_meet(kind: SignalKind) {
    let mut rw = railway();
    let line = line(
        &mut rw,
        &[Section::Single(1000.0), Section::Single(3000.0), Section::Loop(1000.0, 1010.0), Section::Single(3000.0), Section::Single(1000.0)],
        kind,
    );
    let p = west_head(&rw, &line);
    let e = train_at(&mut rw, p, Dir::Forward, 5);
    let p = east_head(&rw, &line);
    let w = train_at(&mut rw, p, Dir::Backward, 5);
    rw.set_orders(e, vec![Order::GoTo(Destination::Location(line.east))], false).unwrap();
    rw.set_orders(w, vec![Order::GoTo(Destination::Location(line.west))], false).unwrap();
    let events = run_until_all_arrive(&mut rw, &[e, w], 4);
    assert_eq!(arrivals(&events, e), vec![Destination::Location(line.east)], "{events:?}");
    assert_eq!(arrivals(&events, w), vec![Destination::Location(line.west)], "{events:?}");
    assert_eq!(rw.stopped_at(e), Some(line.east));
}

#[test]
fn two_trains_meet_at_one_loop_with_path_signals() {
    single_meet(SignalKind::Path);
}

#[test]
fn two_trains_meet_at_one_loop_with_block_signals() {
    single_meet(SignalKind::Block);
}

#[test]
fn three_trains_pass_through_two_loops() {
    for kind in [SignalKind::Path, SignalKind::Block] {
        let mut rw = railway();
        let line = line(
            &mut rw,
            &[
                Section::Single(1000.0),
                Section::Single(2000.0),
                Section::Loop(800.0, 800.0),
                Section::Single(2000.0),
                Section::Loop(800.0, 800.0),
                Section::Single(2000.0),
                Section::Single(1000.0),
            ],
            kind,
        );
        let p = west_head(&rw, &line);
    let e1 = train_at(&mut rw, p, Dir::Forward, 4);
        let loop0 = line.sections[2][0];
        let e2 = train_at(&mut rw, TrackPos { edge: loop0, offset: 700.0 }, Dir::Forward, 4);
        let p = east_head(&rw, &line);
    let w = train_at(&mut rw, p, Dir::Backward, 4);
        // The second eastbound train stops in the far loop: two trains cannot both
        // stand at the end of a terminal stub.
        let far_loop = line.loop_tracks.iter().find(|l| l.0 == 4 && l.1 == 1).unwrap().2;
        for (t, to) in [(e1, line.east), (e2, far_loop), (w, line.west)] {
            rw.set_orders(t, vec![Order::GoTo(Destination::Location(to))], false).unwrap();
        }
        let events = run_until_all_arrive(&mut rw, &[e1, e2, w], 6);
        for t in [e1, e2, w] {
            assert_eq!(arrivals(&events, t).len(), 1, "{kind:?} {t:?} never arrived: {events:?}");
        }
    }
}

#[test]
fn a_train_too_long_for_the_loop_runs_through_while_a_short_one_waits_in_it() {
    let mut rw = railway();
    let line = line(
        &mut rw,
        &[Section::Single(1000.0), Section::Single(2000.0), Section::Loop(120.0, 120.0), Section::Single(2000.0), Section::Single(1000.0)],
        SignalKind::Path,
    );
    let p = west_head(&rw, &line);
    let long = train_at(&mut rw, p, Dir::Forward, 10);
    let p = east_head(&rw, &line);
    let short = train_at(&mut rw, p, Dir::Backward, 2);
    rw.set_orders(long, vec![Order::GoTo(Destination::Location(line.east))], false).unwrap();
    rw.set_orders(short, vec![Order::GoTo(Destination::Location(line.west))], false).unwrap();
    let events = run_until_all_arrive(&mut rw, &[long, short], 4);
    assert_eq!(arrivals(&events, long).len(), 1, "{events:?}");
    assert_eq!(arrivals(&events, short).len(), 1, "{events:?}");
}

#[test]
fn a_meet_uses_the_free_loop_tracks_when_one_holds_parked_wagons() {
    let mut rw = railway();
    let line = line(
        &mut rw,
        &[Section::Single(1000.0), Section::Single(2000.0), Section::Loop3(1000.0, 1100.0, 1200.0), Section::Single(2000.0), Section::Single(1000.0)],
        SignalKind::Path,
    );
    let short = line.sections[2][0];
    rw.deliver(&[WAGON, WAGON, WAGON], TrackPos { edge: short, offset: 500.0 }, Dir::Forward).unwrap();
    let p = west_head(&rw, &line);
    let e = train_at(&mut rw, p, Dir::Forward, 5);
    let p = east_head(&rw, &line);
    let w = train_at(&mut rw, p, Dir::Backward, 5);
    rw.set_orders(e, vec![Order::GoTo(Destination::Location(line.east))], false).unwrap();
    rw.set_orders(w, vec![Order::GoTo(Destination::Location(line.west))], false).unwrap();
    let events = run_until_all_arrive(&mut rw, &[e, w], 4);
    assert_eq!(arrivals(&events, e).len(), 1, "{events:?}");
    assert_eq!(arrivals(&events, w).len(), 1, "{events:?}");
}

#[test]
fn shuttles_on_single_track_keep_meeting_for_a_day() {
    let mut rw = railway();
    let line = line(
        &mut rw,
        &[Section::Single(1000.0), Section::Single(3000.0), Section::Loop(900.0, 900.0), Section::Single(3000.0), Section::Single(1000.0)],
        SignalKind::Path,
    );
    let p = west_head(&rw, &line);
    let e = train_at(&mut rw, p, Dir::Forward, 5);
    let p = east_head(&rw, &line);
    let w = train_at(&mut rw, p, Dir::Backward, 5);
    let shuttle = |a, b| {
        vec![
            Order::GoTo(Destination::Location(a)),
            Order::Wait(Span::minutes(5)),
            Order::GoTo(Destination::Location(b)),
            Order::Wait(Span::minutes(5)),
        ]
    };
    rw.set_orders(e, shuttle(line.east, line.west), true).unwrap();
    rw.set_orders(w, shuttle(line.west, line.east), true).unwrap();
    let mut events = Vec::new();
    for m in 1..=24 * 60 {
        rw.advance(GameTime(m * 60));
        assert_no_overlap(&rw);
        events.extend(rw.drain_events());
    }
    // About 9 km each way at up to 25 m/s, plus waits: a dozen or more trips a day.
    assert!(arrivals(&events, e).len() >= 12, "{}", arrivals(&events, e).len());
    assert!(arrivals(&events, w).len() >= 12, "{}", arrivals(&events, w).len());
}
