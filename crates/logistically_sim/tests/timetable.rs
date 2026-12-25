//! Services that run by the clock: daily and weekly timetables kept, trains that are late
//! and turns that are dropped, freight that is not waited for, and timetables worked out
//! from how often a train is wanted.
mod common;

use common::{agree_rate, build_line_to, new_game, run_days, site_at, terminal_near};
use logistically_core::{GameTime, Span, StockId, TimeOfDay, TrainId, Weekday, Weekdays};
use logistically_sim::{Frequency, Hours, Simulation, Stop, TerminalId, Timetable, TurnState};

const SEVEN: TimeOfDay = TimeOfDay::hm(7, 0);
const HALF_PAST_TWO: TimeOfDay = TimeOfDay::hm(14, 30);

struct Scene {
    sim: Simulation,
    train: TrainId,
    home: TerminalId,
    camp: TerminalId,
}

/// The line to the logging camp, with a terminal at each end, at the next midnight.
fn scene(rate: bool) -> Scene {
    let mut sim = new_game();
    let camp_site = sim.works_sites("logging_camp")[0];
    let camp_at = site_at(&sim, camp_site);
    build_line_to(&mut sim, camp_at);
    let camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let home = terminal_near(&mut sim, home_at);
    if rate {
        agree_rate(&mut sim, camp_site, 0);
    }
    let train = sim.line.works_train.unwrap();
    to_midnight(&mut sim);
    Scene { sim, train, home, camp }
}

/// With a train that calls at home and the camp and has nothing to carry.
fn empty_service() -> Scene {
    let mut s = scene(false);
    s.sim.set_service(s.train, vec![Stop::unload_at(s.home), Stop::unload_at(s.camp)]).unwrap();
    s
}

fn to_midnight(sim: &mut Simulation) {
    let next = sim.calendar().next_at(sim.now(), TimeOfDay::MIDNIGHT);
    sim.advance(next.0 as f64);
}

/// When each booked turn left its first stop.
fn left(sim: &Simulation, train: TrainId) -> Vec<GameTime> {
    let view = sim.service_view(train).unwrap();
    view.turns.iter().filter(|t| t.booked.is_some()).filter_map(|t| t.calls.first()?.left).collect()
}

fn clock(sim: &Simulation, time: GameTime) -> TimeOfDay {
    sim.calendar().time_of_day(time)
}

#[test]
fn a_train_booked_for_seven_does_not_leave_at_six() {
    let Scene { mut sim, train, home, .. } = empty_service();
    sim.set_timetable(train, Timetable::at(&[SEVEN], Weekdays::EVERY_DAY)).unwrap();
    // A second short of seven, in one long run and then a few short ones.
    let seven = sim.now() + Span::hours(7);
    sim.advance(seven.0 as f64 - 1.0);
    assert!(left(&sim, train).is_empty());
    assert_eq!(sim.train_view(train).unwrap().status, "Standing until 07:00");
    assert!(sim.terminal_view(home).unwrap().trains_here.contains(&train));
    sim.advance(seven.0 as f64 + 0.25);
    assert_eq!(left(&sim, train), vec![seven]);
}

#[test]
fn a_daily_timetable_is_kept_to_the_minute() {
    let Scene { mut sim, train, .. } = empty_service();
    // One time that no step of the simulation falls on.
    let odd = TimeOfDay::hm(14, 31);
    sim.set_timetable(train, Timetable::at(&[SEVEN, odd], Weekdays::EVERY_DAY)).unwrap();
    assert!(sim.log().last().unwrap().text.contains("is booked to leave"), "{:?}", sim.log().last());
    let start = sim.now();
    run_days(&mut sim, 6);
    let times = left(&sim, train);
    let due: Vec<GameTime> =
        (0..6).flat_map(|day| [SEVEN, odd].map(|at| start + Span::days(day) + Span(i64::from(at.0)))).collect();
    assert_eq!(times, due);
    let view = sim.service_view(train).unwrap();
    assert!(view.turns.iter().filter(|t| t.booked.is_some()).all(|t| t.state == TurnState::Finished && t.late == Some(Span(0))));
    let kept = view.punctuality.unwrap();
    assert_eq!((kept.booked, kept.on_time, kept.late, kept.dropped), (12, 12, 0, 0));
    assert_eq!(kept.words, "All of the last 12 turns left on time");
    assert_eq!(view.next[0], start + Span::days(6) + Span::hours(7));
    assert_eq!(view.next.len(), sim.rules.departures_shown);
    // Once it knows its road, it is where it is booked to be.
    let last = view.turns.last().unwrap();
    for call in &last.calls[1..] {
        let off = (call.arrived.unwrap() - call.booked_arrival.unwrap()).0.abs();
        assert!(off <= 120, "{} s from its booked time at {}", off, call.name);
    }
}

