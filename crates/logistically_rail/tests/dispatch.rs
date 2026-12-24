//! Single track worked with nothing but the signals the railway places itself at
//! junctions, and its dispatcher choosing who waits where.
mod common;
use common::*;
use logistically_core::{GameTime, Span, TrainId};
use logistically_rail::*;

/// What a run of shuttles came to.
struct Shuttled {
    trips: Vec<usize>,
    events: Vec<Timed>,
}

/// `n` trains shuttling between the two ends of a line for `days`, with a few minutes'
/// wait at each end. Trains start at the west end, the east end and in the loops,
/// alternately bound each way. Checks safety every minute.
fn shuttle(sections: &[Section], wagons: &[usize], days: i64) -> (Railway, Line, Vec<TrainId>, Shuttled) {
    let mut rw = railway();
    let line = auto_line(&mut rw, sections);
    let trains = start(&mut rw, &line, wagons);
    let s = run(&mut rw, &trains, days);
    (rw, line, trains, s)
}

/// Puts the trains on the line and gives them their orders.
fn start(rw: &mut Railway, line: &Line, wagons: &[usize]) -> Vec<TrainId> {
    let mut spots: Vec<(TrackPos, Dir)> = vec![(TrackPos { edge: line.sections[0][0], offset: 450.0 }, Dir::Forward)];
    let last = *line.sections.last().unwrap().first().unwrap();
    let last_len = rw.network().edge(last).unwrap().length();
    spots.push((TrackPos { edge: last, offset: last_len - 450.0 }, Dir::Backward));
    for (s, t, _) in &line.loop_tracks {
        let e = line.sections[*s][*t];
        let len = rw.network().edge(e).unwrap().length();
        let dir = if t % 2 == 0 { Dir::Forward } else { Dir::Backward };
        let offset = if dir == Dir::Forward { len - 30.0 } else { 30.0 };
        spots.push((TrackPos { edge: e, offset }, dir));
    }
    let mut trains = Vec::new();
    for (i, &w) in wagons.iter().enumerate() {
        let (pos, dir) = spots[i];
        let t = train_at(rw, pos, dir, w);
        let (a, b) = if dir == Dir::Forward { (line.east, line.west) } else { (line.west, line.east) };
        let orders = vec![
            Order::GoTo(Destination::Location(a)),
            Order::Wait(Span::minutes(5)),
            Order::GoTo(Destination::Location(b)),
            Order::Wait(Span::minutes(5)),
        ];
        rw.set_orders(t, orders, true).unwrap();
        trains.push(t);
    }
    trains
}

/// Runs on for `days` from where the railway's clock stands, checking safety every
/// minute.
fn run(rw: &mut Railway, trains: &[TrainId], days: i64) -> Shuttled {
    let mut events = Vec::new();
    let from = rw.now().0 / 60;
    for m in 1..=days * 24 * 60 {
        rw.advance(GameTime((from + m) * 60));
        assert_no_overlap(rw);
        events.extend(rw.drain_events());
    }
    let trips = trains.iter().map(|&t| arrivals(&events, t).len()).collect();
    Shuttled { trips, events }
}

fn report(rw: &Railway, trains: &[TrainId], s: &Shuttled) -> String {
    let mut out = format!("trips {:?}\n", s.trips);
    for &t in trains {
        out += &format!("{t:?} {:?} {}\n", rw.train_status(t), rw.describe_train(t));
    }
    for e in s.events.iter().rev().take(16).rev() {
        out += &format!("{e:?}\n");
    }
    out
}

fn two_loops() -> Vec<Section> {
    vec![
        Section::Single(1000.0),
        Section::Single(3000.0),
        Section::Loop(800.0, 820.0),
        Section::Single(4000.0),
        Section::Loop(800.0, 820.0),
        Section::Single(3000.0),
        Section::Single(1000.0),
    ]
}

#[test]
fn two_trains_pass_at_a_loop_every_time_for_a_week() {
    let sections = [Section::Single(1000.0), Section::Single(3000.0), Section::Loop(900.0, 900.0), Section::Single(3000.0), Section::Single(1000.0)];
    let (rw, _, trains, s) = shuttle(&sections, &[5, 5], 7);
    // About 9 km each way at up to 25 m/s, with five minutes at each end: some 60 trips a
    // week if each waits for the other at the loop now and then.
    assert!(s.trips.iter().all(|&n| n >= 50), "{}", report(&rw, &trains, &s));
}

