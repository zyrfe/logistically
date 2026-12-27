//! Beyond the first line: rolling stock bought and fetched, businesses bought outright,
//! housing built for a works out of reach of any town.
mod common;

use common::*;
use logistically_core::{Money, Span};
use logistically_sim::{Bought, Simulation, Stop};

#[test]
fn a_company_town_brings_hands_to_a_remote_quarry_and_it_produces() {
    // A map whose quarry an easy line can be laid to, and money enough to lay it.
    let seed = 1;
    let mut land = Simulation::opening_land(seed, 1870);
    land.company.funds = Money::dollars(1_000_000.0);
    let mut sim = Simulation::on(land, seed);
    let quarry = sim.works_sites("quarry")[0];
    sim.run_for(Span::days(40));
    let ask = sim.proposals().into_iter().find(|p| p.business == Some(quarry)).unwrap();
    sim.accept(ask.id).unwrap();
    let cash = sim.cash();
    let town = sim.build_company_town(quarry, 100).expect("the company can afford a hundred houses");
    assert!(sim.cash() < cash, "the houses are paid for from the one account");
    let view = sim.towns().into_iter().find(|t| t.id == town).unwrap();
    assert_eq!(view.kind, "Company town");

    // It has its rate and somewhere for its men to live, but no line: it does not open.
    run_days(&mut sim, 60);
    let site = sim.site_view(quarry).unwrap();
    assert_eq!(site.state, "Prospect", "{:?}", site.why);

    let (at, home) = (site_at(&sim, quarry), sim.land.home);
    assert!(survey_line(&mut sim.land, at, 0.025), "a way to the quarry can be surveyed");
    finish_track(&mut sim);
    let ends = [at, home].map(|p| terminal_near(&mut sim, p));
    let train = sim.line.works_train.unwrap();
    let stone = sim.commodity("limestone").unwrap();
    sim.set_service(train, vec![Stop::load_at(ends[0], &[stone], false), Stop::unload_at(ends[1])]).unwrap();
    run_days(&mut sim, 150);
    // The company's own goods train brings the men out, so the houses do not wait for the road.
    let housed = sim.towns().into_iter().find(|t| t.id == town).unwrap().population;
    assert!(housed > 300.0, "{housed} people in a hundred houses");
    let site = sim.site_view(quarry).unwrap();
    assert!(matches!(site.state.as_str(), "Working" | "Struggling" | "Idle"), "{}: {:?}", site.state, site.why);
    let limestone = sim.commodity("limestone").unwrap();
    let made = sim.cargo_accounts().into_iter().find(|a| a.commodity == limestone).map_or(0.0, |a| a.came);
    assert!(made > 100.0, "limestone quarried: {made}");
    let people = sim.towns().into_iter().find(|t| t.id == town).unwrap().population;
    assert!(people > 50.0, "the company town has {people} people");
    // Rent and store takings come in from the people living there.
    let rent: logistically_core::Money = sim
        .economy
        .ledger()
        .entries()
        .iter()
        .filter(|e| e.to == Some(logistically_sim::PLAYER) && e.from.is_none() && e.category == logistically_economy::Category::Operating)
        .map(|e| e.amount)
        .sum();
    assert!(rent > logistically_core::Money::ZERO, "the company town's rent shows in the ledger");
}

#[test]
fn a_business_bought_outright_is_the_company_s() {
    let mut sim = new_game();
    let sawmill = sim.works_sites("sawmill")[0];
    let cash = sim.cash();
    let paid = sim.buy_business(sawmill).expect("the company can afford a sawmill prospect");
    assert_eq!(sim.cash(), cash - paid);
    let site = sim.site_view(sawmill).unwrap();
    assert!(site.owned_by_player);
    assert!(sim.buy_business(sawmill).is_err(), "it cannot be bought twice");
}

#[test]
fn bought_wagons_arrive_at_the_exchange_siding_and_must_be_fetched() {
    let mut sim = new_game();
    let train = sim.line.works_train.unwrap();
    sim.run_for(Span::hours(2));
    let boxcars = |v: &logistically_sim::TrainView| v.vehicles.iter().filter(|v| v.kind == "boxcar").count();
    let before = sim.train_view(train).unwrap().vehicles.len();
    let boxcars_before = boxcars(&sim.train_view(train).unwrap());
    let cash = sim.cash();
    let Ok(Bought::Wagons(cut)) = sim.buy_vehicles(&["boxcar", "boxcar"]) else {
        panic!("two boxcars can be bought");
    };
    assert!(sim.cash() < cash);
    // They stand where they were delivered until a train goes for them.
    sim.run_for(Span::hours(6));
    assert_eq!(sim.train_view(train).unwrap().vehicles.len(), before, "nothing fetched them yet");
    assert!(sim.line.railway.cut(cut).is_some());
    sim.collect_wagons(train, cut).expect("the works train can fetch them");
    let mut hours = 0;
    while sim.train_view(train).unwrap().vehicles.len() == before {
        sim.run_for(Span::HOUR);
        hours += 1;
        assert!(hours < 48, "the wagons were never collected: {}", sim.train_view(train).unwrap().status);
    }
    let view = sim.train_view(train).unwrap();
    assert_eq!(view.vehicles.len(), before + 2);
    assert_eq!(boxcars(&view), boxcars_before + 2);
    assert!(sim.buy_vehicles(&["no_such_wagon"]).is_err());
}

#[test]
fn a_bought_engine_makes_a_new_train_at_the_exchange_siding() {
    let mut sim = new_game();
    let before = sim.trains().len();
    let Ok(Bought::Train(train)) = sim.buy_vehicles(&["loco_4_4_0", "tender_4_4_0", "coach"]) else {
        panic!("an engine with a tender and a coach can be bought");
    };
    assert_eq!(sim.trains().len(), before + 1);
    assert_eq!(sim.train_view(train).unwrap().vehicles.len(), 3);
}