#[test]
fn a_weekly_timetable_runs_only_on_its_days() {
    let Scene { mut sim, train, .. } = empty_service();
    let days = Weekdays::of(&[Weekday::Monday, Weekday::Thursday]);
    sim.set_timetable(train, Timetable::at(&[TimeOfDay::hm(6, 0)], days)).unwrap();
    run_days(&mut sim, 21);
    let times = left(&sim, train);
    assert_eq!(times.len(), 6, "three weeks of two turns");
    for time in times {
        assert!(days.contains(sim.calendar().weekday(time)));
        assert_eq!(clock(&sim, time), TimeOfDay::hm(6, 0));
    }
}

#[test]
fn a_late_train_leaves_as_soon_as_it_can_and_a_turn_not_begun_is_dropped() {
    let Scene { mut sim, train, .. } = empty_service();
    run_days(&mut sim, 1);
    let turn = sim.turn_time(train).unwrap();
    assert!(turn.measured);
    // The second is due before the first can be back, and the third before the second
    // has begun; the fourth has all night.
    let away = turn.away().0;
    let from = i64::from(SEVEN.0);
    let whole = |seconds: i64| TimeOfDay((seconds / 60 * 60) as u32);
    let second = whole(from + away / 2);
    let third = whole(from + away - 300);
    let fourth = TimeOfDay::hm(22, 0);
    sim.set_timetable(train, Timetable::at(&[SEVEN, second, third, fourth], Weekdays::EVERY_DAY)).unwrap();
    let midnight = sim.now();
    run_days(&mut sim, 1);

    let view = sim.service_view(train).unwrap();
    let turns: Vec<_> = view.turns.iter().filter(|t| t.booked.is_some()).collect();
    let at = |at: TimeOfDay| midnight + Span(i64::from(at.0));
    let of = |time: TimeOfDay| *turns.iter().find(|t| t.booked == Some(at(time))).unwrap();
    assert_eq!(of(SEVEN).late, Some(Span(0)));
    assert_eq!(of(second).state, TurnState::Dropped);
    assert!(of(second).calls.is_empty() && of(second).late.is_none());
    // Late, but gone once it had been back for as long as a call takes.
    let late = of(third);
    let back = of(SEVEN).calls.last().unwrap().arrived.unwrap();
    let stood = (late.calls[0].left.unwrap() - back).0;
    let dwell = sim.rules.stop_dwell as i64;
    assert!((dwell..=dwell + 240).contains(&stood), "it stood {stood} s");
    assert!(late.late.unwrap() > Span(0), "{:?}", late.late);
    assert_eq!(of(fourth).late, Some(Span(0)));

    let dropped: Vec<&str> =
        sim.log().iter().filter(|l| l.text.contains("did not run its")).map(|l| l.text.as_str()).collect();
    assert_eq!(dropped.len(), 1, "{dropped:?}");
    assert!(dropped[0].contains(&second.to_string()) && dropped[0].contains("not back from the turn before"), "{dropped:?}");
    let kept = view.punctuality.unwrap();
    assert_eq!((kept.booked, kept.on_time, kept.late, kept.dropped), (4, 2, 1, 1), "{}", kept.words);
}

