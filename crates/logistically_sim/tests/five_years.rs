//! Five years of a company's money: a sensible plan that ends solvent with its income
//! rising, a foolish one that ends in receivership, aid withheld from a line that came
//! too late, and land deeded to the company that it owns, can value and can sell.
mod common;

use common::plans::*;
use common::*;
use logistically_core::{Money, Span};
use logistically_economy::Category;
use logistically_sim::{AidState, PLAYER, Standing};

#[test]
fn a_sensible_plan_ends_five_years_solvent_with_its_income_rising() {
    let mut sim = new_game();
    let plan = sensible_opening(&mut sim);
    run_sensibly_to(&mut sim, 1875, |_| {});

    assert_eq!(sim.standing(), Standing::Sound);
    let years = sim.yearly_statements();
    assert_eq!(years.len(), 5, "{:?}", years.iter().map(|y| &y.period).collect::<Vec<_>>());
    for y in &years {
        eprintln!("{}: trading {} net {}", y.period, y.trading_profit, y.net_change);
    }
    // The first statement is of the whole year, from January. One gang takes until the
    // spring to reach the camp and the mill does not saw until after that, with wages and
    // upkeep to pay meanwhile, so it closes about even; trade pays its way in every year
    // after, once the line is whole and the mill is sawing.
    let first = years[0].trading_profit;
    assert!(first < Money::dollars(3_000.0) && first > Money::dollars(-3_000.0), "first year: {first}");
    assert!(years[1].trading_profit > years[0].trading_profit);
    assert!(years[4].trading_profit >= years[1].trading_profit);
    assert!(years[1..].iter().all(|y| y.trading_profit > Money::ZERO));

    // Where the money came from, by category, over the five years.
    let total = |c: Category| -> Money { years.iter().map(|y| y.amount(c, true)).sum() };
    let cost = |c: Category| -> Money { -years.iter().map(|y| y.amount(c, false)).sum::<Money>() };
    assert!(total(Category::Freight) > Money::dollars(150_000.0), "freight {}", total(Category::Freight));
    assert!(total(Category::Fares) > Money::dollars(10_000.0), "fares {}", total(Category::Fares));
    assert!(total(Category::RevenueShare) > Money::ZERO, "the mill's share of profit");
    assert!(total(Category::Aid) > Money::dollars(20_000.0), "aid {}", total(Category::Aid));
    assert!(total(Category::BondPrincipal) > Money::ZERO, "the town bought bonds");
    assert!(total(Category::Land) > Money::dollars(20_000.0), "land {}", total(Category::Land));
    for c in [Category::Wages, Category::Fuel, Category::Maintenance, Category::Coupon] {
        assert!(cost(c) > Money::ZERO, "{c:?} is a running cost");
    }

    // Construction is paid back in five to thirteen years by traffic, aid and land together.
    // (It was ten before trains were held to what an engine of 1870 could pull: the line
    // now needs two engines and two crews to carry what one did.)
    let built = sim.property();
    let returned: Money =
        years.iter().map(|y| y.trading_profit).sum::<Money>() + total(Category::Aid) + total(Category::Land);
    let years_to_pay = built.as_dollars() / (returned.as_dollars() / 5.0);
    assert!((5.0..=13.0).contains(&years_to_pay), "{built} built, {returned} returned in five years");

    // Aid kept, lots deeded and sold, the town's bonds still owed.
    let aid = sim.aid_offers();
    let kept = aid.iter().find(|a| a.town == plan.aided_town).unwrap();
    assert_eq!(kept.state, AidState::Kept);
    let credit = sim.credit();
    assert!(credit.cash > Money::ZERO && credit.bonds.len() == 1);

    // Well served, the camp and the mill have both put in more plant, and the mill has not
    // gone broke on logs it had no use for.
    for site in [plan.camp, plan.sawmill] {
        assert!(sim.plant_view(site).is_some_and(|p| p.size > 1.0), "{:?}", sim.plant_view(site));
        assert!(sim.site_view(site).unwrap().state != "Failed", "{:?}", sim.site_view(site).unwrap().why);
    }

    // Accounts for a works, a town and the whole line say where money came from.
    let mill = sim.site_account(plan.sawmill).unwrap();
    assert!(mill.earns.iter().any(|l| l.label == "Freight" && l.total > Money::ZERO), "{mill:?}");
    let market = sim.market(plan.aided_town);
    let town = sim.site_account(market).unwrap();
    assert!(town.earns.iter().any(|l| l.label == "Aid from towns"), "{town:?}");
    assert!(town.earns.iter().any(|l| l.label == "Land sold"), "{town:?}");
    let line = sim.line_account();
    assert_eq!(line.built_for, built);
    assert!(line.net_last_year > Money::ZERO);
    for train in [plan.log_train, plan.town_train] {
        assert!(sim.train_account(train).unwrap().earns.iter().any(|l| l.label == "Freight"), "{train:?}");
    }
    assert_conserved(&sim);
}

