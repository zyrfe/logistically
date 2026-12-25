//! Track booked by time: trains planned to cross where they can pass, moved clear of each
//! other, and kept to it when they run; the late give way, and those with no timetable keep
//! out of the way of those that have one.
mod common;

use common::*;
use logistically_core::{GameTime, Span, TimeOfDay, TrainId, Weekday, Weekdays};
use logistically_sim::{
    Bought, Frequency, Hours, PathKind, SectionKind, Simulation, Stop, TerminalId, Timetable, TurnState,
};

const SEVEN: TimeOfDay = TimeOfDay::hm(7, 0);

/// The line from home to the camp with a loop part-way along it, and a train standing at
/// each end, neither with a timetable, at midnight.
struct Scene {
    sim: Simulation,
    /// From home and back.
    out: TrainId,
    /// From the camp and back.
    back: TrainId,
    /// The two tracks of the loop.
    roads: Vec<logistically_rail::EdgeId>,
}

fn loop_line() -> Scene {
    let mut sim = new_game();
    let camp_at = site_at(&sim, sim.works_sites("logging_camp")[0]);
    build_line_to(&mut sim, camp_at);
    let pieces = lay_loop(&mut sim);
    finish_track(&mut sim);
    sim.take_up_track();
    let camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let home = terminal_near(&mut sim, home_at);
    let back = sim.line.works_train.unwrap();
    sim.set_service(back, stops(camp, home)).unwrap();
    // Off to the camp, so there is room for another at home.
    sim.set_timetable(back, Timetable::at(&[TimeOfDay::hm(3, 0)], Weekdays::of(&[Weekday::Sunday]))).unwrap();
    sim.run_for(Span::hours(6));
    let Bought::Train(out) = sim.buy_vehicles(&["loco_4_4_0", "tender_4_4_0", "flatcar"]).unwrap() else {
        panic!("a locomotive at the head makes a train");
    };
    sim.set_service(out, stops(home, camp)).unwrap();
    sim.insist_on_timetable(out, Timetable::at(&[TimeOfDay::hm(3, 0)], Weekdays::of(&[Weekday::Saturday]))).unwrap();
    sim.run_for(Span::hours(6));
    sim.clear_timetable(back).unwrap();
    sim.clear_timetable(out).unwrap();
    // Each is given its times before it can go anywhere.
    // Every edge with both ends on the loop.
    let net = sim.line.railway.network();
    let nodes = |e: &logistically_rail::EdgeSpec| [e.from.0, e.to.0];
    let ends: Vec<_> =
        pieces.iter().flat_map(|e| nodes(&net.edge(sim.line.rail_edge(*e).unwrap()).unwrap().spec)).collect();
    let roads = net.edges().filter(|(_, e)| nodes(&e.spec).iter().all(|n| ends.contains(n))).map(|(id, _)| id).collect();
    Scene { sim, out, back, roads }
}

fn stops(first: TerminalId, second: TerminalId) -> Vec<Stop> {
    vec![Stop::unload_at(first), Stop::unload_at(second)]
}

fn to_midnight(sim: &mut Simulation) {
    let next = sim.calendar().next_at(sim.now(), TimeOfDay::MIDNIGHT);
    sim.advance(next.0 as f64);
}

fn every_day(at: TimeOfDay) -> Timetable {
    Timetable::at(&[at], Weekdays::EVERY_DAY)
}

/// Out at seven, and back from the camp not before twenty to eight: there is one platform
/// at each end, so the trains must change ends together.
fn out_and_back() -> Timetable {
    every_day(SEVEN).hold(1, Span::minutes(40))
}

/// How late each booked turn left, and how late it was back.
fn kept_time(sim: &Simulation, train: TrainId, since: GameTime) -> Vec<(i64, i64)> {
    let view = sim.service_view(train).unwrap();
    view.turns
        .iter()
        .filter(|t| t.booked.is_some_and(|b| b >= since) && t.state != TurnState::Running)
        .map(|t| {
            let Some(last) = t.calls.last() else {
                return (i64::MAX, i64::MAX);
            };
            let late = last.arrived.unwrap() - last.booked_arrival.unwrap();
            (t.late.unwrap().0, late.0)
        })
        .collect()
}

#[test]
fn the_line_is_cut_where_trains_can_pass_and_the_parts_have_names() {
    let Scene { sim, .. } = loop_line();
    let sections = sim.sections();
    for s in &sections {
        eprintln!("{:?} {:.0} m  {}", s.kind, s.length, s.name);
    }
    let count = |kind| sections.iter().filter(|s| s.kind == kind).count();
    assert_eq!(count(SectionKind::Platform), 2);
    assert_eq!(count(SectionKind::Road), 2);
    let on_net: f64 = sim.line.railway.network().edges().map(|(_, e)| e.length()).sum();
    let in_all: f64 = sections.iter().map(|s| s.length).sum();
    assert!((on_net - in_all).abs() < 1.0 + sections.len() as f64, "{on_net} m of track, {in_all} m of sections");
    let mut names: Vec<_> = sections.iter().map(|s| s.name.clone()).collect();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), sections.len(), "{names:?}");
}

