//! Whole plans of play over several years, shared by the five-year scenarios and the
//! example that prints one: a sensible plan and a foolish one.
use super::*;
use logistically_core::{TownId, TrainId};
use logistically_sim::{Bought, SiteRole, Standing, Stop};

/// Borrows from the bank, if it will lend, whenever cash falls below `floor`.
pub fn keep_afloat(sim: &mut Simulation, floor: Money) {
    let cash = sim.cash();
    if cash >= floor || !matches!(sim.standing(), Standing::Sound | Standing::Overdrawn { .. }) {
        return;
    }
    let want = (floor - cash + Money::dollars(10_000.0)).max(Money::dollars(sim.rules.smallest_loan));
    let can = sim.can_borrow();
    let amount = if want < can { want } else { can };
    if amount >= Money::dollars(sim.rules.smallest_loan) {
        let _ = sim.borrow(amount);
    }
}

/// Runs until every piece of track ordered is open, borrowing to keep building.
pub fn finish_track_on_credit(sim: &mut Simulation, floor: Money) -> u32 {
    let mut days = 0;
    while sim.land.track.edges().any(|(_, e)| !e.is_open()) {
        keep_afloat(sim, floor);
        sim.run_for(Span::DAY);
        days += 1;
        let mut heap = 0;
        while sim.land.company.spoil > sim.land.rules.spoil_limit / 2.0 && heap < 50 {
            let side = sim.land.home + DVec2::new(900.0 + 40.0 * f64::from(heap % 5), 40.0 * f64::from(heap / 5));
            sim.land.tip_spoil(side);
            heap += 1;
        }
        if days > 900 || matches!(sim.standing(), Standing::Receivership { .. }) {
            break;
        }
    }
    days
}

/// The town whose market is a site.
pub fn town_of(sim: &Simulation, market: SiteId) -> TownId {
    match sim.site_view(market).unwrap().role {
        SiteRole::Market(town) => town,
        other => panic!("not a town: {other:?}"),
    }
}

/// What the sensible plan built, for the checks that follow it.
pub struct Sensible {
    pub aided_town: TownId,
    pub camp: SiteId,
    pub sawmill: SiteId,
    /// Works logs from the camp to the mill beside home, and carries people between.
    pub log_train: TrainId,
    /// Works lumber and people between home and the aided town.
    pub town_train: TrainId,
}

/// The steepest grade the sensible plan lays on the way to the town. An engine takes a
/// third as much again up this as up the 3% the land allows.
pub const TOWN_LINE_GRADE: f64 = 0.025;

/// Gangs the sensible plan hires to help the company's own gang on the way to the town,
/// so as to be there well inside the year and a half the town allows; the opening line it
/// builds with its own gang alone.
pub const TOWN_LINE_GANGS: usize = 3;

/// Buys a train, borrowing for it if need be, once the exchange siding is clear: a train
/// that has just been given a service, or wagons, takes a while to draw off it.
pub fn buy_train(sim: &mut Simulation, keys: &[&str]) -> TrainId {
    keep_afloat(sim, Money::dollars(35_000.0));
    for _ in 0..4 * 48 {
        match sim.buy_vehicles(keys) {
            Ok(Bought::Train(train)) => return train,
            Err(why) if why.0.contains("siding is occupied") => sim.run_for(Span::minutes(15)),
            other => panic!("no train: {other:?}; {:?}", sim.credit()),
        }
    }
    panic!("the exchange siding was never clear");
}

/// Buys wagons, waiting up to two days for the train at work on the line to be off the
/// exchange siding.
pub fn buy_wagons(sim: &mut Simulation, keys: &[&str]) -> logistically_sim::CutId {
    for _ in 0..4 * 48 {
        match sim.buy_vehicles(keys) {
            Ok(Bought::Wagons(cut)) => return cut,
            Err(why) if why.0.contains("siding is occupied") => sim.run_for(Span::minutes(15)),
            other => panic!("no wagons: {other:?}; {:?}", sim.credit()),
        }
    }
    panic!("the exchange siding was never clear");
}

/// Buys wagons and has a train couple them on, waiting until it has.
pub fn lengthen(sim: &mut Simulation, train: logistically_core::TrainId, keys: &[&str]) {
    keep_afloat(sim, Money::dollars(20_000.0));
    let Ok(Bought::Wagons(cut)) = sim.buy_vehicles(keys) else {
        return;
    };
    sim.collect_wagons(train, cut).unwrap();
    let mut hours = 0;
    while sim.line.railway.cut(cut).is_some() && hours < 24 * 10 {
        sim.run_for(Span::HOUR);
        hours += 1;
    }
}

