use logistically_climate::{Climate, Patch, Rules, name_of_day};
use logistically_core::{Calendar, Conditions, GameTime, Rng, Sky, Span};

const KM: f64 = 1000.0;

fn climate(seed: u64) -> Climate {
    Climate::new(seed, Calendar::new(1870), 45.0)
}

/// A climate with no regions: only latitude and height tell one place from another.
fn even(seed: u64) -> Climate {
    let mut rules = Rules::default();
    rules.regions.varied = false;
    Climate::with_rules(seed, Calendar::new(1870), 45.0, rules)
}

/// Noon on a day counted from 1 January 1870.
fn noon(day: i64) -> GameTime {
    GameTime(0) + Span::days(day) + Span::hours(12)
}

/// The mean of `pick` over the same day in many years and under several seeds, which
/// leaves the climate and takes out the weather.
fn usually(
    day: i64,
    latitude: f64,
    elevation: f64,
    pick: impl Fn(&Conditions) -> f64,
) -> f64 {
    let mut sum = 0.0;
    for seed in 0..4 {
        let sky = climate(seed);
        let z = sky.z_of(latitude);
        for year in 0..15 {
            sum += pick(&sky.conditions(noon(day + year * 365), 0.0, z, elevation));
        }
    }
    sum / 60.0
}

#[test]
fn the_same_question_gets_the_same_answer_in_any_order() {
    let mut rng = Rng::new(3);
    let mut asked: Vec<(GameTime, f64, f64, f64)> = (0..300)
        .map(|_| {
            let time = GameTime(rng.range(-3e7, 2e8) as i64);
            (time, rng.range(-3e5, 3e5), rng.range(-3e5, 3e5), rng.range(-20.0, 5000.0))
        })
        .collect();
    let ask = |sky: &Climate, q: &(GameTime, f64, f64, f64)| sky.conditions(q.0, q.1, q.2, q.3);
    let forward = climate(1);
    let answers: Vec<Conditions> = asked.iter().map(|q| ask(&forward, q)).collect();
    // Again in time order, again backwards, and once with almost no memory to work in.
    let rules = Rules::default();
    let grid = logistically_climate::rules::Grid { kept: 8, ..rules.grid.clone() };
    let forgetful = Climate::with_rules(1, *forward.calendar(), 45.0, Rules { grid, ..rules });
    let backward = forward.clone();
    for (q, answer) in asked.iter().zip(&answers).rev() {
        assert_eq!(ask(&backward, q), *answer);
        assert_eq!(ask(&forgetful, q), *answer);
        assert_eq!(ask(&forward, q), *answer);
    }
    asked.sort_by_key(|q| q.0);
    let sorted = climate(1);
    for q in &asked {
        assert_eq!(ask(&sorted, q), ask(&forward, q));
    }
}

#[test]
fn snow_does_not_depend_on_how_the_clock_was_run() {
    let february = noon(365 + 40);
    let stepped = climate(2);
    for hour in 0..february.0 / 3600 {
        stepped.conditions(GameTime(0) + Span::hours(hour), 5.0 * KM, 0.0, 350.0);
    }
    let depth = stepped.conditions(february, 5.0 * KM, 0.0, 350.0).snow_depth;
    assert_eq!(depth, climate(2).conditions(february, 5.0 * KM, 0.0, 350.0).snow_depth);
}

#[test]
fn another_seed_has_other_weather() {
    let at = |seed| climate(seed).conditions(noon(20), 0.0, 0.0, 100.0).temperature;
    assert_ne!(at(1), at(2));
}

#[test]
fn january_is_cold_and_july_is_warm() {
    let january = usually(19, 45.0, 100.0, |c| c.temperature);
    let july = usually(200, 45.0, 100.0, |c| c.temperature);
    assert!((-9.0..0.0).contains(&january), "{january}");
    assert!((21.0..31.0).contains(&july), "{july}");
}

#[test]
fn it_is_colder_to_the_north_and_colder_higher_up() {
    let here = usually(19, 42.0, 100.0, |c| c.temperature);
    assert!(usually(19, 48.0, 100.0, |c| c.temperature) < here - 4.0);
    assert!(usually(19, 42.0, 1500.0, |c| c.temperature) < here - 4.0);
}