#[test]
fn two_trains_on_a_single_line_with_one_loop_are_booked_to_cross_at_the_loop_and_do() {
    let Scene { mut sim, out, back, roads } = loop_line();
    sim.set_timetable(out, out_and_back()).unwrap();
    // The other wants to leave the far end at the same time.
    let hours = Hours::between(TimeOfDay::hm(6, 30), TimeOfDay::hm(19, 0));
    let proposal = sim.propose_timetable(back, Frequency::Daily(1), Weekdays::EVERY_DAY, hours).unwrap();
    eprintln!("{} {:?}", proposal.timetable.words(), proposal.words);
    assert!(proposal.conflicts.is_empty(), "{:?}", proposal.conflicts);
    assert!(proposal.words.iter().any(|w| w.contains("crosses Train") && w.contains(" loop at ")), "{:?}", proposal.words);
    sim.set_timetable(back, proposal.timetable).unwrap();
    to_midnight(&mut sim);
    run_days(&mut sim, 1);

    let start = sim.now();
    let mut both_in_loop = 0;
    while sim.now() < start + Span::days(4) {
        sim.run_for(Span::minutes(1));
        let clear = |train| {
            let extent = sim.line.railway.train_extent(train).unwrap();
            extent.pieces.iter().all(|p| roads.contains(&p.de.edge))
        };
        both_in_loop += usize::from(clear(out) && clear(back));
    }
    assert!(both_in_loop >= 4, "they passed in the loop only {both_in_loop} times in 4 days");
    for train in [out, back] {
        let times = kept_time(&sim, train, start);
        eprintln!("train {}: {times:?}", train.0 + 1);
        assert!(times.len() >= 4);
        assert!(times.iter().all(|(left, home)| *left == 0 && home.abs() <= 300), "{times:?}");
    }
    assert!(!sim.log_since(0).iter().any(|l| l.time >= start && l.text.contains("setting back")));
}

#[test]
fn a_proposal_that_would_meet_another_train_head_on_between_loops_is_moved() {
    let Scene { mut sim, out, back, .. } = loop_line();
    sim.set_timetable(out, out_and_back()).unwrap();
    // No long waits on the way: only another time will do.
    sim.rules.crossing_wait_most = 25 * 60;
    let clash = (0..90)
        .map(|m| every_day(TimeOfDay::hm(6 + m / 60, m % 60)))
        .find(|table| {
            let conflicts = sim.timetable_conflicts(back, table).unwrap();
            conflicts.iter().any(|c| c.words.contains("head-on"))
        })
        .expect("some time does not suit");
    let refusal = sim.set_timetable(back, clash.clone()).unwrap_err().0;
    eprintln!("{refusal}");
    assert!(refusal.contains("Train 1") && refusal.contains("Train 2") && refusal.contains("insist"), "{refusal}");
    assert!(sim.service_view(back).unwrap().timetable.is_none());

    let hours = Hours::between(TimeOfDay::hm(6, 30), TimeOfDay::hm(20, 0));
    let proposal = sim.propose_timetable(back, Frequency::Daily(1), Weekdays::EVERY_DAY, hours).unwrap();
    eprintln!("{} {:?}", proposal.timetable.words(), proposal.words);
    assert!(proposal.conflicts.is_empty());
    assert_eq!(proposal.moved.len(), 1);
    assert!(proposal.words[0].contains("is moved to"), "{:?}", proposal.words);
    sim.set_timetable(back, proposal.timetable).unwrap();

    // The player may have it all the same, and is shown what is wrong with it.
    sim.insist_on_timetable(back, clash).unwrap();
    for train in [out, back] {
        assert!(!sim.train_bookings(train).unwrap().conflicts.is_empty());
    }
    let run = sim.graph_run(out).unwrap();
    let graph = sim.train_graph(&run, sim.now(), sim.now() + Span::days(2)).unwrap();
    let c = &graph.conflicts[0];
    assert!(c.from < c.to && c.near < c.far && c.far <= graph.length, "{c:?}");
    sim.clear_timetable(back).unwrap();
    let after = sim.train_graph(&run, sim.now(), sim.now() + Span::days(2)).unwrap();
    assert!(after.conflicts.is_empty());
    assert_ne!(graph, after);
}