#[test]
fn freight_that_does_not_come_does_not_hold_a_timetabled_train() {
    // Nobody has agreed to carry the camp's logs, so none are ever cut.
    let Scene { mut sim, train, home, camp } = scene(false);
    let logs = sim.commodity("logs").unwrap();
    for stops in [
        vec![Stop::load_at(camp, &[logs], true), Stop::unload_at(home)],
        vec![Stop::unload_at(home), Stop::load_at(camp, &[logs], true)],
    ] {
        sim.set_service(train, stops).unwrap();
        sim.set_timetable(train, Timetable::at(&[SEVEN, HALF_PAST_TWO], Weekdays::EVERY_DAY)).unwrap();
        run_days(&mut sim, 3);
        let view = sim.service_view(train).unwrap();
        assert_eq!(view.turns.len(), 6);
        assert!(view.turns.iter().all(|t| t.state == TurnState::Finished && t.late == Some(Span(0))), "{:?}", view.turns);
    }
    // Without the timetable it waits for ever.
    sim.clear_timetable(train).unwrap();
    run_days(&mut sim, 3);
    let view = sim.service_view(train).unwrap();
    assert_eq!(view.runs, "As often as it can");
    assert_eq!(view.turns.len(), 7, "it stands at the camp: {:?}", view.turns.last());
}

#[test]
fn a_timetabled_train_loads_what_comes_until_it_is_due_out() {
    let Scene { mut sim, train, home, camp } = scene(true);
    let logs = sim.commodity("logs").unwrap();
    common::plans::lengthen(&mut sim, train, &["log_car", "log_car", "log_car", "log_car"]);
    sim.set_service(train, vec![Stop::load_at(camp, &[logs], true), Stop::unload_at(home)]).unwrap();
    // The camp has to be built and find its hands first.
    run_days(&mut sim, 60);
    to_midnight(&mut sim);
    sim.set_timetable(train, Timetable::at(&[SEVEN], Weekdays::EVERY_DAY)).unwrap();
    run_days(&mut sim, 10);
    let view = sim.service_view(train).unwrap();
    let booked: Vec<_> = view.turns.iter().filter(|t| t.booked.is_some()).collect();
    assert_eq!(booked.len(), 10);
    // A day's felling is put aboard as it comes, though it does not fill the train.
    for turn in &booked[1..] {
        assert_eq!(turn.late, Some(Span(0)));
        let carried: f64 = turn.carried.iter().filter(|a| a.commodity == logs).map(|a| a.quantity).sum();
        assert!(carried > 10.0, "{:?}", turn.carried);
    }
}

#[test]
fn a_train_is_held_at_a_later_stop_until_its_booked_time_there() {
    let Scene { mut sim, train, .. } = empty_service();
    let table = Timetable::at(&[SEVEN], Weekdays::EVERY_DAY).hold(1, Span::hours(3));
    sim.set_timetable(train, table).unwrap();
    run_days(&mut sim, 2);
    let view = sim.service_view(train).unwrap();
    for turn in view.turns.iter().filter(|t| t.booked.is_some()) {
        assert_eq!(clock(&sim, turn.calls[1].left.unwrap()), TimeOfDay::hm(10, 0));
        assert_eq!(turn.calls[1].booked_departure, turn.calls[1].left);
    }
}

#[test]
fn a_timetable_worked_out_for_a_frequency_is_kept() {
    let Scene { mut sim, train, .. } = empty_service();
    // Before it has run at all, the time a turn takes is a guess; afterwards it is not.
    let guessed = sim.turn_time(train).unwrap();
    assert!(!guessed.measured);
    let hours = sim.rules.running_hours();
    let two = sim.propose_timetable(train, Frequency::Daily(2), Weekdays::EVERY_DAY, hours).unwrap();
    assert_eq!(two.timetable.words(), "06:00 and 13:00, every day");
    run_days(&mut sim, 1);
    let measured = sim.turn_time(train).unwrap();
    assert!(measured.measured);
    let ratio = guessed.away().0 as f64 / measured.away().0 as f64;
    assert!((0.75..1.35).contains(&ratio), "guessed {guessed:?}, measured {measured:?}");

    // The most it says one train can do, one train does.
    let refusal = sim.propose_timetable(train, Frequency::Daily(40), Weekdays::EVERY_DAY, hours).unwrap_err().0;
    let most: u32 = refusal.split("one train can make ").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
    assert!(refusal.contains("trains, and somewhere for them to pass"), "{refusal}");
    assert!(sim.propose_timetable(train, Frequency::Daily(most + 1), Weekdays::EVERY_DAY, hours).is_err());
    let full = sim.propose_timetable(train, Frequency::Daily(most), Weekdays::EVERY_DAY, hours).unwrap();
    assert_eq!(full.timetable.turns_a_week(), most * 7);
    sim.set_timetable(train, full.timetable).unwrap();
    run_days(&mut sim, 5);
    let kept = sim.service_view(train).unwrap().punctuality.unwrap();
    assert_eq!(kept.on_time, kept.booked, "{}", kept.words);

    // And no turn is out when trains should be in.
    for turn in sim.service_view(train).unwrap().turns.iter().filter(|t| t.booked.is_some()) {
        let back = clock(&sim, turn.calls.last().unwrap().arrived.unwrap());
        assert!(back.within(hours.from, hours.length), "back at {back}");
    }
}