/// A sensible opening: take the aid offered by the town the sawmill would sell its
/// lumber to; build out to the logging camp and give the train enough log cars to
/// carry what the camp cuts; build on to the town before the deadline; back the
/// sawmill beside home; and run two mixed trains, each made up for its own half of the
/// line: a long one for logs over the easy grades to the camp, a short one for lumber
/// over the hills to the town. They meet nowhere but at home, which each comes to from
/// its own side and leaves the way it came. One train for the whole line would be too
/// heavy for the hills.
pub fn sensible_opening(sim: &mut Simulation) -> Sensible {
    let floor = Money::dollars(15_000.0);
    let camp = sim.works_sites("logging_camp")[0];
    let sawmill = sim.works_sites("sawmill")[0];
    let mill = sim.site_view(sawmill).unwrap();
    let lumber_need = mill.needs.iter().position(|n| !n.inbound).unwrap();
    let logs_need = mill.needs.iter().position(|n| n.inbound).unwrap();
    let market = mill.needs[lumber_need].other_end;
    let aided_town = town_of(sim, market);
    sim.accept_aid(aided_town).expect("the town's offer is open");
    // The town beside the camp, which the line will reach anyway, offers aid too.
    let camp_at = site_at(sim, camp);
    let market_at = site_at(sim, market);
    let reach = sim.rules.serve_reach;
    let beside: Vec<TownId> =
        sim.aid_offers().iter().filter(|a| site_at(sim, a.site).distance(camp_at) < reach).map(|a| a.town).collect();
    for town in beside {
        sim.accept_aid(town).expect("the town's offer is open");
    }

    order_line_to(sim, camp_at);
    finish_track_on_credit(sim, floor);
    let at_camp = terminal_near(sim, camp_at);
    // On the camp side of the signals that close off the exchange siding. A platform
    // astride them can be entered from both ends at once, by two trains that then stand
    // head to head.
    let home_at = sim.land.home + (camp_at - sim.land.home).normalize() * 90.0;
    let at_home = terminal_near(sim, home_at);
    agree_rate(sim, camp, 0);
    let logs = sim.commodity("logs").unwrap();
    let lumber = sim.commodity("lumber").unwrap();
    let passengers = sim.commodity("passengers").unwrap();
    let train = sim.line.works_train.unwrap();
    sim.set_service(train, vec![Stop::load_at(at_camp, &[logs], true), Stop::unload_at(at_home)]).unwrap();
    lengthen(sim, train, &["log_car", "log_car", "log_car", "log_car"]);

    assert!(survey_line(&mut sim.land, market_at, TOWN_LINE_GRADE), "a way to the town can be surveyed");
    let hired = hire_gangs(sim, TOWN_LINE_GANGS);
    finish_track_on_credit(sim, floor);
    pay_off(sim, hired);
    // There is nothing more to build, and an idle gang must still be fed.
    let own = sim.land.gangs().iter().map(|g| g.id).collect();
    pay_off(sim, own);
    let at_market = terminal_near(sim, market_at);

    // The mill: put in the capital it asks for, and carry its logs and lumber.
    let mut days = 0;
    while days < 120 {
        if let Some(ask) = sim.proposals().into_iter().find(|p| p.business == Some(sawmill)) {
            keep_afloat(sim, floor);
            let _ = sim.accept(ask.id);
            break;
        }
        keep_afloat(sim, floor);
        sim.run_for(Span::DAY);
        days += 1;
    }
    agree_rate(sim, sawmill, logs_need);
    lengthen(sim, train, &["log_car", "log_car", "coach"]);
    let people = [passengers];
    let wait = Span::hours(12);
    sim.set_service(
        train,
        vec![Stop::load_at(at_camp, &[logs, passengers], true).at_most(wait), Stop::load_at(at_home, &people, false)],
    )
    .unwrap();
    let town_train = buy_train(sim, &["loco_4_4_0", "tender_4_4_0", "flatcar", "boxcar", "coach"]);
    sim.set_service(
        town_train,
        vec![
            Stop::load_at(at_home, &[lumber, passengers], true).at_most(wait),
            Stop::load_at(at_market, &people, false),
        ],
    )
    .unwrap();
    let _ = sim.list_town_lots(aided_town);
    Sensible { aided_town, camp, sawmill, log_train: train, town_train }
}