#[test]
fn a_late_train_gives_way_and_the_other_is_not_delayed() {
    let Scene { mut sim, out, back, .. } = loop_line();
    sim.set_timetable(out, out_and_back()).unwrap();
    // Well before the other leaves, so that it alone is held.
    let early = TimeOfDay::hm(6, 30);
    sim.set_timetable(back, every_day(early)).unwrap();
    to_midnight(&mut sim);
    run_days(&mut sim, 1);
    let start = sim.now();
    // Held at the camp until its place is well and truly gone, and the other is out.
    sim.advance((start + Span(i64::from(early.0)) + Span::minutes(-1)).0 as f64);
    let dwell = sim.rules.stop_dwell;
    sim.rules.stop_dwell = 1e9;
    sim.run_for(Span(sim.rules.booking_grace) + Span::minutes(3));
    sim.rules.stop_dwell = dwell;
    sim.run_for(Span::minutes(3));
    eprintln!("{}", sim.train_view(back).unwrap().status);
    to_midnight(&mut sim);
    let (on_time, late) = (kept_time(&sim, out, start), kept_time(&sim, back, start));
    eprintln!("on time {on_time:?}, late {late:?}");
    assert_eq!(on_time[0].0, 0);
    assert!(on_time[0].1 <= 300, "the train that was on time is back {} s late", on_time[0].1);
    assert!(late[0].0 > 600, "{late:?}");
    // The next day all is as it was.
    run_days(&mut sim, 1);
    assert_eq!(kept_time(&sim, back, start).last().unwrap().0, 0);
}

#[test]
fn weekly_bookings_fall_only_on_their_days() {
    let Scene { mut sim, out, back, .. } = loop_line();
    let days = Weekdays::of(&[Weekday::Monday, Weekday::Thursday]);
    sim.set_timetable(out, Timetable::at(&[SEVEN], days)).unwrap();
    let run = sim.graph_run(out).unwrap();
    to_midnight(&mut sim);
    let graph = sim.train_graph(&run, sim.now(), sim.now() + Span::days(14)).unwrap();
    let booked: Vec<GameTime> = graph.bookings.iter().map(|b| b.booked).collect();
    assert!(!booked.is_empty());
    for b in graph.bookings.iter().filter(|b| b.kind != SectionKind::Platform) {
        assert!(days.contains(sim.calendar().weekday(b.from)), "{b:?}");
    }
    // The same time on another day is free, but for the platform it stands at between
    // turns; on its own day it is not.
    let sims = |sim: &Simulation, days| {
        let conflicts = sim.timetable_conflicts(back, &Timetable::at(&[SEVEN], days)).unwrap();
        conflicts.into_iter().filter(|c| c.section.contains(" to ")).count()
    };
    sim.rules.crossing_wait_most = 0;
    assert_eq!(sims(&sim, Weekdays::of(&[Weekday::Tuesday])), 0);
    let mondays: usize = sims(&sim, Weekdays::of(&[Weekday::Monday]));
    eprintln!("conflicts on the line on a Monday: {mondays}");
}

#[test]
fn the_rectangles_on_the_graph_lie_where_the_trains_then_ran() {
    let Scene { mut sim, out, back, .. } = loop_line();
    sim.set_timetable(out, out_and_back()).unwrap();
    let hours = Hours::between(TimeOfDay::hm(6, 30), TimeOfDay::hm(19, 0));
    let proposal = sim.propose_timetable(back, Frequency::Daily(1), Weekdays::EVERY_DAY, hours).unwrap();
    sim.set_timetable(back, proposal.timetable).unwrap();
    to_midnight(&mut sim);
    let run = sim.graph_run(out).unwrap();
    let (from, to) = (sim.now(), sim.now() + Span::DAY);
    let before = sim.train_graph(&run, from, to).unwrap();
    run_days(&mut sim, 1);
    let after = sim.train_graph(&run, from, to).unwrap();
    assert!(!before.bookings.is_empty());
    let mut looked = 0;
    for path in after.paths.iter().filter(|p| p.kind == PathKind::Ran) {
        for p in &path.points {
            let left = kept_out(&sim, path.train, from);
            if !left.iter().any(|(a, b)| *a <= p.time && p.time <= *b) {
                continue;
            }
            looked += 1;
            let within = before.bookings.iter().any(|b| {
                b.train == path.train
                    && b.from + Span(-before.margin.0) <= p.time
                    && p.time <= b.to + before.margin
                    && b.near - 60.0 <= p.distance
                    && p.distance <= b.far + 60.0
            });
            let clock = sim.calendar().time_of_day(p.time);
            assert!(within, "Train {} was at {:.0} m at {clock}, which it had not booked", path.train.0 + 1, p.distance);
        }
    }
    assert!(looked > 30, "only {looked} places looked at");
}

