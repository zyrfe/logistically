//! Tonnage ratings: trains are loaded to what their engines can take over the line and no
//! further, and a train too heavy for its route is refused, warned of or explained.
mod common;

use common::*;
use logistically_core::Span;
use logistically_sim::{Bought, Simulation, Stop, TerminalId, TrainId};

struct Scene {
    sim: Simulation,
    train: TrainId,
    camp: TerminalId,
    home: TerminalId,
}

/// The line to the camp, its rate agreed, and the works train with so many log cars.
fn scene(cars: usize) -> Scene {
    let mut sim = new_game();
    let site = sim.works_sites("logging_camp")[0];
    let camp_at = site_at(&sim, site);
    build_line_to(&mut sim, camp_at);
    let camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let home = terminal_near(&mut sim, home_at);
    agree_rate(&mut sim, site, 0);
    let train = sim.line.works_train.unwrap();
    let logs = sim.commodity("logs").unwrap();
    sim.set_service(train, vec![Stop::load_at(camp, &[logs], true), Stop::unload_at(home)]).unwrap();
    // No more than fit on the exchange siding at once.
    for batch in vec!["log_car"; cars].chunks(5) {
        plans::lengthen(&mut sim, train, batch);
    }
    Scene { sim, train, camp, home }
}

fn heard(sim: &Simulation, words: &str) -> bool {
    sim.log().iter().any(|l| l.text.contains(words))
}

#[test]
fn a_long_train_is_loaded_to_its_rating_and_gets_home() {
    let Scene { mut sim, train, camp, home } = scene(8);
    let rating = sim.tonnage_rating(train).unwrap();
    let loaded = rating.legs.iter().find(|l| l.from == camp && l.to == home).unwrap().clone();
    assert!(loaded.grade > 0.01, "the loaded way is uphill: {loaded:?}");
    let full = 8.0 * 20.0 + 2.0 * 18.0;
    assert!(loaded.payload > 20.0 && loaded.payload < full, "it cannot take full wagons: {loaded:?}");
    assert!(rating.words.contains("Rated at"), "{}", rating.words);
    assert_eq!(sim.train_view(train).unwrap().rating.unwrap(), rating);

    let mut heaviest: f64 = 0.0;
    for _ in 0..90 * 24 {
        sim.run_for(Span::HOUR);
        heaviest = heaviest.max(sim.tonnage_rating(train).unwrap().behind);
    }
    assert!(heaviest <= loaded.tonnes + 0.01, "{heaviest} t behind, rated {}", loaded.tonnes);
    assert!(heaviest > loaded.tonnes - 1.0, "it is loaded as far as it may be: {heaviest} of {}", loaded.tonnes);
    assert!(!heard(&sim, "stalled"), "a train within its rating does not stall in summer");
    assert!(heard(&sim, "Delivered"));
}

#[test]
fn a_route_too_steep_for_the_empty_wagons_is_refused_in_plain_words() {
    let Scene { mut sim, train, camp, home } = scene(6);
    let before = sim.train_view(train).unwrap().stops;
    // Wagons are bought until the engine could not start them on the hardest grade.
    let mut refused = None;
    for _ in 0..12 {
        plans::keep_afloat(&mut sim, logistically_core::Money::dollars(20_000.0));
        let Bought::Wagons(cut) = sim.buy_vehicles(&["log_car"; 5]).unwrap() else { panic!("no engine among them") };
        match sim.collect_wagons(train, cut) {
            Ok(()) => sim.run_for(Span::hours(12)),
            Err(why) => {
                refused = Some(why.0);
                break;
            }
        }
    }
    let why = refused.expect("some number of wagons is too many");
    assert!(why.contains("even empty") && why.contains("behind the tender"), "{why}");
    // Before that it was told the train was past its winter rating.
    assert!(heard(&sim, "too long for the"), "no warning came first");
    assert_eq!(sim.train_view(train).unwrap().stops, before, "it keeps the service it had");
    let _ = (camp, home);
}

#[test]
fn a_train_too_heavy_to_climb_says_why_it_stands() {
    let Scene { mut sim, train, camp, home } = scene(8);
    // Standing at the camp, waiting for its first logs. Someone fills every wagon by hand, whatever the engine is rated at.
    let logs = sim.commodity("logs").unwrap();
    sim.run_for(Span::days(1));
    let vehicles = sim.line.railway.train_vehicles(train).unwrap().to_vec();
    for v in vehicles {
        let catalog = sim.catalog.clone();
        if let Some(hold) = sim.line.railway.hold_mut(v) {
            hold.put(logs, 1000.0, &catalog);
        }
    }
    sim.set_service(train, vec![Stop::unload_at(home), Stop::unload_at(camp)]).unwrap();
    assert!(heard(&sim, "more than the"), "a warning when the route is given");
    sim.run_for(Span::days(1));
    let said = sim.log().iter().find(|l| l.text.contains("has stalled")).expect("it says that it has stalled");
    assert!(said.text.contains("its engine can take"), "{}", said.text);
}