#[test]
fn three_trains_shuttle_over_two_loops_for_a_week() {
    let (rw, _, trains, s) = shuttle(&two_loops(), &[4, 4, 4], 7);
    assert!(s.trips.iter().all(|&n| n >= 30), "{}", report(&rw, &trains, &s));
}

#[test]
fn five_trains_shuttle_over_four_loops_for_a_week() {
    let four = vec![
        Section::Single(1000.0),
        Section::Single(3000.0),
        Section::Loop(800.0, 820.0),
        Section::Single(3000.0),
        Section::Loop(800.0, 820.0),
        Section::Single(3000.0),
        Section::Loop(800.0, 820.0),
        Section::Single(3000.0),
        Section::Loop(800.0, 820.0),
        Section::Single(3000.0),
        Section::Single(1000.0),
    ];
    let (rw, _, trains, s) = shuttle(&four, &[4, 4, 4, 4, 4], 7);
    assert!(s.trips.iter().all(|&n| n >= 100), "{}", report(&rw, &trains, &s));
    // Nobody is starved: the slowest makes most of the trips the quickest does.
    let (lo, hi) = (*s.trips.iter().min().unwrap(), *s.trips.iter().max().unwrap());
    assert!(lo * 10 >= hi * 8, "{}", report(&rw, &trains, &s));
    assert!(!s.events.iter().any(|e| matches!(e.event, Event::Gridlock { .. })), "{}", report(&rw, &trains, &s));
}

#[test]
fn two_trains_meeting_on_a_line_with_no_loop_are_reported_with_the_stretch() {
    let sections = [Section::Single(1000.0), Section::Single(3000.0), Section::Single(1000.0)];
    let (rw, line, trains, s) = shuttle(&sections, &[4, 4], 1);
    let reports: Vec<_> = s
        .events
        .iter()
        .filter_map(|e| match &e.event {
            Event::Gridlock { trains, stretch } => Some((trains.clone(), stretch.clone())),
            _ => None,
        })
        .collect();
    assert!(!reports.is_empty(), "{}", report(&rw, &trains, &s));
    // Reported once, not every few minutes for the rest of the day.
    assert_eq!(reports.len(), 1, "{reports:?}");
    let (mut named, stretch) = reports[0].clone();
    named.sort();
    let mut want = trains.clone();
    want.sort();
    assert_eq!(named, want);
    assert!(stretch.contains(&line.sections[1][0]), "{stretch:?}");
    // Neither moved onto the other's track.
    assert_eq!(s.trips, vec![0, 0]);
}

#[test]
fn a_train_too_long_for_the_loop_runs_through_while_a_short_one_waits_in_it() {
    let sections = [
        Section::Single(1000.0),
        Section::Single(3000.0),
        Section::Loop(250.0, 260.0),
        Section::Single(3000.0),
        Section::Single(1000.0),
    ];
    let mut rw = railway();
    let line = auto_line(&mut rw, &sections);
    // 20 + 20 * 15 = 320 m, longer than either loop track.
    let trains = start(&mut rw, &line, &[20, 3]);
    let s = run(&mut rw, &trains, 3);
    assert!(s.trips.iter().all(|&n| n >= 20), "{}", report(&rw, &trains, &s));
}

#[test]
fn junction_signals_are_listed_with_where_they_stand_and_what_they_show() {
    let sections = [Section::Single(1000.0), Section::Loop(800.0, 820.0), Section::Single(1000.0)];
    let mut rw = railway();
    let line = auto_line(&mut rw, &sections);
    let signals = rw.signal_states();
    // One facing each switch on each loop track; none on the single line.
    assert_eq!(signals.len(), 4, "{signals:?}");
    for s in &signals {
        assert!(s.automatic && s.kind == SignalKind::Path, "{s:?}");
        assert!(line.sections[1].contains(&s.edge), "{s:?}");
        let len = rw.network().edge(s.edge).unwrap().length();
        let want = if s.facing == Dir::Forward { len - rw.rules().junction_signal_inset } else { rw.rules().junction_signal_inset };
        assert!((s.offset - want).abs() < 1e-9, "{s:?}");
        assert_eq!(s.aspect, Aspect::Danger, "{s:?}");
    }
    // Asked again with nothing changed, it places nothing more.
    assert_eq!(rw.signal_junctions(), 0);
    // A train sent east clears the signals on the loop track it is given, and only those.
    let t = train_at(&mut rw, TrackPos { edge: line.sections[0][0], offset: 450.0 }, Dir::Forward, 4);
    rw.set_orders(t, vec![Order::GoTo(Destination::Location(line.east))], false).unwrap();
    rw.advance(GameTime(60));
    let clear: Vec<_> = rw.signal_states().into_iter().filter(|s| s.aspect == Aspect::Clear).collect();
    assert_eq!(clear.len(), 1, "{clear:?}");
    assert_eq!(clear[0].facing, Dir::Forward);
}