/// From leaving to being back, for each turn since a time.
fn kept_out(sim: &Simulation, train: TrainId, since: GameTime) -> Vec<(GameTime, GameTime)> {
    let turns = sim.service_view(train).unwrap().turns;
    turns
        .iter()
        .filter(|t| t.booked.is_some_and(|b| b >= since))
        .filter_map(|t| Some((t.calls.first()?.left?, t.calls.last()?.arrived?)))
        .collect()
}

/// Turns booked since a time, how many left on time, how many were dropped, and the longest
/// any was on the move or held on the way, in seconds.
fn record(sim: &Simulation, train: TrainId, since: GameTime) -> (usize, usize, usize, i64) {
    let view = sim.service_view(train).unwrap();
    let turns: Vec<_> = view.turns.iter().filter(|t| t.booked.is_some_and(|b| b >= since)).collect();
    let on_time = turns.iter().filter(|t| t.late.is_some_and(|l| l.0 <= sim.rules.on_time_within)).count();
    let dropped = turns.iter().filter(|t| t.state == TurnState::Dropped).count();
    let running = turns
        .iter()
        .filter(|t| t.state == TurnState::Finished)
        .filter_map(|t| t.calls.windows(2).map(|c| Some((c[1].arrived? - c[0].left?).0)).sum::<Option<i64>>())
        .max();
    (turns.len(), on_time, dropped, running.unwrap_or(0))
}

/// The two trains of the sensible plan share the one platform at home. The town train
/// waits there for lumber for half a day, and used to keep the log train out all morning.
#[test]
fn a_train_waiting_for_goods_leaves_a_shared_platform_in_time_for_one_that_has_it_booked() {
    let mut sim = new_game();
    let plan = common::plans::sensible_opening(&mut sim);
    let stops = sim.plan_service(&[0, 1].map(TerminalId)).unwrap();
    sim.set_service(plan.log_train, stops).unwrap();
    sim.run_for(Span::days(15));
    for a_day in [1, 2, 3] {
        let hours = sim.rules.running_hours();
        let p = sim.propose_timetable(plan.log_train, Frequency::Daily(a_day), Weekdays::EVERY_DAY, hours).unwrap();
        assert!(p.conflicts.is_empty(), "{:?}", p.conflicts);
        sim.set_timetable(plan.log_train, p.timetable.clone()).unwrap();
        to_midnight(&mut sim);
        run_days(&mut sim, 2);
        let since = sim.now();
        let town = calls(&sim, plan.town_train, since);
        assert_eq!(town, 0);
        run_days(&mut sim, 14);
        let (booked, on_time, dropped, running) = record(&sim, plan.log_train, since);
        let town = calls(&sim, plan.town_train, since);
        eprintln!(
            "{a_day} a day ({}): {on_time} of {booked} on time, {dropped} dropped, longest running {running} s, turn {:?}; town train {town} calls",
            p.timetable.words(),
            sim.turn_time(plan.log_train).unwrap(),
        );
        assert_eq!(booked, 14 * a_day as usize);
        assert_eq!(dropped, 0);
        // It took seven to eleven hours in the days when it was kept waiting outside.
        assert!(running <= 1531 * 11 / 10, "{running} s on the way");
        let late = sim.service_view(plan.log_train).unwrap().punctuality.unwrap().average_late;
        assert!(late.0 <= sim.rules.booking_grace, "{late:?}");
        assert!(town >= 14, "the town train made only {town} calls in 14 days");
    }
}

fn calls(sim: &Simulation, train: TrainId, since: GameTime) -> usize {
    let run = sim.graph_run(train).unwrap();
    let graph = sim.train_graph(&run, since, sim.now() + Span::SECOND).unwrap();
    graph.calls.iter().filter(|c| c.train == train && c.arrived >= since).count()
}

