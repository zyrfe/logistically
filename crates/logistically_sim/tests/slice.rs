//! The first line: from a fresh map to logs delivered and paid for.
mod common;

use common::*;
use logistically_core::{Money, Span};
use logistically_sim::{SiteRole, Stop};

#[test]
fn a_prospect_with_no_transport_does_not_start() {
    let mut sim = new_game();
    sim.run_for(Span::days(100));
    let works: Vec<_> = sim.sites().into_iter().filter(|s| s.role == SiteRole::Works).collect();
    assert!(works.len() >= 3);
    for site in works {
        assert_eq!(site.state, "Prospect", "{}", site.name);
        assert!(site.holds.is_empty(), "{} has a works", site.name);
        assert!(site.why.iter().any(|w| w.starts_with("no transport")), "{}: {:?}", site.name, site.why);
    }
    assert!(sim.cargo_accounts().is_empty(), "nothing has been made");
}

#[test]
fn a_works_with_no_workers_in_reach_does_not_produce() {
    let mut sim = new_game();
    let quarry = sim.works_sites("quarry")[0];
    // A quarry far from any town asks a railway to guarantee its traffic; the company
    // signs, so it has transport, but nobody lives near enough to work there.
    sim.run_for(Span::days(40));
    let ask = sim.proposals().into_iter().find(|p| p.business == Some(quarry)).expect("the quarry asks for a railway");
    sim.accept(ask.id).expect("its own ask is acceptable");
    sim.run_for(Span::days(100));
    let site = sim.site_view(quarry).unwrap();
    assert!(site.needs[0].contract.is_some());
    assert_eq!(site.state, "Prospect", "{:?}", site.why);
    assert!(site.why.iter().any(|w| w.contains("short of 120 workers: no town")), "{:?}", site.why);
    assert!(!site.why.iter().any(|w| w.starts_with("no transport")), "{:?}", site.why);
    assert!(site.holds.is_empty());
    assert!(sim.cargo_accounts().is_empty(), "nothing has been made");
}

#[test]
fn a_rate_agreed_is_no_transport_until_a_line_joins_both_ends() {
    let mut sim = new_game();
    let camp = sim.works_sites("logging_camp")[0];
    let camp_at = site_at(&sim, camp);
    build_line_to(&mut sim, camp_at);
    terminal_near(&mut sim, camp_at);
    agree_rate(&mut sim, camp, 0);
    // The camp has a terminal and its rate, but there is nowhere at home to unload.
    run_days(&mut sim, 70);
    let site = sim.site_view(camp).unwrap();
    assert_eq!(site.state, "Prospect", "{:?}", site.why);
    assert!(site.needs[0].contract.is_some());
    assert!(site.why.iter().any(|w| w.starts_with("a rate is agreed") && w.contains("a terminal at each end")), "{:?}", site.why);
    let home = sim.land.home;
    terminal_near(&mut sim, home);
    run_days(&mut sim, 35);
    let site = sim.site_view(camp).unwrap();
    assert_ne!(site.state, "Prospect", "{:?}", site.why);
}

#[test]
fn the_first_line_carries_logs_to_market_and_is_paid() {
    let mut sim = new_game();
    let camp = sim.works_sites("logging_camp")[0];
    let home = sim.home_town();
    let start_cash = sim.cash();

    // Track out to the camp, a terminal at each end.
    let camp_at = site_at(&sim, camp);
    build_line_to(&mut sim, camp_at);
    assert!(sim.cash() < start_cash, "track costs money, from the one account");
    let at_camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let at_home = terminal_near(&mut sim, home_at);
    let station_town = sim.terminal_view(at_camp).unwrap().town.expect("the village by the camp has the station");
    let town_before = sim.towns().into_iter().find(|t| t.id == station_town).unwrap();

    // The camp agrees a rate, and is founded at the month's end once it has hands.
    let deal = agree_rate(&mut sim, camp, 0);
    assert!(sim.deals().iter().any(|d| d.id == deal && d.active));
    let logs = sim.commodity("logs").unwrap();
    let train = sim.line.works_train.unwrap();
    sim.set_service(train, vec![Stop::load_at(at_camp, &[logs], true), Stop::unload_at(at_home)]).unwrap();
    run_days(&mut sim, 45);
    let site = sim.site_view(camp).unwrap();
    assert!(matches!(site.state.as_str(), "Working" | "Struggling" | "Idle"), "{}: {:?}", site.state, site.why);

    // Logs sit in the works' store, are carted to the terminal, loaded, carried and
    // sold at home, every unit accounted for along the way.
    run_days(&mut sim, 60);
    let account = sim.cargo_accounts().into_iter().find(|a| a.commodity == logs).unwrap();
    assert!(account.came > 500.0, "logs made: {}", account.came);
    assert!(account.went > 200.0, "logs sold: {}", account.went);
    assert!(sim.log().iter().any(|l| l.text.starts_with("Delivered") && l.text.contains("freight")));

    // The ledger shows the freight, paid by the camp.
    let freight: Money = sim
        .economy
        .ledger()
        .entries()
        .iter()
        .filter(|e| e.to == Some(logistically_sim::PLAYER) && e.category == logistically_economy::Category::Freight)
        .map(|e| e.amount)
        .sum();
    assert!(freight > Money::dollars(200.0), "freight earned: {freight}");

    // The station town has grown, and its plots near the station are worth more.
    let town_after = sim.towns().into_iter().find(|t| t.id == station_town).unwrap();
    assert!(town_after.population > town_before.population, "{} -> {}", town_before.population, town_after.population);
    let near = |t: &logistically_sim::TownView| -> Money {
        let station = t.at;
        t.plots.iter().filter(|p| p.centre.distance(station) < 150.0).map(|p| p.value).sum()
    };
    assert!(near(&town_after) > near(&town_before), "{} -> {}", near(&town_before), near(&town_after));
    let _ = home;
}

#[test]
fn the_same_seed_and_orders_play_out_the_same() {
    let play = || {
        let mut sim = new_game();
        let camp = sim.works_sites("logging_camp")[0];
        let camp_at = site_at(&sim, camp);
        build_line_to(&mut sim, camp_at);
        let at_camp = terminal_near(&mut sim, camp_at);
        let home_at = sim.land.home;
        let at_home = terminal_near(&mut sim, home_at);
        agree_rate(&mut sim, camp, 0);
        let logs = sim.commodity("logs").unwrap();
        let train = sim.line.works_train.unwrap();
        sim.set_service(train, vec![Stop::load_at(at_camp, &[logs], true), Stop::unload_at(at_home)]).unwrap();
        // Uneven slices of time, to show they do not matter either.
        for k in 0..400 {
            sim.run_for(Span::minutes(97 + k % 13));
        }
        let log: Vec<String> = sim.log().iter().map(|l| format!("{:?} {}", l.time, l.text)).collect();
        (log, sim.cash())
    };
    assert_eq!(play(), play());
}