#[test]
fn afternoons_are_warmer_than_nights() {
    let sky = climate(4);
    let mean = |hour: i64| {
        (0..365)
            .map(|day| GameTime(0) + Span::days(day) + Span::hours(hour))
            .map(|time| sky.conditions(time, 0.0, 0.0, 0.0).temperature)
            .sum::<f64>()
            / 365.0
    };
    let range = mean(15) - mean(3);
    assert!((6.0..13.0).contains(&range), "{range}");
}

#[test]
fn a_northern_valley_keeps_its_snow_into_march() {
    let outlook = climate(5).outlook(0.0, climate(5).z_of(49.0), 200.0);
    let (from, to) = outlook.snow_season(0.025).expect("snow lies in the north");
    assert!(from > 300, "snow comes before the new year: {}", name_of_day(from));
    assert!((60..135).contains(&to), "and goes in spring: {}", name_of_day(to));
    assert!(outlook.snow_days > 90.0);
}

#[test]
fn a_southern_lowland_sees_little_snow() {
    for seed in 0..4 {
        let sky = climate(seed);
        let outlook = sky.outlook(0.0, sky.z_of(34.0), 50.0);
        assert!(outlook.snow_days < 6.0, "{}", outlook.snow_days);
        assert_eq!(outlook.snow_season(0.025), None);
        assert_eq!(outlook.frozen_season(), None);
        assert_eq!(outlook.frozen_months(), [false; 12]);
    }
}

#[test]
fn a_high_pass_is_shut_for_the_winter() {
    let outlook = climate(5).outlook(0.0, 0.0, 1800.0);
    let (from, to) = outlook.snow_season(0.3).expect("deep snow lies on the pass");
    assert!((290..365).contains(&from), "{}", name_of_day(from));
    assert!((90..180).contains(&to), "{}", name_of_day(to));
    let first = outlook.first_snow.expect("a first snow");
    let last = outlook.last_snow.expect("a last snow");
    assert!(first <= from && last >= to);
}

#[test]
fn snow_builds_in_a_cold_storm_and_melts_in_a_thaw() {
    let sky = climate(6);
    let (mut built, mut melted) = (0, 0);
    for day in 0..10 * 365 {
        let start = GameTime(0) + Span::days(day);
        let hours: Vec<Conditions> =
            (0..=24).map(|h| sky.conditions(start + Span::hours(h), 0.0, 0.0, 300.0)).collect();
        let (before, after) = (hours[0].snow_depth, hours[24].snow_depth);
        let fallen: f64 = hours.iter().map(|c| c.precipitation).sum();
        if fallen > 8.0 && hours.iter().all(|c| c.temperature < -2.0) {
            assert!(after > before, "day {day}");
            built += 1;
        }
        // A mild day, with nothing falling that could be snow.
        let mean = hours.iter().map(|c| c.temperature).sum::<f64>() / 25.0;
        let no_snow = hours.iter().all(|c| c.precipitation == 0.0 || c.temperature > 1.5);
        if before > 0.0 && mean > 3.0 && no_snow {
            assert!(after < before, "day {day}");
            melted += 1;
        }
    }
    assert!(built > 10 && melted > 10, "{built} {melted}");
}

#[test]
fn north_brings_the_snow_line_down_and_summer_puts_it_up() {
    let line = |latitude: f64, day: i64| {
        let mut sum = 0.0;
        for seed in 0..6 {
            let sky = climate(seed);
            sum += sky.snow_line(noon(day), 0.0, sky.z_of(latitude)).unwrap_or(4500.0);
        }
        sum / 6.0
    };
    assert!(line(48.0, 100) < line(42.0, 100));
    assert!(line(42.0, 100) < line(36.0, 100));
    assert!(line(45.0, 31) < line(45.0, 121));
    assert!(line(45.0, 121) < line(45.0, 212));
}

#[test]
fn snow_lies_above_the_snow_line_and_not_just_below_it() {
    let sky = climate(7);
    let time = noon(110);
    let line = sky.snow_line(time, 0.0, 0.0).expect("snow on the tops in April");
    assert!(line > 100.0);
    let covered = sky.rules().snow.covered;
    assert!(sky.conditions(time, 0.0, 0.0, line + 5.0).snow_depth > covered);
    assert!(sky.conditions(time, 0.0, 0.0, line - 5.0).snow_depth < covered);
}