#[test]
fn junction_signals_survive_splits_and_are_not_doubled() {
    let sections = [Section::Single(1000.0), Section::Loop(800.0, 820.0), Section::Single(3000.0), Section::Single(1000.0)];
    let mut rw = railway();
    let line = auto_line(&mut rw, &sections);
    let before = rw.signal_states().len();
    let inset = rw.rules().junction_signal_inset;
    // Between a signal and its switch, in the middle of a loop track, and on the single
    // line close to the switch.
    let (track, other) = (line.sections[1][0], line.sections[1][1]);
    rw.split_edge(track, 800.0 - inset / 3.0).unwrap();
    rw.split_edge(other, 410.0).unwrap();
    rw.split_edge(line.sections[0][0], 995.0).unwrap();
    assert_eq!(rw.signal_junctions(), 0, "{:?}", rw.signal_states());
    assert_eq!(rw.signal_states().len(), before);
    let trains = start(&mut rw, &line, &[4, 4]);
    let s = run(&mut rw, &trains, 1);
    assert!(s.trips.iter().all(|&n| n >= 6), "{}", report(&rw, &trains, &s));
}

#[test]
fn a_loop_opened_piece_by_piece_is_signalled_as_it_joins_up() {
    // West terminal, single line to a node where the loop starts, the main track of the
    // loop, then single line to the east terminal. The second loop track is laid in two
    // pieces afterwards.
    let mut rw = railway();
    let n: Vec<NodeId> = (0..6).map(|_| rw.add_node()).collect();
    let lengths = [1000.0, 3000.0, 800.0, 3000.0, 1000.0];
    let main: Vec<EdgeId> = lengths
        .iter()
        .enumerate()
        .map(|(i, &len)| rw.add_edge(spec((n[i], Side::B), (n[i + 1], Side::A), len)).unwrap())
        .collect();
    assert_eq!(rw.signal_junctions(), 0);
    // First piece: a siding off the west end of the loop.
    let mid = rw.add_node();
    let piece = rw.add_edge(spec((n[2], Side::B), (mid, Side::A), 400.0)).unwrap();
    assert_eq!(rw.signal_junctions(), 2, "{:?}", rw.signal_states());
    // Second piece: the loop joins up at its east end.
    rw.add_edge(spec((mid, Side::B), (n[3], Side::A), 420.0)).unwrap();
    assert_eq!(rw.signal_junctions(), 2, "{:?}", rw.signal_states());
    assert_eq!(rw.signal_states().len(), 4);
    assert!(rw.signal_states().iter().any(|s| s.edge == piece && s.facing == Dir::Backward));
    let west = rw.add_location(Location { name: "west".into(), stretches: vec![(main[0], 20.0, 400.0)] }).unwrap();
    let east = rw.add_location(Location { name: "east".into(), stretches: vec![(main[4], 600.0, 980.0)] }).unwrap();
    let a = train_at(&mut rw, TrackPos { edge: main[0], offset: 450.0 }, Dir::Forward, 4);
    let b = train_at(&mut rw, TrackPos { edge: main[4], offset: 550.0 }, Dir::Backward, 4);
    for (t, x, y) in [(a, east, west), (b, west, east)] {
        let orders = vec![Order::GoTo(Destination::Location(x)), Order::GoTo(Destination::Location(y))];
        rw.set_orders(t, orders, true).unwrap();
    }
    let s = run(&mut rw, &[a, b], 1);
    assert!(s.trips.iter().all(|&n| n >= 15), "{}", report(&rw, &[a, b], &s));
}
