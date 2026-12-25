//! Saved games: a game loaded from a file goes on exactly as the one that was saved, to
//! the cent and the millimetre, whatever was going on when it was saved; and a file that
//! is old, damaged or something else is refused in words.
mod common;

use common::plans::{run_sensibly_to, sensible_opening};
use common::*;
use logistically_core::{Money, Span, TimeOfDay, Weekdays};
use logistically_sim::{Bought, SAVE_VERSION, SaveError, SaveHeader, Simulation, Stop, Timetable, read_header};
use std::time::Instant;

fn saved(sim: &Simulation) -> Vec<u8> {
    let mut file = Vec::new();
    sim.save(&mut file).expect("a game can be saved");
    file
}

fn loaded(file: &[u8]) -> Simulation {
    Simulation::load(&mut &file[..]).expect("a saved game can be loaded")
}

/// Says which parts of the state differ, if any do.
fn assert_same(kept: &Simulation, loaded: &Simulation, when: &str) {
    if kept.digest() == loaded.digest() {
        return;
    }
    let (a, b) = (kept.saved_parts(), loaded.saved_parts());
    let apart: Vec<_> = a.iter().zip(&b).filter(|(a, b)| a != b).map(|(a, _)| a.name).collect();
    let line = kept.log().iter().zip(loaded.log()).find(|(a, b)| a != b);
    panic!("{when}, on {}, the two games differ in {apart:?}; first line of the log apart: {line:?}", kept.date());
}

/// Saves a game, loads it, and runs both on for `days`, comparing the whole state every day.
fn goes_on_the_same(mut sim: Simulation, days: u32) -> (Simulation, Simulation) {
    let file = saved(&sim);
    let mut again = loaded(&file);
    assert_same(&sim, &again, "as soon as it is loaded");
    assert!(saved(&again) == file, "a loaded game saves as the same file");
    for day in 1..=days {
        sim.run_for(Span::DAY);
        again.run_for(Span::DAY);
        assert_same(&sim, &again, &format!("{day} days after"));
    }
    // What the digest stands for, looked at directly.
    assert_eq!(sim.log(), again.log());
    assert_eq!(sim.cash(), again.cash());
    assert_eq!(sim.economy.ledger().entries(), again.economy.ledger().entries());
    let places = |sim: &Simulation| -> Vec<_> {
        let trains = sim.line.railway.trains();
        trains.map(|t| (t, sim.line.railway.train_extent(t).map(|e| format!("{e:?}")))).collect()
    };
    assert_eq!(places(&sim), places(&again));
    let numbers = |sim: &Simulation| sim.saved_parts().into_iter().find(|p| p.name == "random numbers").unwrap();
    assert_eq!(numbers(&sim), numbers(&again));
    (sim, again)
}

#[test]
fn a_game_saved_on_its_first_day_goes_on_the_same() {
    goes_on_the_same(new_game(), 40);
}

#[test]
fn a_game_saved_with_the_line_half_built_goes_on_the_same() {
    let mut sim = new_game();
    let camp_at = site_at(&sim, sim.works_sites("logging_camp")[0]);
    order_line_to(&mut sim, camp_at);
    hire_gangs(&mut sim, 2);
    let half = |sim: &Simulation| {
        let (planned, building, open) = sim.land.track.lengths();
        building > 0.0 && open > planned
    };
    let mut days = 0;
    while !half(&sim) {
        sim.run_for(Span::DAY);
        days += 1;
        assert!(days < 400, "the line was never half built");
    }
    // In the middle of a working day, with a sample dug and the next not.
    sim.run_for(Span::seconds(10 * 3600 + 1234));
    let (mut sim, mut again) = goes_on_the_same(sim, 30);
    // The ground is the same where it was dug and where it was not.
    let near = |sim: &Simulation, i: i32| {
        let at = sim.land.home + (camp_at - sim.land.home) * (f64::from(i) / 200.0);
        (sim.land.terrain.height_at(at.x, at.y).to_bits(), sim.land.terrain.untouched_height_at(at.x, at.y).to_bits())
    };
    assert!((0..=200).all(|i| near(&sim, i) == near(&again, i)));
    // And new orders are taken the same way.
    for game in [&mut sim, &mut again] {
        wait_for_track(game);
        terminal_near(game, camp_at);
        game.run_for(Span::days(5));
    }
    assert_same(&sim, &again, "after new orders");
}

#[test]
fn a_game_saved_with_trains_booked_to_cross_goes_on_the_same() {
    let mut sim = new_game();
    let camp_at = site_at(&sim, sim.works_sites("logging_camp")[0]);
    build_line_to(&mut sim, camp_at);
    lay_loop(&mut sim);
    finish_track(&mut sim);
    let camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let home = terminal_near(&mut sim, home_at);
    let back = sim.line.works_train.unwrap();
    let stops = |a, b| vec![Stop::unload_at(a), Stop::unload_at(b)];
    sim.set_service(back, stops(camp, home)).unwrap();
    // Off to the camp, so there is room for another at home.
    let mut tries = 0;
    let out = loop {
        sim.run_for(Span::minutes(20));
        match sim.buy_vehicles(&["loco_4_4_0", "tender_4_4_0", "flatcar"]) {
            Ok(Bought::Train(train)) => break train,
            other => assert!(tries < 500, "{other:?}"),
        }
        tries += 1;
    };
    sim.set_service(out, stops(home, camp)).unwrap();
    let at = |h, m| Timetable::at(&[TimeOfDay::hm(h, m)], Weekdays::EVERY_DAY).hold(1, Span::minutes(40));
    sim.insist_on_timetable(out, at(7, 0)).unwrap();
    sim.insist_on_timetable(back, at(7, 5)).unwrap();
    sim.run_for(Span::days(5));
    // Both out on the line, between steps.
    let midnight = sim.calendar().next_at(sim.now(), TimeOfDay::MIDNIGHT);
    sim.advance(midnight.0 as f64 + 7.0 * 3600.0 + 617.3);
    let moving = |t| sim.line.railway.train_speed(t).unwrap_or(0.0) > 0.0;
    assert!(moving(out) || moving(back), "no train was running when the game was saved");
    assert!(sim.service_view(out).unwrap().turns.iter().any(|t| t.booked.is_some()));
    goes_on_the_same(sim, 35);
}

