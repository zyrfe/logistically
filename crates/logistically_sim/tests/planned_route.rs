//! The route the game's panel plans from nothing but the terminals a train is to call
//! at: enough, with no more said, to run the whole of a small line.
mod common;

use common::plans::*;
use common::*;
use logistically_sim::TerminalId;

#[test]
fn a_route_planned_from_its_stops_keeps_the_mill_sawing() {
    let mut sim = new_game();
    let plan = sensible_opening(&mut sim);
    // Camp, home (where the mill is) and the market town: a train for each half.
    let (camp, home, market) = (TerminalId(0), TerminalId(1), TerminalId(2));
    let logs_way = sim.plan_service(&[camp, home]).unwrap();
    let town_way = sim.plan_service(&[home, market]).unwrap();
    let named = |key: &str| sim.commodity(key).unwrap();
    assert!(logs_way[0].load.contains(&named("logs")), "{:?}", logs_way[0]);
    assert!(town_way[0].load.contains(&named("lumber")), "{:?}", town_way[0]);
    assert!(town_way.iter().all(|stop| stop.load.contains(&named("passengers"))), "{town_way:?}");
    sim.set_service(plan.log_train, logs_way).unwrap();
    sim.set_service(plan.town_train, town_way).unwrap();

    let before = sim.log().len();
    run_days(&mut sim, 120);
    let mill = sim.site_view(plan.sawmill).unwrap();
    let delivered = |what: &str, to: &str| {
        sim.log()[before..].iter().filter(|line| line.text.starts_with("Delivered") && line.text.contains(what) && line.text.contains(to)).count()
    };
    let logs_in = delivered("of logs", &mill.name);
    let lumber_out = delivered("of sawn lumber", "");
    if logs_in < 30 || lumber_out < 30 {
        dump(&sim);
    }
    assert!(logs_in >= 30, "only {logs_in} loads of logs reached the mill in 120 days");
    assert!(lumber_out >= 30, "only {lumber_out} loads of lumber left it in 120 days");
    assert_ne!(mill.state, "Failed");
}
