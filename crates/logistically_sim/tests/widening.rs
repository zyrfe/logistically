//! Beyond the first line: rolling stock bought and fetched, businesses bought outright,
//! housing built for a works out of reach of any town.
mod common;

use common::*;
use logistically_core::Span;
use logistically_sim::Bought;

#[test]
fn a_company_town_brings_hands_to_a_remote_quarry_and_it_produces() {
    let mut sim = new_game();
    let quarry = sim.works_sites("quarry")[0];
    sim.run_for(Span::days(40));
    let ask = sim.proposals().into_iter().find(|p| p.business == Some(quarry)).unwrap();
    sim.accept(ask.id).unwrap();
    let cash = sim.cash();
    let town = sim.build_company_town(quarry, 100).expect("the company can afford a hundred houses");
    assert!(sim.cash() < cash, "the houses are paid for from the one account");
    let view = sim.towns().into_iter().find(|t| t.id == town).unwrap();
    assert_eq!(view.kind, "Company town");

    run_days(&mut sim, 150);
    let site = sim.site_view(quarry).unwrap();
    assert!(matches!(site.state.as_str(), "Working" | "Struggling" | "Idle"), "{}: {:?}", site.state, site.why);
    let limestone = sim.commodity("limestone").unwrap();
    let made = sim.cargo_accounts().into_iter().find(|a| a.commodity == limestone).map_or(0.0, |a| a.came);
    assert!(made > 100.0, "limestone quarried: {made}");
    let people = sim.towns().into_iter().find(|t| t.id == town).unwrap().population;
    assert!(people > 50.0, "the company town has {people} people");
    // Rent and store takings come in from the people living there: no railway runs yet,
    // so it is the only money coming in from outside.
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