/// A train that shuttles between the camp and home without a pause shares the line, and
/// the loop at home, with one that runs from the market right through to the camp. Under the
/// block signals that once closed off the exchange siding this was the layout in which the
/// through train made 2 calls in 20 days. With a timetable it goes to the minute, and the
/// shuttle fits in round it.
#[test]
fn a_train_that_another_would_starve_of_the_line_runs_to_its_timetable() {
    let mut sim = new_game();
    let floor = logistically_core::Money::dollars(15_000.0);
    let mill = sim.works_sites("sawmill")[0];
    let market_site = sim.site_view(mill).unwrap().needs.iter().find(|n| !n.inbound).unwrap().other_end;
    let camp_at = site_at(&sim, sim.works_sites("logging_camp")[0]);
    let (home_at, market_at) = (sim.land.home, site_at(&sim, market_site));
    let hired = hire_gangs(&mut sim, 4);
    order_line_to(&mut sim, camp_at);
    assert!(survey_line(&mut sim.land, market_at, common::plans::TOWN_LINE_GRADE));
    common::plans::finish_track_on_credit(&mut sim, floor);
    let [camp, home, market] = [camp_at, home_at, market_at].map(|at| terminal_near(&mut sim, at));
    lay_loop_round(&mut sim, home_at, 260.0, 18.0);
    common::plans::finish_track_on_credit(&mut sim, floor);
    pay_off(&mut sim, hired);
    let shuttle = sim.line.works_train.unwrap();
    sim.set_service(shuttle, stops(camp, home)).unwrap();
    let through = common::plans::buy_train(&mut sim, &["loco_4_4_0", "tender_4_4_0", "coach"]);
    sim.set_service(through, stops(market, camp)).unwrap();
    sim.run_for(Span::days(3));
    let since = sim.now();
    run_days(&mut sim, 10);
    eprintln!("neither booked, 10 days: shuttle {} calls, through {}", calls(&sim, shuttle, since), calls(&sim, through, since));

    let hours = sim.rules.running_hours();
    let p = sim.propose_timetable(through, Frequency::Daily(2), Weekdays::EVERY_DAY, hours).unwrap();
    sim.set_timetable(through, p.timetable.clone()).unwrap();
    to_midnight(&mut sim);
    run_days(&mut sim, 1);
    let since = sim.now();
    run_days(&mut sim, 14);
    let (booked, on_time, dropped, running) = record(&sim, through, since);
    let shuttled = calls(&sim, shuttle, since);
    let back = sim.log().iter().filter(|l| l.time >= since && l.text.contains("setting back")).count();
    eprintln!(
        "through train at {}: {on_time} of {booked} on time, {dropped} dropped, longest running {running} s, turn {:?}; shuttle {shuttled} calls; {back} set back",
        p.timetable.words(),
        sim.turn_time(through).unwrap()
    );
    assert_eq!((booked, on_time, dropped), (28, 28, 0));
    assert!(running < sim.turn_time(through).unwrap().running.0 * 5 / 4, "{running} s on the way");
    assert!(shuttled >= 14 * 10, "the shuttle made only {shuttled} calls");
}

/// The sensible opening with a passing loop between home and the camp. The town train runs
/// the whole line, from home to the camp, back through home to the town, and home again;
/// the log train rests at the camp, at whose one platform the town train calls.
fn opening_with_a_loop() -> (Simulation, TrainId, TrainId) {
    let mut sim = new_game();
    let plan = common::plans::sensible_opening(&mut sim);
    let home = sim.land.home;
    let about = home + (site_at(&sim, plan.camp) - home).normalize() * 2000.0;
    let hired = hire_gangs(&mut sim, 2);
    lay_loop_near(&mut sim, about);
    common::plans::finish_track_on_credit(&mut sim, logistically_core::Money::dollars(15_000.0));
    pay_off(&mut sim, hired);
    let service = sim.plan_service(&[0, 1].map(TerminalId)).unwrap();
    sim.set_service(plan.log_train, service).unwrap();
    let service = sim.plan_service(&[1, 0, 1, 2].map(TerminalId)).unwrap();
    sim.set_service(plan.town_train, service).unwrap();
    sim.run_for(Span::days(20));
    let hours = sim.rules.running_hours();
    let p = sim.propose_timetable(plan.log_train, Frequency::Daily(2), Weekdays::EVERY_DAY, hours).unwrap();
    sim.set_timetable(plan.log_train, p.timetable).unwrap();
    (sim, plan.log_train, plan.town_train)
}