#[test]
fn a_permanent_snowfield_is_not_lost_when_a_new_winter_is_begun() {
    let sky = even(8);
    let z = sky.z_of(55.0);
    for day in 365..3 * 365 {
        let before = sky.conditions(noon(day), 0.0, z, 4000.0).snow_depth;
        let after = sky.conditions(noon(day + 1), 0.0, z, 4000.0).snow_depth;
        assert!(before > 1.0, "day {day}: {before}");
        assert!((after - before).abs() < 1.5, "day {day}: {before} to {after}");
    }
}

#[test]
fn weather_changes_smoothly_from_hour_to_hour() {
    let sky = climate(9);
    let mut last = sky.conditions(GameTime(0), 0.0, 0.0, 200.0);
    // Two years, so as to go over the new year and the start of the winter's reckoning.
    for hour in 1..2 * 8760 {
        let now = sky.conditions(GameTime(0) + Span::hours(hour), 0.0, 0.0, 200.0);
        assert!((now.temperature - last.temperature).abs() < 4.5, "hour {hour}");
        assert!((now.snow_depth - last.snow_depth).abs() < 0.06, "hour {hour}");
        last = now;
    }
}

#[test]
fn neighbours_share_their_weather_and_distant_places_do_not() {
    let sky = climate(10);
    let (mut near, mut far, mut rain_far) = (0.0f64, 0.0f64, 0);
    for day in 0..365 {
        let at = |x: f64| sky.at(noon(day)).weather(x, 0.0, 100.0);
        let (here, next, away) = (at(0.0), at(KM), at(500.0 * KM));
        near = near.max((here.temperature - next.temperature).abs());
        assert!((here.precipitation - next.precipitation).abs() < 0.3);
        far = far.max((here.temperature - away.temperature).abs());
        rain_far += usize::from((here.precipitation > 0.0) != (away.precipitation > 0.0));
    }
    assert!(near < 0.3, "{near}");
    assert!(far > 5.0, "{far}");
    assert!(rain_far > 30, "{rain_far}");
}

#[test]
fn storms_move_east() {
    // The weather here is most like the weather yesterday to the west of here.
    let sky = climate(11);
    let alike = |shift: f64| {
        (1..1500)
            .map(|day| {
                let now = sky.at(noon(day)).weather(0.0, 0.0, 0.0).cloud;
                let then = sky.at(noon(day - 1)).weather(shift, 0.0, 0.0).cloud;
                (now - then).powi(2)
            })
            .sum::<f64>()
    };
    assert!(alike(-800.0 * KM) < alike(800.0 * KM));
}

#[test]
fn the_year_has_the_rain_and_the_wet_hours_the_rules_say() {
    let (mut water, mut wet, mut hours) = (0.0, 0, 0);
    for seed in 0..8 {
        let sky = climate(seed);
        for hour in (0..5 * 8766).step_by(2) {
            let rain = sky.at(GameTime(0) + Span::hours(hour)).weather(0.0, 0.0, 0.0).precipitation;
            water += rain * 2.0;
            wet += usize::from(rain > 0.0);
            hours += 1;
        }
    }
    let rules = Rules::default();
    let yearly = water / 40.0;
    assert!((yearly / rules.water.yearly - 1.0).abs() < 0.12, "{yearly}");
    let share = wet as f64 / hours as f64;
    assert!((share / rules.weather.wet_hours - 1.0).abs() < 0.12, "{share}");
}

#[test]
fn the_ground_freezes_after_the_air_and_thaws_after_it() {
    let sky = even(12);
    let outlook = sky.outlook(0.0, sky.z_of(48.0), 200.0);
    let (freezes, thaws) = outlook.frozen_season().expect("the ground freezes in the north");
    let cold = |day: u32| outlook.days[day as usize - 1].temperature < 0.0;
    // It has been below freezing for some time before the ground goes hard, and has
    // stopped being so by the time it softens.
    assert!(freezes > 320 && cold(freezes - 10), "{}", name_of_day(freezes));
    assert!((60..135).contains(&thaws) && !cold(thaws + 5), "{}", name_of_day(thaws));
    // A frosty night does not freeze the ground.
    let first_frost = (240..365)
        .map(|day| GameTime(0) + Span::days(day) + Span::hours(5))
        .find(|time| sky.conditions(*time, 0.0, sky.z_of(48.0), 200.0).temperature < 0.0)
        .expect("a frost in autumn");
    assert!(!sky.conditions(first_frost, 0.0, sky.z_of(48.0), 200.0).frozen);
}

