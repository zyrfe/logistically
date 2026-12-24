//! A service planned from its stops alone loads what has somewhere to go.
mod common;

use common::{agree_rate, build_line_to, new_game, run_days, site_at, terminal_near};
use logistically_sim::TerminalId;

#[test]
fn a_planned_service_loads_the_camps_logs_at_the_camp_and_carries_them_home() {
    let mut sim = new_game();
    let camp = sim.works_sites("logging_camp")[0];
    let camp_at = site_at(&sim, camp);
    build_line_to(&mut sim, camp_at);
    let at_camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let at_home = terminal_near(&mut sim, home_at);
    agree_rate(&mut sim, camp, 0);
    let logs = sim.commodity("logs").unwrap();

    let stops = sim.plan_service(&[at_camp, at_home]).unwrap();
    assert_eq!(stops.len(), 2);
    assert!(stops[0].load.contains(&logs), "logs are loaded at the camp: {:?}", stops[0]);
    assert!(!stops[1].load.contains(&logs), "and not loaded again where they are put off: {:?}", stops[1]);
    assert!(stops.iter().all(|s| s.unload));

    let train = sim.line.works_train.unwrap();
    sim.set_service(train, stops).unwrap();
    run_days(&mut sim, 100);
    let account = sim.cargo_accounts().into_iter().find(|a| a.commodity == logs).unwrap();
    assert!(account.went > 100.0, "logs sold at home: {}", account.went);
}

#[test]
fn a_plan_through_a_terminal_that_does_not_exist_is_refused() {
    let sim = new_game();
    assert!(sim.plan_service(&[TerminalId(7), TerminalId(9)]).is_err());
}