/// Runs a month at a time to the start of `year`, borrowing if cash runs low, listing
/// the company's lots in every town as they are deeded, and paying off loans once cash
/// is plentiful.
pub fn run_sensibly_to(sim: &mut Simulation, year: i32, mut each_month: impl FnMut(&Simulation)) {
    let mut agreed = std::collections::BTreeMap::new();
    while sim.calendar().date(sim.now()).year < year {
        let month = sim.calendar().next_month_start(sim.now());
        while sim.now() < month {
            sim.run_for(Span::DAY);
        }
        keep_afloat(sim, Money::dollars(5_000.0));
        renew_rates(sim, &mut agreed);
        let towns: Vec<TownId> = sim.company_land().towns.iter().map(|t| t.town).collect();
        for &town in &towns {
            let _ = sim.list_town_lots(town);
        }
        // Each new year, put the best of the lots settlers do not buy under the hammer.
        if sim.calendar().date(sim.now()).month == 1 {
            sell_best_lots(sim, LOTS_AUCTIONED_A_YEAR);
        }
        let credit = sim.credit();
        if let Some(loan) = credit.loans.first()
            && credit.cash > loan.balance + Money::dollars(40_000.0)
        {
            let _ = sim.repay_loan(loan.id);
        }
        each_month(sim);
    }
}

/// Lots of each town the sensible plan auctions at the start of each year.
pub const LOTS_AUCTIONED_A_YEAR: usize = 8;

/// Auctions up to `most` of the most valuable saleable lots in each town the line
/// serves. Returns what they fetched.
pub fn sell_best_lots(sim: &mut Simulation, most: usize) -> Money {
    let mut fetched = Money::ZERO;
    for town in sim.company_land().towns {
        let mut lots: Vec<_> = town.plots.iter().filter(|p| p.can_sell).collect();
        lots.sort_by_key(|p| std::cmp::Reverse(p.value));
        for lot in lots.into_iter().take(most) {
            if let Ok(price) = sim.sell_plot(lot.plot) {
                fetched += price;
            }
        }
    }
    fetched
}

/// Agrees a rate again, at the rate it had, for every need of a works the line serves
/// whose contract has run its term. `agreed` remembers the rates seen in force.
pub fn renew_rates(sim: &mut Simulation, agreed: &mut std::collections::BTreeMap<(SiteId, usize), Money>) {
    let mut lapsed = Vec::new();
    for site in sim.sites().into_iter().filter(|s| s.role == SiteRole::Works && s.served_by.is_some()) {
        for n in &site.needs {
            match n.contract {
                Some(rate) => {
                    agreed.insert((site.id, n.index), rate);
                }
                None => {
                    if let Some(&rate) = agreed.get(&(site.id, n.index)) {
                        lapsed.push((site.id, n.index, rate));
                    }
                }
            }
        }
    }
    for (site, need, rate) in lapsed {
        if let Ok(logistically_sim::Answer::Countered { proposal, .. }) = sim.offer_rate(site, need, rate, 36) {
            let _ = sim.accept(proposal);
        }
    }
}

/// A foolish opening: no aid taken, and a long line on borrowed money out past a quarry
/// that has no hands within reach toward the furthest timber company, which earns no
/// more a log than the camp near home.
pub fn foolish_opening(sim: &mut Simulation) -> SiteId {
    let home_at = sim.land.home;
    let quarry = sim.works_sites("quarry")[0];
    let quarry_at = site_at(sim, quarry);
    let _ = try_order_line_to(sim, quarry_at);
    let mut camps = sim.works_sites("logging_camp");
    camps.sort_by(|a, b| site_at(sim, *a).distance(home_at).total_cmp(&site_at(sim, *b).distance(home_at)));
    let far = *camps.last().unwrap();
    let far_at = site_at(sim, far);
    let _ = try_order_line_to(sim, far_at);
    let hired = hire_gangs(sim, 6);
    finish_track_on_credit(sim, Money::dollars(2_000.0));
    pay_off(sim, hired);
    if !matches!(sim.standing(), Standing::Receivership { .. }) {
        if let Some(on) = sim.land.track_near(quarry_at, 2_000.0).map(|t| t.position) {
            let _ = sim.build_terminal(on);
        }
        let _ = sim.build_terminal(home_at);
        let quarry_need = sim.site_view(quarry).unwrap().needs.iter().position(|n| !n.inbound);
        if let Some(need) = quarry_need
            && let Some(offer) = sim.site_view(quarry).unwrap().needs[need].offer
        {
            let _ = sim.offer_rate(quarry, need, offer, 36);
        }
    }
    far
}