#[test]
fn a_game_saved_in_a_snowbound_winter_goes_on_the_same() {
    let mut sim = new_game();
    sensible_opening(&mut sim);
    let year = sim.calendar().date(sim.now()).year;
    run_sensibly_to(&mut sim, year + 1, |_| {});
    let mut hours = 0;
    while sim.line_weather().slowed <= 0.0 {
        sim.run_for(Span::HOUR);
        hours += 1;
        assert!(hours < 24 * 90, "no snow came to lie on the line all winter");
    }
    eprintln!("{}: {:?}", sim.date(), sim.line_weather());
    assert!(sim.line.railway.trains().count() >= 2);
    goes_on_the_same(sim, 45);
}

#[test]
fn the_head_of_a_file_says_what_game_it_is() {
    let mut sim = new_game();
    sim.run_for(Span::days(40));
    let file = saved(&sim);
    let date = sim.calendar().date(sim.now());
    let head = read_header(&mut &file[..]).unwrap();
    assert_eq!(head, sim.save_header());
    let expected = SaveHeader {
        version: SAVE_VERSION,
        seed: SEED,
        company: String::new(),
        year: date.year,
        month: date.month,
        day: date.day,
        funds: sim.cash(),
        track_km: head.track_km,
        trains: 1,
    };
    assert_eq!(head, expected);
    assert!(head.track_km > 0.1 && head.funds > Money::ZERO);
    // It is at the front: nothing of the game itself is needed to read it.
    assert_eq!(read_header(&mut &file[..200]).unwrap(), head);
}

fn refusal(file: &[u8]) -> SaveError {
    match Simulation::load(&mut &file[..]) {
        Ok(_) => panic!("a bad file was loaded"),
        Err(e) => e,
    }
}

#[test]
fn a_file_from_another_version_is_refused_in_words() {
    let mut file = saved(&new_game());
    file[8..12].copy_from_slice(&0u32.to_le_bytes());
    let old = refusal(&file);
    assert!(matches!(old, SaveError::Version { found: 0, expected: SAVE_VERSION }), "{old:?}");
    assert!(old.to_string().contains("older version"), "{old}");
    assert!(matches!(read_header(&mut &file[..]), Err(SaveError::Version { .. })));
    file[8..12].copy_from_slice(&(SAVE_VERSION + 1).to_le_bytes());
    assert!(refusal(&file).to_string().contains("newer version"));
}

#[test]
fn a_file_cut_short_or_damaged_is_refused_and_nothing_panics() {
    let file = saved(&new_game());
    // Cut at every length near the front, and here and there after.
    for length in (0..400).chain((400..file.len()).step_by(file.len() / 40)) {
        let e = refusal(&file[..length]);
        assert!(matches!(&e, SaveError::Format(words) if words.contains("cut short")), "{length} bytes: {e:?}");
    }
    // A bit wrong anywhere is noticed.
    for at in (0..400).chain((400..file.len()).step_by(file.len() / 200)) {
        for bit in [0, 7] {
            let mut bad = file.clone();
            bad[at] ^= 1 << bit;
            refusal(&bad);
        }
    }
    let other = refusal(b"This is a letter to my aunt, and not a railway at all.");
    assert!(other.to_string().contains("something else"), "{other}");
}

/// The same game played twice, without any saving, is the same: what a saved game's
/// going on the same rests upon.
#[test]
fn a_game_played_twice_is_the_same_to_the_last_bit() {
    let play = || {
        let mut sim = new_game();
        sensible_opening(&mut sim);
        sim.run_for(Span::days(60));
        sim
    };
    assert_same(&play(), &play(), "played twice");
}

/// How large and how slow a long game is: `cargo test -p logistically_sim --test save --
/// --ignored --nocapture`.
#[test]
#[ignore = "five years of play, for its figures"]
fn five_years_of_play_saved() {
    let mut sim = new_game();
    sensible_opening(&mut sim);
    run_sensibly_to(&mut sim, 1875, |_| {});
    for part in sim.saved_parts() {
        eprintln!("{:>10} bytes  {}", part.bytes, part.name);
    }
    let start = Instant::now();
    let file = saved(&sim);
    let wrote = start.elapsed();
    let start = Instant::now();
    let again = loaded(&file);
    eprintln!("{} bytes, saved in {wrote:?}, loaded in {:?}", file.len(), start.elapsed());
    assert_same(&sim, &again, "as soon as it is loaded");
    goes_on_the_same(sim, 60);
}