#[test]
fn a_foolish_plan_ends_in_receivership_and_stays_there() {
    let mut sim = new_game();
    foolish_opening(&mut sim);
    let mut months = 0;
    while !matches!(sim.standing(), Standing::Receivership { .. }) {
        sim.run_for(Span::days(30));
        keep_afloat(&mut sim, Money::dollars(5_000.0));
        months += 1;
        assert!(months < 60, "the foolish company was still trading after five years: {:?}", sim.credit());
    }
    // The ledger shows why: it earned nothing and paid wages, upkeep and interest.
    let years = sim.yearly_statements();
    assert!(years.iter().all(|y| y.amount(Category::Freight, true) == Money::ZERO));
    assert!(years.iter().all(|y| y.trading_profit < Money::ZERO));
    assert!(sim.log().iter().any(|l| l.text.contains("closed the month overdrawn")), "it was warned");

    // The receiver has the line and its debts; nothing more is spent or owed.
    let credit = sim.credit();
    assert!(credit.loans.is_empty() && credit.debt == Money::ZERO);
    assert_eq!(credit.can_borrow, Money::ZERO);
    let cash = sim.cash();
    sim.run_for(Span::days(90));
    assert_eq!(sim.cash(), cash, "a company in receivership neither earns nor spends");
    assert!(sim.borrow(Money::dollars(5_000.0)).is_err());
    let home = sim.land.home;
    let refused = sim.build_terminal(home).unwrap_err();
    assert!(refused.0.contains("receivership"), "{refused}");
    assert!(sim.offer_mail_contract().is_err());
}

#[test]
fn the_bank_lends_on_the_line_and_no_further() {
    let mut sim = new_game();
    assert_eq!(sim.can_borrow(), Money::ZERO, "nothing built, nothing to lend on");
    let camp = sim.works_sites("logging_camp")[0];
    let at = site_at(&sim, camp);
    build_line_to(&mut sim, at);
    let built = sim.property();
    assert!(built > Money::ZERO);
    let limit = sim.can_borrow();
    assert_eq!(limit, built.scaled(sim.rules.loan_to_value));
    let refused = sim.borrow(limit + Money::dollars(1_000.0)).unwrap_err();
    assert!(refused.0.contains("lends up to"), "{refused}");
    let cash = sim.cash();
    let loan = sim.borrow(Money::dollars(20_000.0)).unwrap();
    assert_eq!(sim.cash(), cash + Money::dollars(20_000.0));
    assert_eq!(sim.can_borrow(), limit - Money::dollars(20_000.0));
    sim.run_for(Span::days(40));
    let owed = sim.credit().loans[0].balance;
    assert!(owed < Money::dollars(20_000.0), "an instalment was paid");
    assert!(sim.yearly_statements()[0].amount(Category::Interest, false) < Money::ZERO);
    let cash = sim.cash();
    assert_eq!(sim.repay_loan(loan), Ok(owed));
    assert_eq!(sim.cash(), cash - owed);
    assert!(sim.credit().loans.is_empty());
}

#[test]
fn aid_is_withheld_from_a_line_that_comes_too_late() {
    let mut sim = new_game();
    // The offer with the nearest deadline: accepted, and the line never built.
    let offers = sim.aid_offers();
    let first = offers.iter().min_by_key(|a| a.by).unwrap().clone();
    let other = offers.iter().find(|a| a.town != first.town).unwrap().clone();
    assert!(first.gift > Money::ZERO && first.lots > 0 && first.if_late.contains("nothing is paid"));
    sim.accept_aid(first.town).unwrap();
    assert_eq!(sim.aid_offers().iter().find(|a| a.town == first.town).unwrap().state, AidState::Promised);
    assert!(sim.accept_aid(first.town).is_err(), "accepted once only");
    while sim.now() <= first.by {
        sim.run_for(Span::days(30));
    }
    sim.run_for(Span::days(31));
    let after = sim.aid_offers();
    assert_eq!(after.iter().find(|a| a.town == first.town).unwrap().state, AidState::Withheld);
    assert!(sim.log().iter().any(|l| l.text.contains("withholds its aid")));
    let aid: Money = sim.yearly_statements().iter().map(|y| y.amount(Category::Aid, true)).sum();
    assert_eq!(aid, Money::ZERO, "no aid was paid");
    assert!(sim.towns.plots_of(first.town).all(|p| p.owner != PLAYER || p.zone != logistically_towns::Zone::Residential));
    // An offer never taken up lapses at its deadline, and cannot be accepted after.
    if other.by <= sim.now() {
        assert_eq!(after.iter().find(|a| a.town == other.town).unwrap().state, AidState::Expired);
        assert!(sim.accept_aid(other.town).is_err());
    }
}

