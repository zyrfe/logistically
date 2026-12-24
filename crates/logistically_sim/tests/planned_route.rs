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
    let train = sim.line.works_train.unwrap();
    // Camp, home (where the mill is), the market town, and home again on the way back.
    let (camp, home, market) = (TerminalId(0), TerminalId(1), TerminalId(2));
    let stops = sim.plan_service(&[camp, home, market, home]).unwrap();
    let named = |key: &str| sim.commodity(key).unwrap();
    assert!(stops[0].load.contains(&named("logs")), "{:?}", stops[0]);
    assert!(stops[1].load.contains(&named("lumber")), "{:?}", stops[1]);
    assert!(stops.iter().all(|stop| stop.load.contains(&named("passengers"))), "{stops:?}");
    sim.set_service(train, stops).unwrap();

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