#[test]
fn a_departure_that_no_move_would_clear_stays_where_it_was_asked_for_and_the_player_is_told() {
    let (mut sim, log, town) = opening_with_a_loop();
    let hours = sim.rules.running_hours();
    let p = sim.propose_timetable(town, Frequency::Daily(3), Weekdays::EVERY_DAY, hours).unwrap();
    eprintln!("{} {:#?} {:#?}", p.timetable.words(), p.words, p.conflicts);
    assert!(!p.conflicts.is_empty());
    let told: Vec<_> = p.words.iter().filter(|w| w.starts_with("No time within 2 h of")).collect();
    assert!(!told.is_empty());
    // What was moved is not among what is still in the way.
    for (_, to) in &p.moved {
        assert!(!told.iter().any(|w| w.contains(&to.to_string())), "{told:?}");
    }
    assert!(p.words.iter().any(|w| w.starts_with("2 a day would keep clear of other trains:")), "{:?}", p.words);

    // What stands in the way is a train at rest, and that is said, from either side.
    sim.insist_on_timetable(town, p.timetable).unwrap();
    for (train, other) in [(log, town), (town, log)] {
        let view = sim.train_bookings(train).unwrap();
        let rests: Vec<_> = view.conflicts.iter().filter(|c| c.between_turns).collect();
        assert!(!rests.is_empty());
        for c in &view.conflicts {
            assert_eq!((c.train, c.with), (train, other));
            assert!(c.words.starts_with(&format!("Train {} ", train.0 + 1)), "{}", c.words);
        }
        assert!(rests.iter().all(|c| c.words.contains("between turns") && c.words.contains("second terminal")));
    }
    let run = sim.graph_run(town).unwrap();
    let graph = sim.train_graph(&run, sim.now(), sim.now() + Span::days(2)).unwrap();
    assert!(!graph.conflicts.is_empty());
    for c in &graph.conflicts {
        assert!(c.trains[0] < c.trains[1] && c.words.starts_with(&format!("Train {} ", c.trains[0].0 + 1)), "{c:?}");
    }

    // As many turns as were said to be clear are, day after day, waits and all.
    let p = sim.propose_timetable(town, Frequency::Daily(2), Weekdays::EVERY_DAY, hours).unwrap();
    assert!(p.conflicts.is_empty());
    sim.set_timetable(town, p.timetable).unwrap();
    to_midnight(&mut sim);
    run_days(&mut sim, 1);
    let since = sim.now();
    run_days(&mut sim, 8);
    let times = kept_time(&sim, town, since);
    eprintln!("left late, home late: {times:?}");
    assert_eq!(times.len(), 16);
    let waits: i64 = sim.train_bookings(town).unwrap().crossings.iter().map(|c| c.wait.0).sum();
    assert!(waits > 0);
    assert!(times.iter().all(|(left, _)| *left <= sim.rules.on_time_within), "{times:?}");
    // Home within six minutes: loads and weather move the running time by a little.
    assert!(times.iter().all(|(_, home)| *home <= 360), "{times:?}");
    // A little drift in how long the trains take has not made a conflict of it.
    let graph = sim.train_graph(&run, since, sim.now()).unwrap();
    assert!(graph.conflicts.is_empty(), "{:?}", graph.conflicts);
}

#[test]
fn a_proposal_moves_and_waits_the_fewest_minutes_in_all() {
    let Scene { mut sim, out, back, .. } = loop_line();
    sim.set_timetable(out, out_and_back()).unwrap();
    let hours = Hours::between(TimeOfDay::hm(6, 30), TimeOfDay::hm(20, 0));
    let wanted = 6 * 60 + 30;
    let waited = |sim: &Simulation| {
        sim.train_bookings(back).unwrap().crossings.iter().map(|c| c.wait.0).sum::<i64>() / 60
    };
    for longest in [60, 25] {
        sim.rules.crossing_wait_most = longest * 60;
        let p = sim.propose_timetable(back, Frequency::Daily(1), Weekdays::EVERY_DAY, hours).unwrap();
        assert!(p.conflicts.is_empty());
        let at = i64::from(p.timetable.departures[0].at.0) / 60;
        sim.set_timetable(back, p.timetable).unwrap();
        let cost = (at - wanted).abs() + waited(&sim);
        let mut clear = 0;
        for minute in wanted..=wanted + 120 {
            let time = TimeOfDay::hm(minute as u32 / 60, minute as u32 % 60);
            if sim.set_timetable(back, every_day(time)).is_ok() {
                clear += 1;
                let this = minute - wanted + waited(&sim);
                assert!(cost <= this, "{time} costs {this} minutes, but the proposal {cost}");
            }
        }
        eprintln!("waits up to {longest} min: proposed {at} min after midnight at {cost}, {clear} times clear");
        assert!(clear > 1);
        sim.clear_timetable(back).unwrap();
    }
}

#[test]
fn the_past_is_shown_as_it_was_booked_then() {
    let Scene { mut sim, out, back, .. } = loop_line();
    sim.set_timetable(out, out_and_back()).unwrap();
    to_midnight(&mut sim);
    run_days(&mut sim, 1);
    let start = sim.now();
    let run = sim.graph_run(out).unwrap();
    run_days(&mut sim, 2);
    sim.run_for(Span::hours(12));
    let insisted = sim.now();
    let alone = sim.train_graph(&run, start, insisted).unwrap();
    assert!(!alone.bookings.is_empty() && alone.bookings.iter().all(|b| b.train == out));

    sim.insist_on_timetable(back, every_day(SEVEN)).unwrap();
    let after = sim.train_graph(&run, start, insisted).unwrap();
    assert_eq!(after.bookings, alone.bookings);
    assert!(after.conflicts.is_empty(), "{:?}", after.conflicts);
    let to_come = sim.train_graph(&run, insisted, insisted + Span::days(3)).unwrap();
    let first = sim.calendar().next_at(insisted, SEVEN);
    assert!(!to_come.conflicts.is_empty());
    assert!(to_come.conflicts.iter().all(|c| c.from >= first), "before the first turn: {:?}", to_come.conflicts[0]);

    // Taken away again, it was still in the way while it lasted, and never since.
    run_days(&mut sim, 1);
    sim.run_for(Span::hours(2));
    let cleared = sim.now();
    sim.clear_timetable(back).unwrap();
    run_days(&mut sim, 1);
    let whole = sim.train_graph(&run, start, sim.now() + Span::days(3)).unwrap();
    assert!(!whole.conflicts.is_empty());
    assert!(whole.conflicts.iter().all(|c| c.from >= first && c.to <= cleared), "{:?}", whole.conflicts);
}