#[test]
fn a_town_the_line_reaches_before_its_aid_is_taken_up_keeps_its_money() {
    let mut sim = new_game();
    let camp = sim.works_sites("logging_camp")[0];
    let camp_at = site_at(&sim, camp);
    let town = sim.aid_offers().into_iter().find(|a| site_at(&sim, a.site).distance(camp_at) < sim.rules.serve_reach).unwrap();
    build_line_to(&mut sim, camp_at);
    terminal_near(&mut sim, camp_at);
    let view = sim.aid_offers().into_iter().find(|a| a.town == town.town).unwrap();
    assert_eq!(view.state, AidState::Withdrawn);
    let refused = sim.accept_aid(town.town).unwrap_err();
    assert!(refused.0.contains("withdrawn"), "{refused}");
}

#[test]
fn lots_deeded_as_aid_are_the_companys_valued_and_sold_for_money() {
    let mut sim = new_game();
    let camp = sim.works_sites("logging_camp")[0];
    let camp_at = site_at(&sim, camp);
    let offer = sim.aid_offers().into_iter().find(|a| site_at(&sim, a.site).distance(camp_at) < sim.rules.serve_reach).unwrap();
    sim.accept_aid(offer.town).unwrap();
    let held_before = sim.company_land().towns.iter().find(|t| t.town == offer.town).map_or(0, |t| t.plots.len());
    // Lots in a town the line has not reached cannot be sold yet.
    let early = sim.company_land().towns.iter().find(|t| t.town == offer.town).unwrap().plots.iter().find(|p| p.can_sell).unwrap().plot;
    assert!(sim.sell_plot(early).unwrap_err().0.contains("until the line reaches"));

    build_line_to(&mut sim, camp_at);
    terminal_near(&mut sim, camp_at);
    sim.run_for(Span::days(35));
    assert_eq!(sim.aid_offers().into_iter().find(|a| a.town == offer.town).unwrap().state, AidState::Kept);
    let land = sim.company_land();
    let town = land.towns.iter().find(|t| t.town == offer.town).unwrap();
    assert_eq!(town.plots.len(), held_before + offer.lots as usize, "the deeded lots are the company's");
    assert!(town.plots.iter().all(|p| p.value > Money::ZERO && !p.valuation.is_empty()));
    assert!(town.saleable_value > Money::ZERO && town.value > town.saleable_value, "station ground is not for sale");
    let ground = town.plots.iter().find(|p| p.zone == "Railway").unwrap().plot;
    assert!(sim.sell_plot(ground).is_err());

    // Auctioned now, the money is the company's at once and booked as land.
    let mut sold = None;
    for lot in town.plots.iter().filter(|p| p.can_sell) {
        let cash = sim.cash();
        if let Ok(price) = sim.sell_plot(lot.plot) {
            assert!(price > Money::ZERO);
            assert_eq!(sim.cash(), cash + price);
            sold = Some((lot.plot, price));
            break;
        }
    }
    let (plot, price) = sold.expect("some lot met its reserve");
    assert_ne!(sim.towns.plot(plot).unwrap().owner, PLAYER);
    assert_eq!(sim.statement_this_month().amount(Category::Land, true), price);
    assert_eq!(sim.company_land().sold, price);

    // Listed, a lot is offered to settlers at its asking price.
    let lot = sim.company_land().towns.iter().find(|t| t.town == offer.town).unwrap().plots.iter().find(|p| p.can_sell).unwrap().plot;
    let asking = sim.list_plot(lot).unwrap();
    assert!(asking > Money::ZERO);
    assert!(sim.towns.is_listed(lot));
    sim.hold_plot(lot).unwrap();
    assert!(!sim.towns.is_listed(lot));
}
