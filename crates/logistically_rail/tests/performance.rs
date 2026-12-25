//! What an 1870 train does, as a performance sheet, against what is on record. The figures
//! come out of the real movement, not the formulas. Print the sheet with
//! `cargo test -p logistically_rail --test performance -- --nocapture`.
//!
//! The named train is the 4-4-0 with ten gondolas of 8 t loaded with 18 t: 310 t.
mod common;
use common::period::*;
use logistically_core::GameTime;
use logistically_rail::*;

/// How a train got away from a stand and how fast it ran in the end.
#[derive(Debug)]
struct Running {
    /// The steady speed it came to, m/s.
    balance: f64,
    /// Seconds and metres to reach 95% of it.
    time: f64,
    distance: f64,
}

/// Starts a train on an unbroken grade and runs it until it is steady. None if it cannot
/// get away.
fn get_away(cars: &[KindId], grade: f64, condition: EdgeCondition) -> Option<Running> {
    let mut rw = railway();
    let line = profile(&mut rw, &[(500.0, grade); 80]);
    rw.set_conditions(line.iter().map(|&e| (e, condition))).unwrap();
    let head = TrackPos { edge: line[0], offset: 480.0 };
    let t = train(&mut rw, head, cars);
    go(&mut rw, t, line[79], 400.0);
    let mut log = vec![(0.0, 0.0, 0.0)];
    let (mut at, mut last) = (0.0, 0.0);
    for s in 1..=2400 {
        rw.advance(GameTime(s));
        let v = rw.train_speed(t).unwrap();
        at += 0.5 * (v + last);
        last = v;
        log.push((s as f64, at, v));
    }
    if rw.train_status(t) == Some(TrainStatus::Stalled) {
        return None;
    }
    let &(time, distance, _) = log.iter().find(|l| l.2 >= 0.95 * last).unwrap();
    Some(Running { balance: last, time, distance })
}

/// Metres to a stand from full speed on the level, when a stop is ordered on the move.
fn stop_from_speed(cars: &[KindId]) -> (f64, f64) {
    let mut rw = railway();
    let line = profile(&mut rw, &[(500.0, 0.0); 60]);
    let t = train(&mut rw, TrackPos { edge: line[0], offset: 480.0 }, cars);
    go(&mut rw, t, line[59], 400.0);
    rw.advance(GameTime(1200));
    let v = rw.train_speed(t).unwrap();
    let place = |rw: &Railway| {
        let (de, pos) = rw.train_extent(t).unwrap().head().unwrap();
        500.0 * line.iter().position(|&e| e == de.edge).unwrap() as f64 + pos
    };
    let from = place(&rw);
    rw.set_orders(t, vec![], false).unwrap();
    rw.advance(GameTime(2400));
    assert_eq!(rw.train_speed(t), Some(0.0));
    (v, place(&rw) - from)
}

fn show(name: &str, r: &Option<Running>) {
    match r {
        Some(r) => println!(
            "{name:<44} {:>5.1} mph steady; 95% of it in {:>4.0} s, {:>5.0} m",
            r.balance / MPH,
            r.time,
            r.distance
        ),
        None => println!("{name:<44} cannot start"),
    }
}

fn near(got: f64, want: f64, share: f64) -> bool {
    (got / want - 1.0).abs() <= share
}

#[test]
fn ten_loaded_cars_work_up_to_twenty_miles_an_hour_on_the_level() {
    let r = get_away(&[GONDOLA; 10], 0.0, EdgeCondition::default());
    show("4-4-0, ten loaded cars, level", &r);
    let r = r.unwrap();
    // Freight ran at 12 to 15 mph as a rule and 20 at the most (Wellington 1887, par. 590);
    // the engine has power to spare here and the cars set the limit.
    assert!(near(r.balance, 20.0 * MPH, 0.01), "{r:?}");
    // No timed start is on record for such a train. Working it out: 47 kN less some 13 kN
    // of resistance on 310 t is about 0.1 m/s2 at first, less as steam runs short, so a
    // minute and a half to two and a half.
    assert!((80.0..160.0).contains(&r.time), "{r:?}");
}