#[test]
fn every_view_gives_the_trains_own_times_and_the_margin_once() {
    let Scene { mut sim, out, back, .. } = loop_line();
    sim.set_timetable(out, out_and_back()).unwrap();
    sim.insist_on_timetable(back, every_day(SEVEN)).unwrap();
    let (ours, theirs) = (sim.train_bookings(out).unwrap(), sim.train_bookings(back).unwrap());
    let run = sim.graph_run(out).unwrap();
    let day = sim.calendar().next_at(sim.now(), TimeOfDay::MIDNIGHT) + Span::DAY;
    let graph = sim.train_graph(&run, day, day + Span::DAY).unwrap();
    assert_eq!([ours.margin, theirs.margin, graph.margin], [Span(sim.rules.booking_margin); 3]);
    let clock = |t| sim.calendar().time_of_day(t);
    for b in graph.bookings.iter().filter(|b| b.from > day && b.to < day + Span::DAY) {
        let list = if b.train == out { &ours } else { &theirs };
        let same = |x: &&logistically_sim::BookingView| x.section == b.section && (x.from, x.to) == (clock(b.from), clock(b.to));
        assert!(list.bookings.iter().any(|x| same(&x)), "{b:?}");
    }
    assert!(!ours.conflicts.is_empty());
    for c in &ours.conflicts {
        let ends = |view: &logistically_sim::TrainBookingsView, at: TimeOfDay| {
            view.bookings.iter().any(|b| b.section == c.section && (b.from == at || b.to == at))
        };
        for at in [c.from, c.to] {
            assert!(ends(&ours, at) || ends(&theirs, at), "{at} is nobody's time: {c:?}");
        }
        assert!(c.words.contains(&c.from.to_string()) && c.words.contains(&c.to.to_string()), "{c:?}");
    }
}

#[test]
fn a_second_terminal_on_a_track_beside_the_first_keeps_a_train_at_rest_out_of_the_way() {
    let Scene { mut sim, out, back, roads } = loop_line();
    let middles: Vec<_> = roads
        .iter()
        .map(|&road| {
            let half = sim.line.railway.network().edge(road).unwrap().length() / 2.0;
            (half, sim.line.point(&sim.land, road, half).unwrap())
        })
        .collect();
    // A long edge of each of the two tracks.
    let long = middles.iter().map(|m| m.0).fold(0.0, f64::max);
    let mut sites: Vec<_> = middles.iter().filter(|m| m.0 > long / 3.0).map(|m| m.1).collect();
    sites.dedup_by(|a, b| a.distance(*b) < 4.0);
    let [first, .., second] = sites[..] else { panic!("{middles:?}") };
    let (first, second) = (terminal_near(&mut sim, first), terminal_near(&mut sim, second));
    let home = terminal_near_home(&sim);
    sim.set_service(back, stops(first, home)).unwrap();
    sim.set_timetable(back, every_day(SEVEN)).unwrap();
    let noon = every_day(TimeOfDay::hm(12, 0));
    let home_platform = format!("the platform at {}", sim.terminal_view(home).unwrap().name);
    // At home the other rests, and there is still but the one platform.
    let resting = |sim: &Simulation| {
        let all = sim.timetable_conflicts(out, &noon).unwrap();
        all.into_iter().filter(|c| c.between_turns && c.section != home_platform).collect::<Vec<_>>()
    };
    sim.set_service(out, stops(home, first)).unwrap();
    let before = resting(&sim);
    sim.set_service(out, stops(home, second)).unwrap();
    let after = resting(&sim);
    eprintln!("{before:#?}\n{after:#?}");
    assert!(!before.is_empty());
    assert!(after.is_empty());
}

fn terminal_near_home(sim: &Simulation) -> TerminalId {
    let run = sim.graph_run(sim.line.works_train.unwrap()).unwrap();
    let at = |t: &TerminalId| sim.terminal_view(*t).unwrap();
    run.into_iter().min_by(|a, b| at(a).at.distance(sim.land.home).total_cmp(&at(b).at.distance(sim.land.home))).unwrap()
}

