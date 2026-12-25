//! A second link in the chain: logs carried to a sawmill, and its lumber carried on to
//! another town.
mod common;

use common::*;
use logistically_core::Span;
use logistically_sim::Stop;

#[test]
fn logs_carried_to_a_sawmill_become_lumber_carried_to_market() {
    let mut sim = new_game();
    let camp = sim.works_sites("logging_camp")[0];
    let sawmill = sim.works_sites("sawmill")[0];
    let mill = sim.site_view(sawmill).unwrap();
    let lumber_need = mill.needs.iter().position(|n| !n.inbound).unwrap();
    let logs_need = mill.needs.iter().position(|n| n.inbound).unwrap();
    let market = mill.needs[lumber_need].other_end;

    // Track out to the camp one way and to the lumber market the other.
    let camp_at = site_at(&sim, camp);
    let market_at = site_at(&sim, market);
    build_line_to(&mut sim, camp_at);
    assert!(survey_line(&mut sim.land, market_at, 0.025), "a way to the town can be surveyed");
    finish_track(&mut sim);
    let at_camp = terminal_near(&mut sim, camp_at);
    let home_at = sim.land.home;
    let at_home = terminal_near(&mut sim, home_at);
    let at_market = terminal_near(&mut sim, market_at);

    // The mill is short of capital and asks a railway to put some in for a share of its
    // profit, with a rate for its lumber; the company agrees, and agrees a rate for
    // bringing it logs. The camp agrees a rate for its logs.
    agree_rate(&mut sim, camp, 0);
    // Asks lapse after a while and are posted afresh; wait for one to be open.
    let mut days = 0;
    let ask = loop {
        if let Some(ask) = sim.proposals().into_iter().find(|p| p.business == Some(sawmill)) {
            break ask;
        }
        sim.run_for(Span::DAY);
        days += 1;
        assert!(days < 100, "the mill never asked for a railway");
    };
    assert!(ask.terms.contains("of capital"), "{}", ask.terms);
    sim.accept(ask.id).expect("the mill's own ask is acceptable");
    agree_rate(&mut sim, sawmill, logs_need);
    assert!(sim.site_view(sawmill).unwrap().needs[lumber_need].contract.is_some());

    let logs = sim.commodity("logs").unwrap();
    let lumber = sim.commodity("lumber").unwrap();
    let train = sim.line.works_train.unwrap();
    sim.set_service(
        train,
        vec![
            Stop::load_at(at_camp, &[logs], true),
            Stop::load_at(at_home, &[lumber], false),
            Stop::unload_at(at_market),
            Stop::unload_at(at_home),
        ],
    )
    .unwrap();
    run_days(&mut sim, 150);

    let accounts = sim.cargo_accounts();
    let account = |c| accounts.iter().find(|a| a.commodity == c).cloned().unwrap();
    let (logs, lumber) = (account(logs), account(lumber));
    assert!(logs.went > 100.0, "logs sawn: {logs:?}");
    assert!(lumber.came > 20.0, "lumber sawn: {lumber:?}");
    assert!(lumber.went > 10.0, "lumber sold: {lumber:?}");
    assert!(
        sim.log().iter().any(|l| l.text.contains("lumber from") && l.text.contains("freight")),
        "lumber delivered and paid for"
    );
}