#[test]
fn ten_loaded_cars_climb_one_in_a_hundred_at_a_crawl() {
    let r = get_away(&[GONDOLA; 10], 0.01, EdgeCondition::default());
    show("4-4-0, ten loaded cars, 1% up", &r);
    let r = r.unwrap();
    // Baldwin 1881 rates the engine at 205 gross tons (208 t) up 60 ft to the mile (1.14%)
    // and 290 up 40 ft (0.76%): about 230 t up 1%, on a rail with one fifth adhesion. Ten
    // cars are 260 t: over the rating, and only to be had on a dry rail, slowly.
    assert!((9.0 * MPH..14.0 * MPH).contains(&r.balance), "{r:?}");
}

#[test]
fn ten_loaded_cars_cannot_be_started_up_one_in_fifty_but_four_can() {
    let ten = get_away(&[GONDOLA; 10], 0.02, EdgeCondition::default());
    show("4-4-0, ten loaded cars, 2% up", &ten);
    let four = get_away(&[GONDOLA; 4], 0.02, EdgeCondition::default());
    show("4-4-0, four loaded cars, 2% up", &four);
    // Baldwin 1881: 120 gross tons (122 t) up 100 ft to the mile (1.9%). Four cars are
    // 104 t, ten are 260 t.
    assert!(ten.is_none());
    assert!((8.0 * MPH..16.0 * MPH).contains(&four.unwrap().balance));
}

#[test]
fn a_passenger_train_runs_at_thirty_five_miles_an_hour_on_the_level() {
    let level = get_away(&[COACH; 3], 0.0, EdgeCondition::default());
    show("4-4-0, three coaches, level", &level);
    let hill = get_away(&[COACH; 3], 0.01, EdgeCondition::default());
    show("4-4-0, three coaches, 1% up", &hill);
    // Travellers in the early 1870s put the average, stops and slow stretches included, at
    // 18 to 22 mph; running speed had to be half as much again.
    assert!(near(level.unwrap().balance, 35.0 * MPH, 0.02));
    assert!((15.0 * MPH..30.0 * MPH).contains(&hill.unwrap().balance));
}

#[test]
fn a_wet_rail_takes_a_marginal_train_from_the_engine_and_ice_nearly_everything() {
    let on = |adhesion| EdgeCondition { adhesion, ..EdgeCondition::default() };
    let wet = get_away(&[GONDOLA; 10], 0.01, on(0.8));
    show("4-4-0, ten loaded cars, 1% up, wet", &wet);
    let ice = get_away(&[GONDOLA; 10], 0.01, on(0.4));
    show("4-4-0, ten loaded cars, 1% up, ice", &ice);
    // Baldwin's rating for 1% on one fifth adhesion is about 230 t behind the tender, and
    // this is 260 t.
    assert!(wet.is_none_or(|r| r.balance < 9.0 * MPH));
    assert!(ice.is_none());
}

#[test]
fn a_freight_train_takes_a_fifth_of_a_mile_to_stop_by_hand_and_a_passenger_train_much_less() {
    let (v, freight) = stop_from_speed(&[GONDOLA; 10]);
    println!("stop: ten loaded cars, hand brakes, {:.0} mph in {freight:.0} m ({:.0} ft)", v / MPH, freight / FOOT);
    let (vp, coaches) = stop_from_speed(&[COACH; 3]);
    println!("stop: three coaches, air brakes, {:.0} mph in {coaches:.0} m ({:.0} ft)", vp / MPH, coaches / FOOT);
    // At Newark in 1875 trains with the hand brake alone took 1,120 yards from 47 mph
    // (Adams 1879). At the same rate, 20 mph is stopped in 1120 x (20/47)^2 = 203 yards,
    // 185 m; a loaded American freight, more of it unbraked, takes longer.
    assert!((185.0..450.0).contains(&freight), "{freight}");
    // Westinghouse showed 30 mph stopped in 380 ft with everything on, which from 35 mph
    // is 517 ft, 158 m. An ordinary stop is planned at about half that rate.
    assert!((158.0..400.0).contains(&coaches), "{coaches}");
}