#[test]
fn a_train_that_has_a_timetable_is_still_told_how_many_turns_would_fit() {
    let (mut sim, _log, town) = opening_with_a_loop();
    let hours = sim.rules.running_hours();
    let two = sim.propose_timetable(town, Frequency::Daily(2), Weekdays::EVERY_DAY, hours).unwrap();
    assert!(two.conflicts.is_empty(), "{:#?}", two.conflicts);
    sim.set_timetable(town, two.timetable).unwrap();
    sim.run_for(Span::days(8));
    let p = sim.propose_timetable(town, Frequency::Daily(3), Weekdays::EVERY_DAY, hours).unwrap();
    eprintln!("{} {:#?}", p.timetable.words(), p.words);
    assert!(!p.conflicts.is_empty());
    assert!(p.words.iter().any(|w| w.contains("a day would keep clear of other trains:")), "{:#?}", p.words);
    // The 06:00 it runs every day has nothing the matter with it.
    assert!(!p.words.iter().any(|w| w.starts_with("No time") && w.contains("06:00")), "{:#?}", p.words);
}

/// The opening with both trains at 2 a day, clear of each other, run for some days.
fn both_at_two_a_day(days: i64) -> (Simulation, TrainId, TrainId) {
    let (mut sim, log, town) = opening_with_a_loop();
    let hours = sim.rules.running_hours();
    let p = sim.propose_timetable(town, Frequency::Daily(2), Weekdays::EVERY_DAY, hours).unwrap();
    assert!(p.conflicts.is_empty());
    sim.set_timetable(town, p.timetable).unwrap();
    sim.run_for(Span::days(days));
    (sim, log, town)
}

#[test]
fn a_train_running_clear_is_proposed_the_times_it_has_however_long_it_has_run() {
    let (mut sim, log, town) = both_at_two_a_day(8);
    let hours = sim.rules.running_hours();
    for days in [0, 22] {
        sim.run_for(Span::days(days));
        for train in [log, town] {
            let table = sim.service_view(train).unwrap().timetable.unwrap();
            let p = sim.propose_timetable(train, Frequency::Daily(2), Weekdays::EVERY_DAY, hours).unwrap();
            assert_eq!(p.timetable, table);
            assert!(p.conflicts.is_empty() && p.moved.is_empty(), "{:?}", p.words);
            let own = sim.timetable_conflicts(train, &table).unwrap();
            assert!(own.is_empty(), "{own:?}");
        }
    }
    // And they may be set again, first to last or last to first, and still run clear.
    for train in [log, town, log] {
        let table = sim.service_view(train).unwrap().timetable.unwrap();
        sim.set_timetable(train, table.clone()).unwrap();
        assert!(sim.timetable_conflicts(train, &table).unwrap().is_empty());
        for t in [log, town] {
            assert!(sim.train_bookings(t).unwrap().conflicts.is_empty());
        }
    }
    to_midnight(&mut sim);
    let since = sim.now();
    run_days(&mut sim, 5);
    let times = kept_time(&sim, town, since);
    assert!(times.iter().all(|(left, home)| *left == 0 && *home <= sim.rules.booking_grace), "{times:?}");
}

#[test]
fn trains_that_keep_time_keep_their_bookings_and_their_waits_do_not_grow() {
    let (mut sim, log, town) = both_at_two_a_day(8);
    let waits = |sim: &Simulation| -> Vec<i64> {
        sim.train_bookings(town).unwrap().crossings.iter().map(|c| c.wait.0 / 60).collect()
    };
    let hours = sim.rules.running_hours();
    let proposed = |sim: &Simulation| {
        let p = sim.propose_timetable(town, Frequency::Daily(2), Weekdays::EVERY_DAY, hours).unwrap();
        p.words
    };
    let booked = |sim: &Simulation| [log, town].map(|t| sim.train_bookings(t).unwrap());
    let mut last = waits(&sim);
    eprintln!("after 8 days {last:?}");
    for week in 1..=5 {
        let (words, all) = (proposed(&sim), booked(&sim));
        let since = sim.now();
        sim.run_for(Span::days(7));
        let now = waits(&sim);
        eprintln!("{week} weeks on {now:?}, late home {:?}", kept_time(&sim, town, since).iter().map(|t| t.1).max());
        assert_eq!(now.len(), last.len());
        assert!(now.iter().zip(&last).all(|(now, last)| *now <= last + 2), "{last:?} became {now:?}");
        last = now;
        // The town train's own stop at the camp gets longer in the first of these weeks. After
        // that nothing changes, and nothing is drawn up again.
        if week > 1 {
            assert_eq!(proposed(&sim), words);
            assert_eq!(booked(&sim), all, "drawn up again though both keep time");
        }
    }
}
