//! Passengers and mail between two towns.
mod common;

use common::*;
use logistically_core::Money;
use logistically_economy::Category;
use logistically_sim::{Answer, Bought, PLAYER, Stop};

#[test]
fn a_passenger_train_carries_fares_and_mail_between_two_towns() {
    let mut sim = new_game();
    let sawmill = sim.works_sites("sawmill")[0];
    let other = sim.site_view(sawmill).unwrap().needs.iter().find(|n| !n.inbound).unwrap().other_end;
    let other_at = site_at(&sim, other);
    build_line_to(&mut sim, other_at);
    let home_at = sim.land.home;
    let at_home = terminal_near(&mut sim, home_at);
    let at_other = terminal_near(&mut sim, other_at);

    // A coach for people and a boxcar for the mail bags, fetched by the works train.
    let train = sim.line.works_train.unwrap();
    let mut quarters = 0;
    let cut = loop {
        match sim.buy_vehicles(&["coach", "boxcar"]) {
            Ok(Bought::Wagons(cut)) => break cut,
            // The works train may be standing where they are to be delivered.
            Err(why) if why.0.contains("siding is occupied") && quarters < 48 => sim.run_for(logistically_core::Span::minutes(15)),
            other => panic!("a coach and a boxcar can be bought: {other:?}"),
        }
        quarters += 1;
    };
    sim.collect_wagons(train, cut).unwrap();
    let mut hours = 0;
    while sim.line.railway.cut(cut).is_some() {
        sim.run_for(logistically_core::Span::HOUR);
        hours += 1;
        assert!(hours < 48, "the coach was never fetched");
    }
    let passengers = sim.commodity("passengers").unwrap();
    let mail = sim.commodity("mail").unwrap();
    match sim.offer_mail_contract().expect("the post office hears the offer") {
        Answer::Accepted(_) => {}
        Answer::Countered { proposal, .. } => {
            sim.accept(proposal).expect("its own counter is acceptable");
        }
        Answer::Rejected { reasons } => panic!("the post office would not sign: {reasons:?}"),
    }
    let both = [passengers, mail];
    sim.set_service(train, vec![Stop::load_at(at_home, &both, false), Stop::load_at(at_other, &both, false)])
        .expect("a passenger service can be set");
    let terminal = sim.terminal_view(at_other).unwrap();
    assert!(terminal.stores.iter().any(|s| s.held.commodity == passengers), "a platform was built");
    assert!(terminal.stores.iter().any(|s| s.held.commodity == mail), "a mail shed was built");

    let towns_before: Vec<f64> = sim.towns().iter().map(|t| t.population).collect();
    let start = sim.economy.ledger().entries().len();
    run_days(&mut sim, 90);

    let accounts = sim.cargo_accounts();
    let carried = |c| accounts.iter().find(|a| a.commodity == c).map_or(0.0, |a| a.went);
    assert!(carried(passengers) > 200.0, "passengers carried: {}", carried(passengers));
    assert!(carried(mail) > 0.5, "mail carried: {}", carried(mail));
    let fares: Money = sim.economy.ledger().entries()[start..]
        .iter()
        .filter(|e| e.to == Some(PLAYER) && e.from.is_none() && e.category == Category::Fares)
        .map(|e| e.amount)
        .sum();
    assert!(fares > Money::dollars(100.0), "fares: {fares}");
    let post = sim.economy.ledger().entries()[start..]
        .iter()
        .any(|e| e.to == Some(PLAYER) && e.from.is_some() && e.category == Category::Subsidy);
    assert!(post, "the post office pays for the mail");
    let towns_after: Vec<f64> = sim.towns().iter().map(|t| t.population).collect();
    assert!(towns_after.iter().zip(&towns_before).any(|(a, b)| a > b), "some town grew");
}