#[test]
fn the_engine_hauls_what_baldwin_said_it_would() {
    // Baldwin 1881, class 27 1/2 C, besides engine and tender: gross tons by rise in feet
    // to the mile. Rated at one fifth adhesion, at slow speed. (The rolling resistance in
    // the period rules is Clark's figure, not fitted to this table.)
    let rw = railway();
    let rules = Rules::period();
    for (feet, tons) in [(0.0, 1000.0), (20.0, 460.0), (40.0, 290.0), (60.0, 205.0), (80.0, 150.0), (100.0, 120.0)] {
        let track = physics::Track { grade: feet / 5280.0, adhesion: 0.8, ..physics::Track::default() };
        let hauls = |load: f64| {
            let c = rw.consist(&[(ENGINE, 0.0), (TENDER, load)]).unwrap();
            physics::acceleration(&c, &track, 8.0 * MPH, &rules) > 0.0
        };
        let most = (0..2000).take_while(|&t| hauls(f64::from(t) * 1.016)).last().unwrap();
        println!("up {feet:>3.0} ft to the mile: {most:>4} gross tons, Baldwin {tons:.0}");
        assert!(near(f64::from(most), tons, 0.12), "{feet} ft: {most} against {tons}");
    }
}

#[test]
fn hand_brakes_alone_stop_an_english_passenger_train_as_they_did_at_newark() {
    // 47 mph in 1,120 yards, taking 22% of the train to be tender and brake vans.
    let c = physics::Consist {
        mass: 200_000.0,
        has_brakes: true,
        stop_brakes: 0.22 * 200_000.0 * 9.81 * Rules::period().hand_brake,
        all_brakes: 0.22 * 200_000.0 * 9.81 * Rules::period().hand_brake,
        ..physics::Consist::default()
    };
    let rate = physics::train_braking(&c, &physics::Track::default(), &Rules::period());
    let yards = physics::braking_distance(47.0 * MPH, rate) / (3.0 * FOOT);
    println!("Newark: {yards:.0} yards, 1,120 on record");
    // `Rules::hand_brake` was worked out from this very stop, so this only shows it does as
    // meant. The planned rate leaves out the resistance that grows with speed, so it is on
    // the long side.
    assert!((1000.0..1400.0).contains(&yards), "{yards}");
}

#[test]
fn trains_creep_down_a_steep_hill_and_always_within_their_brakes() {
    for cars in [4, 10, 16] {
        let mut rw = railway();
        let line = profile(&mut rw, &[&[(500.0, 0.0); 4][..], &[(500.0, -0.02); 12], &[(500.0, 0.0); 4]].concat());
        let t = train(&mut rw, TrackPos { edge: line[0], offset: 480.0 }, &vec![GONDOLA; cars]);
        go(&mut rw, t, line[14], 250.0);
        let consist = rw.train_consist(t).unwrap();
        // The most its brakes can do on the level, every one on, and its resistance.
        let most = consist.all_brakes / consist.mass + 0.05;
        let (mut last, mut fastest) = (0.0, 0.0f64);
        for s in 1..=3600 {
            rw.advance(GameTime(s));
            let v = rw.train_speed(t).unwrap();
            assert!(last - v <= most, "{cars} cars lost {} m/s in a second, {most} is all they could", last - v);
            last = v;
            let (de, _) = rw.train_extent(t).unwrap().tail().unwrap();
            if line[4..14].contains(&de.edge) {
                fastest = fastest.max(v);
            }
        }
        assert_eq!(rw.train_status(t), Some(TrainStatus::Idle), "{cars} cars did not get there");
        println!("down 2%: {cars} loaded cars at {:.1} mph", fastest / MPH);
        // A car brings its own brake, so a longer train is held no worse. Half the brakes
        // or more go to hold the train, and it is let run only as fast as the rest can stop.
        assert!((10.0 * MPH..17.0 * MPH).contains(&fastest), "{cars} cars: {fastest}");
    }
}