#[test]
fn a_frequency_no_train_could_run_is_refused_with_the_reason() {
    let Scene { sim, train, .. } = empty_service();
    let short = Hours::between(TimeOfDay::hm(9, 0), TimeOfDay::hm(9, 20));
    let refusal = sim.propose_timetable(train, Frequency::Daily(1), Weekdays::EVERY_DAY, short).unwrap_err().0;
    assert!(refusal.contains("too long to be out and back between 09:00 and 09:20"), "{refusal}");
    assert!(sim.propose_timetable(train, Frequency::Weekly(0), Weekdays::EVERY_DAY, Hours::ALL).is_err());
    assert!(sim.propose_timetable(train, Frequency::Weekly(1), Weekdays::NONE, Hours::ALL).is_err());
}

#[test]
fn a_timetable_that_makes_no_sense_is_refused() {
    let Scene { mut sim, train, .. } = empty_service();
    assert!(sim.set_timetable(train, Timetable::default()).is_err());
    assert!(sim.set_timetable(train, Timetable::at(&[SEVEN], Weekdays::NONE)).is_err());
    assert!(sim.set_timetable(train, Timetable::at(&[SEVEN, SEVEN], Weekdays::EVERY_DAY)).is_err());
    assert!(sim.set_timetable(TrainId(9), Timetable::at(&[SEVEN], Weekdays::EVERY_DAY)).is_err());
    assert!(sim.clear_timetable(train).is_err());
}

#[test]
fn a_full_yard_does_not_hold_a_timetabled_train_but_it_unloads_if_room_is_made_in_time() {
    let Scene { mut sim, train, home, camp } = scene(true);
    let logs = sim.commodity("logs").unwrap();
    common::plans::lengthen(&mut sim, train, &["log_car", "log_car"]);
    sim.set_service(train, vec![Stop::unload_at(home), Stop::load_at(camp, &[logs], true)]).unwrap();
    sim.set_timetable(train, Timetable::at(&[SEVEN], Weekdays::EVERY_DAY)).unwrap();
    run_days(&mut sim, 60);
    to_midnight(&mut sim);
    let aboard = |sim: &Simulation| -> f64 {
        let vehicles = sim.train_view(train).unwrap().vehicles;
        vehicles.iter().flat_map(|v| &v.load).filter(|a| a.commodity == logs).map(|a| a.quantity).sum()
    };
    let yards: Vec<StockId> =
        (0..sim.stocks.len() as u32).map(StockId).filter(|s| sim.stocks.get(*s).commodity == logs).collect();
    assert_eq!(aboard(&sim), 0.0);

    // While it is out at the camp every yard fills up, home's with them.
    sim.run_for(Span::minutes(7 * 60 + 5));
    for &yard in &yards {
        sim.stocks.put(yard, f64::MAX);
    }
    let midnight = sim.calendar().next_at(sim.now(), TimeOfDay::MIDNIGHT);
    sim.advance(midnight.0 as f64);
    let brought = aboard(&sim);
    assert!(brought > 10.0, "it is home with {brought} of logs it cannot unload");
    sim.run_for(Span::hours(8));
    assert_eq!(left(&sim, train).last(), Some(&(midnight + Span::hours(7))), "and goes at seven all the same");

    // The next night room is made while it stands there.
    sim.run_for(Span::hours(14));
    assert!(aboard(&sim) > 10.0);
    for &yard in &yards {
        sim.stocks.take(yard, f64::MAX);
    }
    sim.run_for(Span::hours(4));
    assert_eq!(aboard(&sim), 0.0);
}