#[test]
fn daylight_matches_the_almanac() {
    let sky = climate(1);
    let hours = |day: i64, latitude: f64| {
        let (rise, set) = sky.sun(noon(day), sky.z_of(latitude));
        set - rise
    };
    // Almanac figures: 8 h 46 and 15 h 37 at 45 N, 10 h 13 and 14 h 05 at 30 N.
    assert!((hours(354, 45.0) - 8.77).abs() < 0.05, "{}", hours(354, 45.0));
    assert!((hours(171, 45.0) - 15.62).abs() < 0.05, "{}", hours(171, 45.0));
    assert!((hours(354, 30.0) - 10.22).abs() < 0.05);
    assert!((hours(171, 30.0) - 14.08).abs() < 0.05);
    assert!((hours(79, 45.0) - 12.15).abs() < 0.15);
    // Beyond the arctic circle the sun may not rise at all, or not set.
    let winter = sky.conditions(noon(354), 0.0, sky.z_of(75.0), 0.0);
    assert!(!winter.daylight && winter.sunrise == winter.sunset);
    let summer = sky.conditions(GameTime(0) + Span::days(171), 0.0, sky.z_of(75.0), 0.0);
    assert!(summer.daylight && (summer.sunrise, summer.sunset) == (0.0, 24.0));
}

#[test]
fn south_of_the_equator_the_seasons_are_the_other_way_about() {
    let sky = Climate::new(1, Calendar::new(1870), -45.0);
    let warmth = sky.outlook(0.0, 0.0, 100.0).monthly_temperatures();
    assert!(warmth[0] > warmth[6] + 20.0);
    assert!(sky.outlook(0.0, 0.0, 1500.0).snow_season(0.1).is_some_and(|(from, to)| from < to));
    // Nothing breaks on the line itself.
    let line = Climate::new(1, Calendar::new(1870), 0.0);
    for day in 0..400 {
        assert!(line.conditions(noon(day), 0.0, 0.0, 100.0).temperature > 15.0);
    }
}

#[test]
fn a_patch_gives_what_asking_point_by_point_does() {
    let sky = climate(13);
    let ground = |x: f64, z: f64| ((x + z) / 100.0).abs() as f32;
    let patch = Patch { x: -30.0 * KM, z: -20.0 * KM, step: 5.0 * KM, across: 12, down: 9 };
    let now = sky.at(noon(30));
    let all = now.conditions_over(patch, &ground);
    let snow = now.snow_over(patch, &ground);
    assert_eq!((all.len(), snow.len()), (108, 108));
    for (((x, z), conditions), snow) in patch.points().zip(&all).zip(&snow) {
        assert_eq!(sky.conditions(noon(30), x, z, f64::from(ground(x, z))), *conditions);
        assert_eq!(conditions.snow_depth as f32, *snow);
    }
}

/// Goes by the clock on the wall, so it is run by hand, on a machine with nothing else to do:
/// `cargo test --release -p logistically_climate -- --ignored`.
#[test]
#[ignore = "times itself: run by hand in a release build on an idle machine"]
fn three_hundred_places_an_hour_for_a_year_take_well_under_a_second() {
    let sky = climate(14);
    let mut rng = Rng::new(1);
    let places: Vec<(f64, f64, f64)> = (0..300)
        .map(|_| {
            (rng.range(-32.0, 32.0) * KM, rng.range(-32.0, 32.0) * KM, rng.range(0.0, 1200.0))
        })
        .collect();
    let begun = std::time::Instant::now();
    let mut sum = 0.0;
    for hour in 0..8760 {
        let now = sky.at(GameTime(0) + Span::hours(hour));
        sum += places.iter().map(|p| now.conditions(p.0, p.1, p.2).temperature).sum::<f64>();
    }
    let took = begun.elapsed().as_secs_f64();
    println!("2.6 million questions in {took:.2} s ({sum:.0})");
    assert!(took < 1.0, "{took}");
}
